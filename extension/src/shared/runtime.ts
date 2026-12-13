import type { DownloadStatus } from './protocol'

export type ConnectionPhase = 'idle' | 'connecting' | 'connected' | 'disconnected'

export interface ConnectionState {
  state: ConnectionPhase
  error: string | null
  hostVersion: string | null
}

export interface RuntimeState {
  connection: ConnectionState
  downloads: DownloadStatus[]
}

export interface UiApiSuccess<T> {
  ok: true
  payload: T
}

export interface UiApiFailure {
  ok: false
  error: { code: string; message: string }
}

export type UiApiResponse<T> = UiApiSuccess<T> | UiApiFailure

export function sortDownloads(downloads: DownloadStatus[]): DownloadStatus[] {
  return [...downloads].sort((a, b) => b.createdAt - a.createdAt)
}

export function mergeDownload(list: DownloadStatus[], status: DownloadStatus): DownloadStatus[] {
  const index = list.findIndex((item) => item.id === status.id)
  if (index === -1) return sortDownloads([...list, status])
  const next = [...list]
  next[index] = status
  return sortDownloads(next)
}
