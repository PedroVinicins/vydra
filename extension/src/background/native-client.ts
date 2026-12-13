/**
 * Cliente do Native Messaging do Chrome.
 *
 * Usa uma porta persistente (`connectNative`) para receber eventos de
 * progresso. Requisições têm timeout e são rejeitadas quando a porta cai.
 */

import {
  Commands,
  HOST_NAME,
  isEventEnvelope,
  isResponseEnvelope,
  type ErrorCode,
  type EventEnvelope,
  type PongPayload,
  type ResponseEnvelope
} from '../shared/protocol'

const DEFAULT_TIMEOUT_MS = 30_000
const HEARTBEAT_MS = 20_000

export class NativeError extends Error {
  readonly code: ErrorCode | string
  readonly details?: unknown

  constructor(code: ErrorCode | string, message: string, details?: unknown) {
    super(message)
    this.name = 'NativeError'
    this.code = code
    this.details = details
  }
}

export interface ConnectionSnapshot {
  connected: boolean
  error: string | null
}

interface PendingRequest {
  resolve: (value: unknown) => void
  reject: (error: NativeError) => void
  timer: ReturnType<typeof setTimeout>
}

export type EventListener = (event: EventEnvelope) => void
export type ConnectionListener = (snapshot: ConnectionSnapshot) => void

export class NativeClient {
  private port: chrome.runtime.Port | null = null
  private pending = new Map<string, PendingRequest>()
  private eventListeners = new Set<EventListener>()
  private connectionListeners = new Set<ConnectionListener>()
  private counter = 0
  private heartbeat: ReturnType<typeof setInterval> | null = null
  private suppressNextDisconnect = false

  onEvent(listener: EventListener): () => void {
    this.eventListeners.add(listener)
    return () => this.eventListeners.delete(listener)
  }

  onConnectionChange(listener: ConnectionListener): () => void {
    this.connectionListeners.add(listener)
    return () => this.connectionListeners.delete(listener)
  }

  isConnected(): boolean {
    return this.port !== null
  }

  private ensurePort(): chrome.runtime.Port {
    if (this.port) return this.port

    let port: chrome.runtime.Port
    try {
      port = chrome.runtime.connectNative(HOST_NAME)
    } catch (error) {
      throw new NativeError(
        'HOST_UNAVAILABLE',
        error instanceof Error
          ? error.message
          : 'Não foi possível iniciar o aplicativo local.'
      )
    }

    this.port = port
    port.onMessage.addListener((message: unknown) => this.handleMessage(message))
    port.onDisconnect.addListener(() => {
      const lastError = chrome.runtime.lastError?.message ?? null
      const silent = this.suppressNextDisconnect
      this.suppressNextDisconnect = false
      if (this.port === port) {
        this.port = null
      }
      this.stopHeartbeat()
      this.rejectAll(
        new NativeError(
          'HOST_UNAVAILABLE',
          lastError || 'A conexão com o aplicativo local foi encerrada.'
        )
      )
      if (silent) return
      this.emitConnection({
        connected: false,
        error:
          lastError ||
          'Conexão com o aplicativo local encerrada. Ele pode ter sido finalizado.'
      })
    })

    this.startHeartbeat()
    return port
  }

  async request<T>(type: string, payload: unknown = {}, timeoutMs = DEFAULT_TIMEOUT_MS): Promise<T> {
    const port = this.ensurePort()
    const id = `ext-${Date.now()}-${++this.counter}`

    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id)
        reject(
          new NativeError(
            'TIMEOUT',
            `O aplicativo local não respondeu em ${Math.round(timeoutMs / 1000)}s.`
          )
        )
      }, timeoutMs)

      this.pending.set(id, {
        resolve: (value) => resolve(value as T),
        reject,
        timer
      })

      try {
        port.postMessage({ id, type, payload })
      } catch (error) {
        clearTimeout(timer)
        this.pending.delete(id)
        reject(
          new NativeError(
            'HOST_UNAVAILABLE',
            error instanceof Error ? error.message : 'Falha ao enviar mensagem ao host.'
          )
        )
      }
    })
  }

  async ping(timeoutMs = 8_000): Promise<PongPayload> {
    return this.request<PongPayload>(Commands.Ping, {}, timeoutMs)
  }

  disconnect(silent = false): void {
    this.stopHeartbeat()
    if (this.port) {
      const port = this.port
      this.port = null
      if (silent) this.suppressNextDisconnect = true
      try {
        port.disconnect()
      } catch {
        this.suppressNextDisconnect = false
        /* já desconectada */
      }
    }
    this.rejectAll(new NativeError('HOST_UNAVAILABLE', 'Conexão encerrada.'))
  }

  private handleMessage(message: unknown): void {
    if (isEventEnvelope(message)) {
      this.eventListeners.forEach((listener) => {
        try {
          listener(message)
        } catch (error) {
          console.error('[Video Downloader] erro ao processar evento', error)
        }
      })
      return
    }

    if (!isResponseEnvelope(message)) return
    const response = message as ResponseEnvelope
    const pending = this.pending.get(response.id)
    if (!pending) return

    clearTimeout(pending.timer)
    this.pending.delete(response.id)

    if (response.ok) {
      pending.resolve(response.payload)
    } else {
      pending.reject(
        new NativeError(
          response.error?.code ?? 'INTERNAL',
          response.error?.message ?? 'O aplicativo local retornou um erro.',
          response.error?.details
        )
      )
    }
  }

  private rejectAll(error: NativeError): void {
    this.pending.forEach((pending) => {
      clearTimeout(pending.timer)
      pending.reject(error)
    })
    this.pending.clear()
  }

  private emitConnection(snapshot: ConnectionSnapshot): void {
    this.connectionListeners.forEach((listener) => {
      try {
        listener(snapshot)
      } catch (error) {
        console.error('[Video Downloader] erro ao notificar conexão', error)
      }
    })
  }

  private startHeartbeat(): void {
    this.stopHeartbeat()
    this.heartbeat = setInterval(() => {
      if (!this.port) return
      this.request(Commands.Ping, {}, 5_000).catch(() => {
        /* a queda da porta já notifica a UI */
      })
    }, HEARTBEAT_MS)
  }

  private stopHeartbeat(): void {
    if (this.heartbeat) {
      clearInterval(this.heartbeat)
      this.heartbeat = null
    }
  }
}
