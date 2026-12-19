/**
 * Contrato do protocolo entre a extensão e o host Rust.
 * Espelha `native/src/protocol.rs` (protocolVersion 1).
 */

export const PROTOCOL_VERSION = 1
export const HOST_NAME = 'com.pedro.videodownloader'

export type ErrorCode =
  | 'INVALID_REQUEST'
  | 'INVALID_URL'
  | 'BLOCKED_URL'
  | 'INVALID_ARGUMENTS'
  | 'DEPENDENCY_MISSING'
  | 'EXTRACTION_FAILED'
  | 'DOWNLOAD_FAILED'
  | 'NOT_FOUND'
  | 'CONFIG_ERROR'
  | 'HISTORY_ERROR'
  | 'CONFLICT'
  | 'NOT_RESUMABLE'
  | 'INTERNAL'
  // Erros gerados no lado da extensão:
  | 'HOST_UNAVAILABLE'
  | 'TIMEOUT'
  | 'MALFORMED_RESPONSE'

export interface ApiErrorPayload {
  code: ErrorCode | string
  message: string
  details?: unknown
}

export interface RequestEnvelope {
  id: string
  type: string
  payload: unknown
}

export interface ResponseEnvelope<T = unknown> {
  id: string
  type: 'RESPONSE'
  ok: boolean
  payload?: T
  error?: ApiErrorPayload
}

export interface EventEnvelope<T = unknown> {
  requestId?: string | null
  type: 'EVENT'
  event: string
  payload: T
}

export type DownloadState =
  | 'queued'
  | 'preparing'
  | 'downloading'
  | 'processing'
  | 'paused'
  | 'interrupted'
  | 'resuming'
  | 'restart_required'
  | 'completed'
  | 'failed'
  | 'cancelled'

export interface DownloadStatus {
  id: string
  url: string
  title: string
  state: DownloadState
  progress: number
  downloadedBytes: number | null
  totalBytes: number | null
  speedBytesPerSecond: number | null
  etaSeconds: number | null
  filename: string | null
  filePath: string | null
  fileSize: number | null
  selector: string
  container: string | null
  audioFormat: string | null
  /** Pasta usada na criação; pode diferir da configuração atual. */
  downloadDir: string | null
  /** Arquivo temporário conhecido (`.part` ou fragmento). */
  tempPath: string | null
  /** `true` retomável, `false` exige reinício, `null` ainda não avaliado. */
  resumeSupported: boolean | null
  resumeReason: string | null
  /** Tentativa atual, começa em 1 e aumenta a cada reinício. */
  attempt: number
  error: string | null
  createdAt: number
  updatedAt: number
}

export interface QualityOption {
  id: string
  label: string
  kind: 'video' | 'audio'
  height: number | null
  fps: number | null
  ext: string
  selector: string
  needsMerging: boolean
  fileSize: number | null
  hint: string | null
}

export interface FormatSummary {
  id: string
  ext: string
  height: number | null
  width: number | null
  fps: number | null
  vcodec: string | null
  acodec: string | null
  fileSize: number | null
  formatNote: string | null
}

export interface ExtractedInfo {
  sourceUrl: string
  webpageUrl: string
  title: string
  uploader: string | null
  durationSeconds: number | null
  thumbnail: string | null
  isLive: boolean
  hasDrm: boolean
  qualities: QualityOption[]
  formats: FormatSummary[]
  notice: string | null
}

export interface HistoryItem {
  id: string
  title: string
  url: string
  selector: string
  container: string | null
  audioFormat: string | null
  filePath: string | null
  fileSize: number | null
  status: DownloadState
  error: string | null
  createdAt: number
  updatedAt: number
}

export interface HistoryListPayload {
  items: HistoryItem[]
  total: number
}

export interface DependencyInfo {
  name: string
  available: boolean
  path: string | null
  version: string | null
  error: string | null
}

export interface DependenciesReport {
  ytDlp: DependencyInfo
  ffmpeg: DependencyInfo
  downloadDir: string
  downloadDirWritable: boolean
  configPath: string
  historyPath: string
}

