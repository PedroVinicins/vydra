import type { DownloadState } from './protocol'

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB']

export function formatBytes(bytes: number | null | undefined, fractionDigits = 1): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) return '—'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024
    unit += 1
  }
  const digits = value >= 100 ? 0 : fractionDigits
  return `${value.toFixed(digits)} ${BYTE_UNITS[unit]}`
}

export function formatSpeed(bytesPerSecond: number | null | undefined): string {
  if (bytesPerSecond === null || bytesPerSecond === undefined || !Number.isFinite(bytesPerSecond)) return '—'
  if (bytesPerSecond <= 0) return '—'
  return `${formatBytes(bytesPerSecond)}/s`
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) return '—'
  const total = Math.round(seconds)
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const secs = total % 60
  const pad = (value: number) => String(value).padStart(2, '0')
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(secs)}` : `${minutes}:${pad(secs)}`
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds <= 0) return '—'
  return formatEta(seconds)
}

export function formatDate(timestampMs: number | null | undefined): string {
  if (!timestampMs) return '—'
  try {
    return new Intl.DateTimeFormat('pt-BR', {
      dateStyle: 'short',
      timeStyle: 'short'
    }).format(new Date(timestampMs))
  } catch {
    return '—'
  }
}

export function clampProgress(progress: number): number {
  if (!Number.isFinite(progress)) return 0
  return Math.min(100, Math.max(0, progress))
}

export function formatPercent(progress: number): string {
  return `${clampProgress(progress).toFixed(progress > 0 && progress < 10 ? 1 : 0)}%`
}

const STATE_LABELS: Record<DownloadState, string> = {
  queued: 'Aguardando',
  preparing: 'Preparando',
  downloading: 'Baixando',
  processing: 'Processando',
  paused: 'Pausado',
  interrupted: 'Interrompido',
  resuming: 'Retomando',
  restart_required: 'Precisa reiniciar',
  completed: 'Concluído',
  cancelled: 'Cancelado',
  failed: 'Falhou'
}

export function stateLabel(state: DownloadState): string {
  return STATE_LABELS[state] ?? state
}

const STATE_TONES: Record<DownloadState, 'neutral' | 'info' | 'success' | 'warning' | 'danger'> = {
  queued: 'neutral',
  preparing: 'info',
  downloading: 'info',
  processing: 'warning',
  paused: 'warning',
  interrupted: 'warning',
  resuming: 'info',
  restart_required: 'danger',
  completed: 'success',
  cancelled: 'neutral',
  failed: 'danger'
}

export function stateTone(state: DownloadState): 'neutral' | 'info' | 'success' | 'warning' | 'danger' {
  return STATE_TONES[state] ?? 'neutral'
}

export function containerLabel(value: string | null | undefined): string {
  if (!value || value === 'original') return 'Original'
  return value.toUpperCase()
}

export function audioFormatLabel(value: string | null | undefined): string {
  if (!value || value === 'original') return 'Original'
  return value.toUpperCase()
}

export function qualitySummary(container: string | null, audioFormat: string | null): string {
  if (audioFormat) return `Áudio ${audioFormatLabel(audioFormat)}`
  return containerLabel(container)
}

export function truncateMiddle(value: string, max = 64): string {
  if (value.length <= max) return value
  const slice = Math.floor((max - 1) / 2)
  return `${value.slice(0, slice)}…${value.slice(-slice)}`
}
