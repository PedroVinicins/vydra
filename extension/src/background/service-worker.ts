/**
 * Service worker (Manifest V3).
 *
 * Centraliza a comunicação com o host nativo, mantém o cache de downloads e
 * distribui eventos para o popup e para a página do gerenciador.
 */

import {
  Commands,
  isDownloadStatus,
  isRecord,
  type DownloadListPayload,
  type DownloadStatus,
  type StartDownloadResult,
  type VersionPayload
} from '../shared/protocol'
import { isTerminalState } from '../shared/protocol'
import {
  sortDownloads,
  type ConnectionState,
  type RuntimeState,
  type UiApiFailure,
  type UiApiResponse
} from '../shared/runtime'
import { NativeClient, NativeError } from './native-client'
import { loadStoredDownloads, saveDownloads } from './storage'

const client = new NativeClient()
const downloads = new Map<string, DownloadStatus>()
let connection: ConnectionState = { state: 'idle', error: null, hostVersion: null }
let connectPromise: Promise<void> | null = null
let persistTimer: ReturnType<typeof setTimeout> | null = null

const ready = hydrate()
client.onEvent((event) => {
  if (!isDownloadStatus(event.payload)) return
  const status = event.payload
  downloads.set(status.id, status)
  broadcast({ type: 'VD_EVENT', event: event.event, payload: status })

  if (event.event === 'DOWNLOAD_STATE' || isTerminalState(status.state)) {
    void persistNow()
  } else {
    schedulePersist()
  }
})

client.onConnectionChange((snapshot) => {
  connection = {
    state: snapshot.connected ? 'connected' : 'disconnected',
    error: snapshot.error,
    hostVersion: connection.hostVersion
  }
  if (!snapshot.connected) connection.hostVersion = null
  broadcastConnection()
})

async function hydrate(): Promise<void> {
  const stored = await loadStoredDownloads()
  for (const item of stored) downloads.set(item.id, item)
}

function ensureHydrated(): Promise<void> {
  return ready
}

function broadcast(message: unknown): void {
  try {
    chrome.runtime.sendMessage(message, () => {
      // Lê lastError para silenciar "no receiving end" quando nenhuma UI está aberta.
      void chrome.runtime.lastError
    })
  } catch {
    /* sem contextos abertos */
  }
}

function broadcastConnection(): void {
  broadcast({ type: 'VD_CONNECTION', connection })
}

function schedulePersist(delay = 3000): void {
  if (persistTimer) clearTimeout(persistTimer)
  persistTimer = setTimeout(() => {
    persistTimer = null
    void persistNow()
  }, delay)
}

async function persistNow(): Promise<void> {
  if (persistTimer) {
    clearTimeout(persistTimer)
    persistTimer = null
  }
  await saveDownloads(sortDownloads([...downloads.values()]))
}

function downloadList(): DownloadStatus[] {
  return sortDownloads([...downloads.values()])
}

async function connectHost(force = false): Promise<void> {
  await ensureHydrated()
  if (connection.state === 'connected' && client.isConnected() && !force) return
  if (connectPromise) return connectPromise

  if (force) client.disconnect(true)
  connection = { state: 'connecting', error: null, hostVersion: connection.hostVersion }
  broadcastConnection()

  connectPromise = (async () => {
    try {
      const pong = await client.ping()
      let hostVersion = pong.hostVersion
      try {
        const version = await client.request<VersionPayload>(Commands.GetVersion, {}, 8_000)
        hostVersion = version.hostVersion || hostVersion
      } catch {
        /* versão detalhada é opcional */
      }

      connection = { state: 'connected', error: null, hostVersion }
      broadcastConnection()
      await reconcileWithHost()
    } catch (error) {
      connection = {
        state: 'disconnected',
        error: connectionErrorHint(error),
        hostVersion: null
      }
      broadcastConnection()
      client.disconnect(true)
      throw normaliseError(error)
    } finally {
      connectPromise = null
    }
  })()

  return connectPromise
}

async function ensureConnected(): Promise<void> {
  if (connection.state === 'connected' && client.isConnected()) return
  await connectHost(false)
}

/**
 * Após (re)conectar, sincroniza o cache com o host. O SQLite do host agora é a
 * fonte de verdade: downloads desconhecidos que ainda estavam "ativos" no cache
 * local foram removidos (ou pertencem a outro perfil) e saem da lista, em vez
 * de serem marcados como falhos — o worker pode continuar rodando mesmo sem o
 * Chrome aberto.
 */
async function reconcileWithHost(): Promise<void> {
  try {
    const payload = await client.request<DownloadListPayload>(
      Commands.GetDownloadStatus,
      {},
      15_000
    )
    const hostIds = new Set(payload.downloads.map((item) => item.id))
    for (const item of payload.downloads) {
      downloads.set(item.id, item)
      broadcast({ type: 'VD_EVENT', event: 'DOWNLOAD_STATE', payload: item })
    }

    for (const local of [...downloads.values()]) {
      if (isTerminalState(local.state)) continue
      if (hostIds.has(local.id)) continue
      // Não existe mais no host: descarta silenciosamente.
      downloads.delete(local.id)
      broadcast({ type: 'VD_DOWNLOAD_REMOVED', payload: { id: local.id } })
    }
    await persistNow()
  } catch (error) {
    console.warn('[Video Downloader] falha ao reconciliar downloads', error)
  }
}

