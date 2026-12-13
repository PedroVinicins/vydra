/**
 * Validação de URLs no lado da extensão.
 * O host Rust repete todas as verificações (fonte da verdade), inclusive DNS.
 */

export const MAX_URL_LENGTH = 2048

export const VIDEO_EXTENSIONS = new Set([
  'mp4', 'webm', 'mkv', 'mov', 'm4v', 'avi', 'flv', 'wmv', 'ogv', 'ts'
])

export const AUDIO_EXTENSIONS = new Set([
  'mp3', 'm4a', 'aac', 'wav', 'flac', 'ogg', 'opus', 'weba'
])

export const STREAM_EXTENSIONS = new Set(['m3u8', 'mpd'])

const BLOCKED_HOSTS = new Set([
  'localhost',
  'metadata',
  'metadata.google.internal',
  'instance-data'
])

const BLOCKED_SUFFIXES = ['.localhost', '.local', '.internal', '.home.arpa', '.localdomain', '.lan']

export type UrlValidation = { ok: true; url: URL } | { ok: false; error: string }

export function validateHttpUrl(input: string): UrlValidation {
  const trimmed = input.trim()
  if (!trimmed) return { ok: false, error: 'Informe uma URL.' }
  if (trimmed.length > MAX_URL_LENGTH) {
    return { ok: false, error: `A URL excede ${MAX_URL_LENGTH} caracteres.` }
  }

  let url: URL
  try {
    url = new URL(trimmed)
  } catch {
    return { ok: false, error: 'URL inválida. Inclua o protocolo http:// ou https://.' }
  }

  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    return { ok: false, error: 'Somente URLs HTTP e HTTPS são aceitas.' }
  }
  if (url.username || url.password) {
    return { ok: false, error: 'URLs com usuário/senha embutidos não são aceitas.' }
  }

  const hostname = normalizeHostname(url.hostname)
  if (!hostname) return { ok: false, error: 'A URL não possui um host válido.' }

  if (isBlockedHostname(hostname) || isPrivateIp(hostname)) {
    return { ok: false, error: 'Endereços locais ou de rede privada não são permitidos.' }
  }

  return { ok: true, url }
}

export function normalizeHostname(hostname: string): string {
  return hostname.trim().replace(/^\[|\]$/g, '').replace(/\.$/, '').toLowerCase()
}

export function isBlockedHostname(hostname: string): boolean {
  if (BLOCKED_HOSTS.has(hostname)) return true
  if (BLOCKED_SUFFIXES.some((suffix) => hostname.endsWith(suffix))) return true
  // Hosts de rótulo único apontam para redes locais.
  return !hostname.includes('.') && !hostname.includes(':')
}

export function isPrivateIp(hostname: string): boolean {
  if (hostname.includes(':')) {
    return (
      hostname === '::' ||
      hostname === '::1' ||
      /^f[cd][0-9a-f]{2}:/i.test(hostname) ||
      /^fe[89ab][0-9a-f]:/i.test(hostname) ||
      /^ff[0-9a-f]{2}:/i.test(hostname) ||
      /^::ffff:/i.test(hostname) ||
      /^2002:/i.test(hostname) ||
      /^2001:db8:/i.test(hostname) ||
      /^2001:0{0,4}(:|$)/i.test(hostname) ||
      /^64:ff9b:/i.test(hostname)
    )
  }

  const parts = hostname.split('.')
  if (parts.length !== 4) return false
  const octets = parts.map((part) => Number(part))
  if (octets.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return false
  const [a = 0, b = 0] = octets
  return (
    a === 0 ||
    a === 10 ||
    a === 127 ||
    (a === 100 && b >= 64 && b <= 127) ||
    (a === 169 && b === 254) ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 192 && b === 0 && octets[2] === 0) ||
    (a === 192 && b === 0 && octets[2] === 2) ||
    (a === 198 && (b === 18 || b === 19)) ||
    (a === 198 && b === 51 && octets[2] === 100) ||
    (a === 203 && b === 0 && octets[2] === 113) ||
    a >= 224
  )
}

export function fileExtension(url: string): string | null {
  try {
    const parsed = new URL(url)
    const last = parsed.pathname.split('/').pop() ?? ''
    const dot = last.lastIndexOf('.')
    if (dot < 0 || dot === last.length - 1) return null
    return last.slice(dot + 1).toLowerCase()
  } catch {
    return null
  }
}

export function isProbablyMediaUrl(url: string): boolean {
  const ext = fileExtension(url)
  return !!ext && (VIDEO_EXTENSIONS.has(ext) || AUDIO_EXTENSIONS.has(ext) || STREAM_EXTENSIONS.has(ext))
}

export type MediaKind = 'video' | 'audio' | 'stream' | null

export function mediaKindFromUrl(url: string): MediaKind {
  const ext = fileExtension(url)
  if (!ext) return null
  if (VIDEO_EXTENSIONS.has(ext)) return 'video'
  if (AUDIO_EXTENSIONS.has(ext)) return 'audio'
  if (STREAM_EXTENSIONS.has(ext)) return 'stream'
  return null
}

export function isSupportedPageUrl(url: string | undefined): boolean {
  if (!url) return false
  return url.startsWith('http://') || url.startsWith('https://')
}