export interface AppConfig {
  downloadDir: string
  ytDlpPath: string | null
  ffmpegPath: string | null
  maxConcurrentDownloads: number
  defaultContainer: string
  defaultQuality: string
}

export interface PongPayload {
  pong: boolean
  hostVersion: string
  protocolVersion: number
}

export interface VersionPayload {
  hostVersion: string
  protocolVersion: number
  os: string
  arch: string
}

export interface StartDownloadPayload {
  url: string
  selector: string
  container?: string | null
  audioFormat?: string | null
  title?: string | null
}

export interface StartDownloadResult {
  download: DownloadStatus
}

export interface DownloadListPayload {
  downloads: DownloadStatus[]
}

export const Commands = {
  Ping: 'PING',
  GetVersion: 'GET_VERSION',
  CheckDependencies: 'CHECK_DEPENDENCIES',
  GetConfig: 'GET_CONFIG',
  SetConfig: 'SET_CONFIG',
  ExtractInfo: 'EXTRACT_INFO',
  StartDownload: 'START_DOWNLOAD',
  CancelDownload: 'CANCEL_DOWNLOAD',
  PauseDownload: 'PAUSE_DOWNLOAD',
  ResumeDownload: 'RESUME_DOWNLOAD',
  RestartDownload: 'RESTART_DOWNLOAD',
  RemoveDownload: 'REMOVE_DOWNLOAD',
  GetDownloadStatus: 'GET_DOWNLOAD_STATUS',
  GetHistory: 'GET_HISTORY',
  DeleteHistory: 'DELETE_HISTORY',
  OpenLocation: 'OPEN_LOCATION'
} as const

export type Command = (typeof Commands)[keyof typeof Commands]

export const EventNames = {
  DownloadState: 'DOWNLOAD_STATE',
  DownloadProgress: 'DOWNLOAD_PROGRESS'
} as const

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

export function isResponseEnvelope(value: unknown): value is ResponseEnvelope {
  if (!isRecord(value)) return false
  return value.type === 'RESPONSE' && typeof value.id === 'string' && typeof value.ok === 'boolean'
}

export function isEventEnvelope(value: unknown): value is EventEnvelope {
  if (!isRecord(value)) return false
  return value.type === 'EVENT' && typeof value.event === 'string'
}

export function isDownloadStatus(value: unknown): value is DownloadStatus {
  if (!isRecord(value)) return false
  return (
    typeof value.id === 'string' &&
    isDownloadState(value.state) &&
    typeof value.progress === 'number' &&
    typeof value.title === 'string'
  )
}

const DOWNLOAD_STATES: ReadonlySet<string> = new Set([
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
])

export function isDownloadState(value: unknown): value is DownloadState {
  return typeof value === 'string' && DOWNLOAD_STATES.has(value)
}

const TERMINAL_STATES: ReadonlySet<string> = new Set(['completed', 'cancelled', 'failed'])

/** Estados finais: não mudam mais automaticamente. */
export function isTerminalState(state: DownloadState): boolean {
  return TERMINAL_STATES.has(state)
}

/** Estados em que um worker real está trabalhando (ou prestes a). */
const RUNNING_STATES: ReadonlySet<string> = new Set([
  'queued',
  'preparing',
  'downloading',
  'processing',
  'resuming'
])

export function isRunningState(state: DownloadState): boolean {
  return RUNNING_STATES.has(state)
}

/** Estados parados que exigem uma decisão do usuário. */
const ATTENTION_STATES: ReadonlySet<string> = new Set([
  'paused',
  'interrupted',
  'restart_required'
])

export function needsAttention(state: DownloadState): boolean {
  return ATTENTION_STATES.has(state)
}

/** Qualquer estado não final, incluindo os que exigem atenção. */
export function isActiveState(state: DownloadState): boolean {
  return !isTerminalState(state)
}

/** `paused` e `interrupted` podem ser retomados sem baixar tudo de novo. */
export function canResumeState(status: DownloadStatus): boolean {
  if (status.resumeSupported === false) return false
  return status.state === 'paused' || status.state === 'interrupted'
}

/** Reiniciar é permitido em qualquer estado inativo. */
export function canRestartState(state: DownloadState): boolean {
  return !isRunningState(state)
}
