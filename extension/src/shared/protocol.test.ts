import { describe, expect, it } from 'vitest'
import {
  canRestartState,
  canResumeState,
  isDownloadState,
  isDownloadStatus,
  isEventEnvelope,
  isResponseEnvelope,
  isRunningState,
  isTerminalState,
  needsAttention,
  Commands,
  type DownloadStatus
} from './protocol'
import { mergeDownload, sortDownloads } from './runtime'

function download(
  id: string,
  createdAt: number,
  state: DownloadStatus['state'] = 'queued'
): DownloadStatus {
  return {
    id,
    url: `https://example.com/${id}.mp4`,
    title: `Download ${id}`,
    state,
    progress: 0,
    downloadedBytes: null,
    totalBytes: null,
    speedBytesPerSecond: null,
    etaSeconds: null,
    filename: null,
    filePath: null,
    fileSize: null,
    selector: 'best',
    container: 'mp4',
    audioFormat: null,
    downloadDir: null,
    tempPath: null,
    resumeSupported: null,
    resumeReason: null,
    attempt: 1,
    error: null,
    createdAt,
    updatedAt: createdAt
  }
}

describe('guardas de protocolo', () => {
  it('reconhece envelopes de resposta e evento', () => {
    expect(isResponseEnvelope({ id: '1', type: 'RESPONSE', ok: true })).toBe(true)
    expect(isResponseEnvelope({ id: '1', type: 'EVENT', ok: true })).toBe(false)
    expect(isResponseEnvelope(null)).toBe(false)

    expect(isEventEnvelope({ type: 'EVENT', event: 'DOWNLOAD_PROGRESS', payload: {} })).toBe(true)
    expect(isEventEnvelope({ type: 'RESPONSE', event: 'X' })).toBe(false)
    expect(isEventEnvelope('EVENT')).toBe(false)
  })

  it('valida todos os estados de download', () => {
    for (const state of [
      'queued',
      'preparing',
      'downloading',
      'processing',
      'paused',
      'interrupted',
      'resuming',
      'restart_required',
      'completed',
      'cancelled',
      'failed'
    ]) {
      expect(isDownloadState(state), state).toBe(true)
    }
    expect(isDownloadState('desconhecido')).toBe(false)
    expect(isDownloadState(undefined)).toBe(false)

    expect(isDownloadStatus(download('1', 1))).toBe(true)
    expect(isDownloadStatus({ ...download('1', 1), progress: '10' })).toBe(false)
    expect(isDownloadStatus({ id: '1' })).toBe(false)
  })

  it('classifica estados em execução, atenção e terminais', () => {
    expect(isRunningState('queued')).toBe(true)
    expect(isRunningState('resuming')).toBe(true)
    expect(isRunningState('paused')).toBe(false)
    expect(isRunningState('completed')).toBe(false)

    expect(needsAttention('paused')).toBe(true)
    expect(needsAttention('interrupted')).toBe(true)
    expect(needsAttention('restart_required')).toBe(true)
    expect(needsAttention('downloading')).toBe(false)

    expect(isTerminalState('completed')).toBe(true)
    expect(isTerminalState('cancelled')).toBe(true)
    expect(isTerminalState('failed')).toBe(true)
    expect(isTerminalState('downloading')).toBe(false)
    expect(isTerminalState('queued')).toBe(false)
    expect(isTerminalState('interrupted')).toBe(false)
  })

  it('só permite retomar quando o arquivo parcial é utilizável', () => {
    expect(canResumeState({ ...download('1', 1, 'paused'), resumeSupported: true })).toBe(true)
    expect(canResumeState({ ...download('1', 1, 'paused'), resumeSupported: null })).toBe(true)
    expect(canResumeState({ ...download('1', 1, 'paused'), resumeSupported: false })).toBe(false)
    expect(canResumeState({ ...download('1', 1, 'interrupted'), resumeSupported: true })).toBe(true)
    expect(canResumeState(download('1', 1, 'downloading'))).toBe(false)
    expect(canResumeState(download('1', 1, 'restart_required'))).toBe(false)
    expect(canResumeState(download('1', 1, 'completed'))).toBe(false)
  })

  it('permite reiniciar apenas quando não há worker ativo', () => {
    expect(canRestartState('completed')).toBe(true)
    expect(canRestartState('failed')).toBe(true)
    expect(canRestartState('cancelled')).toBe(true)
    expect(canRestartState('paused')).toBe(true)
    expect(canRestartState('restart_required')).toBe(true)
    expect(canRestartState('downloading')).toBe(false)
    expect(canRestartState('resuming')).toBe(false)
  })

  it('mantém os nomes de comandos exigidos pelo host', () => {
    expect(Commands.Ping).toBe('PING')
    expect(Commands.GetVersion).toBe('GET_VERSION')
    expect(Commands.CheckDependencies).toBe('CHECK_DEPENDENCIES')
    expect(Commands.ExtractInfo).toBe('EXTRACT_INFO')
    expect(Commands.StartDownload).toBe('START_DOWNLOAD')
    expect(Commands.CancelDownload).toBe('CANCEL_DOWNLOAD')
    expect(Commands.PauseDownload).toBe('PAUSE_DOWNLOAD')
    expect(Commands.ResumeDownload).toBe('RESUME_DOWNLOAD')
    expect(Commands.RestartDownload).toBe('RESTART_DOWNLOAD')
    expect(Commands.RemoveDownload).toBe('REMOVE_DOWNLOAD')
    expect(Commands.GetDownloadStatus).toBe('GET_DOWNLOAD_STATUS')
    expect(Commands.GetHistory).toBe('GET_HISTORY')
  })
})

describe('ordenação e mescla de downloads', () => {
  it('ordena do mais recente para o mais antigo', () => {
    const list = sortDownloads([download('a', 1), download('c', 3), download('b', 2)])
    expect(list.map((item) => item.id)).toEqual(['c', 'b', 'a'])
  })

  it('insere um novo download mantendo a ordem', () => {
    const list = mergeDownload([download('a', 1)], download('b', 2))
    expect(list.map((item) => item.id)).toEqual(['b', 'a'])
  })

  it('atualiza um download existente sem duplicar', () => {
    const list = [download('a', 1), download('b', 2)]
    const updated = { ...download('a', 1), state: 'completed' as const, progress: 100 }
    const merged = mergeDownload(list, updated)
    expect(merged).toHaveLength(2)
    expect(merged.find((item) => item.id === 'a')?.state).toBe('completed')
    expect(merged.map((item) => item.id)).toEqual(['b', 'a'])
  })
})