function connectionErrorHint(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error)
  if (/not found|specified native messaging host/i.test(message)) {
    return 'Host nativo não encontrado. Execute native/scripts/install-macos.sh com o ID desta extensão e reinicie o Chrome.'
  }
  if (/native host has exited/i.test(message)) {
    return 'O aplicativo local encerrou ao iniciar. Recompile e reinstale o host (cargo build --release + install-macos.sh) e tente novamente.'
  }
  if (/exited|encerrada|disconnected/i.test(message)) {
    return 'O aplicativo local encerrou a conexão. Verifique os logs do host no terminal.'
  }
  return message || 'Não foi possível conectar ao aplicativo local.'
}

function normaliseError(error: unknown): NativeError {
  if (error instanceof NativeError) return error
  return new NativeError(
    'INTERNAL',
    error instanceof Error ? error.message : 'Erro inesperado.'
  )
}

function failure(error: unknown): UiApiFailure {
  const normalised = normaliseError(error)
  return {
    ok: false,
    error: { code: normalised.code, message: normalised.message }
  }
}

function timeoutFor(command: string): number {
  switch (command) {
    case Commands.ExtractInfo:
      return 180_000
    case Commands.CheckDependencies:
      return 45_000
    case Commands.GetHistory:
    case Commands.SetConfig:
      return 20_000
    case Commands.OpenLocation:
      return 15_000
    default:
      return 30_000
  }
}

function applyCommandResult(command: string, payload: unknown): void {
  if (
    command === Commands.StartDownload ||
    command === Commands.CancelDownload ||
    command === Commands.PauseDownload ||
    command === Commands.ResumeDownload ||
    command === Commands.RestartDownload
  ) {
    const result = payload as StartDownloadResult
    if (isDownloadStatus(result?.download)) {
      downloads.set(result.download.id, result.download)
      broadcast({ type: 'VD_EVENT', event: 'DOWNLOAD_STATE', payload: result.download })
      void persistNow()
    }
    return
  }

  if (command === Commands.GetDownloadStatus) {
    const result = payload as DownloadListPayload
    if (Array.isArray(result?.downloads)) {
      for (const item of result.downloads) {
        if (!isDownloadStatus(item)) continue
        downloads.set(item.id, item)
        broadcast({ type: 'VD_EVENT', event: 'DOWNLOAD_STATE', payload: item })
      }
      schedulePersist()
    }
  }
}

async function execute(command: string, payload: unknown): Promise<unknown> {
  await ensureConnected()
  try {
    return await client.request(command, payload, timeoutFor(command))
  } catch (error) {
    const normalised = normaliseError(error)
    if (normalised.code === 'HOST_UNAVAILABLE') {
      await connectHost(true)
      return client.request(command, payload, timeoutFor(command))
    }
    throw normalised
  }
}

async function handleApi(command: string, payload: unknown): Promise<UiApiResponse<unknown>> {
  try {
    await ensureHydrated()
    const result = await execute(command, payload ?? {})
    applyCommandResult(command, result)
    if (command === Commands.RemoveDownload) {
      const id = isRecord(payload) && typeof payload.downloadId === 'string' ? payload.downloadId : null
      if (id) {
        downloads.delete(id)
        broadcast({ type: 'VD_DOWNLOAD_REMOVED', payload: { id } })
        await persistNow()
      }
    }
    if (connection.state !== 'connected') {
      connection = { state: 'connected', error: null, hostVersion: connection.hostVersion }
      broadcastConnection()
    }
    return { ok: true, payload: result }
  } catch (error) {
    const normalised = normaliseError(error)
    if (normalised.code === 'HOST_UNAVAILABLE' || normalised.code === 'TIMEOUT') {
      connection = {
        state: 'disconnected',
        error: connectionErrorHint(normalised),
        hostVersion: null
      }
      broadcastConnection()
    }
    return failure(normalised)
  }
}

async function runtimeState(): Promise<RuntimeState> {
  await ensureHydrated()
  return { connection, downloads: downloadList() }
}

// ---------------------------------------------------------------------------
// Entrada de mensagens da UI
// ---------------------------------------------------------------------------

chrome.runtime.onMessage.addListener((message: unknown, _sender, sendResponse) => {
  if (!isRecord(message)) return false
  const type = message.type

  if (type === 'VD_API') {
    const command = typeof message.command === 'string' ? message.command : ''
    if (!command) {
      sendResponse({ ok: false, error: { code: 'INVALID_REQUEST', message: 'Comando ausente.' } })
      return false
    }
    void handleApi(command, message.payload).then(sendResponse)
    return true
  }

  if (type === 'VD_GET_STATE') {
    void runtimeState().then(sendResponse)
    return true
  }

  if (type === 'VD_CONNECT') {
    void connectHost(true)
      .then(async () => sendResponse({ ok: true, state: await runtimeState() }))
      .catch(async (error) =>
        sendResponse({
          ok: false,
          error: failure(error).error,
          state: await runtimeState()
        })
      )
    return true
  }

  if (type === 'VD_DISCONNECT') {
    client.disconnect(true)
    connection = { state: 'disconnected', error: null, hostVersion: null }
    broadcastConnection()
    sendResponse({ ok: true })
    return false
  }

  return false
})
