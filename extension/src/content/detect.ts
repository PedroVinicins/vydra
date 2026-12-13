/**
 * Detecção de fontes de mídia na página.
 *
 * É uma heurística: uma fonte detectada não é apresentada como "baixável"
 * antes de o host consultar o yt-dlp. Muitos players usam MSE/blob/DRM e não
 * expõem um arquivo direto.
 */

import { mediaKindFromUrl, isProbablyMediaUrl } from '../shared/url'

export type CandidateKind = 'html5' | 'direct' | 'audio' | 'stream' | 'embedded' | 'page'

export interface MediaCandidate {
  url: string
  label: string
  kind: CandidateKind
  detail?: string
  protected?: boolean
}

export interface PageScan {
  pageUrl: string
  title: string
  candidates: MediaCandidate[]
  warnings: string[]
}

export interface ResourceEntry {
  name: string
  initiatorType?: string
}

const KIND_LABELS: Record<CandidateKind, string> = {
  html5: 'HTML5',
  direct: 'Arquivo direto',
  audio: 'Áudio',
  stream: 'Stream',
  embedded: 'Player incorporado',
  page: 'Página'
}

export function candidateKindLabel(kind: CandidateKind): string {
  return KIND_LABELS[kind] ?? kind
}

export function classifyMediaUrl(
  raw: string,
  baseUrl: string
): { url: string; kind: CandidateKind } | null {
  if (!raw || raw.startsWith('blob:') || raw.startsWith('data:')) return null
  let parsed: URL
  try {
    parsed = new URL(raw, baseUrl)
  } catch {
    return null
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
  const mediaKind = mediaKindFromUrl(parsed.href)
  if (!mediaKind) return null
  return {
    url: parsed.href,
    kind: mediaKind === 'audio' ? 'audio' : mediaKind === 'stream' ? 'stream' : 'direct'
  }
}

export function scanDocument(
  doc: Document,
  pageUrl: string,
  resources: ResourceEntry[] = []
): PageScan {
  const candidates: MediaCandidate[] = []
  const seen = new Set<string>()
  const warnings: string[] = []

  const add = (candidate: MediaCandidate | null) => {
    if (!candidate || seen.has(candidate.url)) return
    seen.add(candidate.url)
    candidates.push(candidate)
  }

  const addResolved = (
    raw: string | null | undefined,
    label: string,
    kind: CandidateKind,
    detail?: string,
    protectedFlag?: boolean
  ) => {
    if (!raw) return
    try {
      const parsed = new URL(raw, pageUrl)
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return
      add({ url: parsed.href, label, kind, detail, protected: protectedFlag })
    } catch {
      /* ignora */
    }
  }

  // Elementos HTML5 de vídeo/áudio.
  const mediaElements = Array.from(doc.querySelectorAll('video, audio'))
  mediaElements.slice(0, 12).forEach((element, index) => {
    const el = element as HTMLMediaElement
    const isAudio = el.tagName.toLowerCase() === 'audio'
    const name =
      el.getAttribute('title') ||
      el.getAttribute('aria-label') ||
      (isAudio ? `Áudio ${index + 1}` : `Vídeo ${index + 1}`)
    const detailParts: string[] = ['Elemento HTML5']
    if (!isAudio) {
      const video = el as HTMLVideoElement
      if (video.videoWidth && video.videoHeight) {
        detailParts.push(`${video.videoWidth}×${video.videoHeight}`)
      }
    }
    if (typeof el.duration === 'number' && Number.isFinite(el.duration)) {
      detailParts.push(`${Math.round(el.duration)}s`)
    }

    const sources = [el.currentSrc, el.getAttribute('src'), el.getAttribute('data-src')]
      .filter((value): value is string => !!value)
      .concat(
        Array.from(el.querySelectorAll('source'))
          .map((source) => source.getAttribute('src') || source.src)
          .filter((value): value is string => !!value)
      )

    const blob = sources.some((source) => source.startsWith('blob:'))
    if (blob) {
      warnings.push(
        'Um player usa MSE/blob; o arquivo pode não estar disponível diretamente. O yt-dlp tentará a URL da página.'
      )
    }
    if ((el as HTMLVideoElement & { mediaKeys?: unknown }).mediaKeys) {
      warnings.push('Foi detectado um player protegido por DRM; esse conteúdo não pode ser baixado.')
      add({
        url: pageUrl,
        label: name,
        kind: 'page',
        detail: 'Conteúdo protegido por DRM',
        protected: true
      })
      return
    }

    sources.forEach((source, sourceIndex) => {
      if (source.startsWith('blob:') || source.startsWith('data:')) return
      addResolved(
        source,
        sourceIndex === 0 ? name : `${name} · fonte ${sourceIndex + 1}`,
        isAudio ? 'audio' : 'html5',
        detailParts.join(' · ')
      )
    })
  })

  // Metadados públicos (Open Graph / Twitter).
  const metaSelectors = [
    'meta[property="og:video"]',
    'meta[property="og:video:url"]',
    'meta[property="og:video:secure_url"]',
    'meta[property="og:audio"]',
    'meta[name="twitter:player:stream"]'
  ]
  doc.querySelectorAll(metaSelectors.join(',')).forEach((meta, index) => {
    const content = meta.getAttribute('content')
    const isAudio = (meta.getAttribute('property') ?? '').includes('audio')
    addResolved(content, `Metadado ${index + 1}`, isAudio ? 'audio' : 'direct', 'Metadado público da página')
  })

  // JSON-LD (VideoObject).
  doc.querySelectorAll('script[type="application/ld+json"]').forEach((script) => {
    const raw = script.textContent
    if (!raw || raw.length > 200_000) return
    try {
      const parsed: unknown = JSON.parse(raw)
      collectJsonLd(parsed, pageUrl, add)
    } catch {
      /* JSON-LD inválido */
    }
  })

  // Links diretos para arquivos de mídia.
  doc.querySelectorAll('a[href]').forEach((anchor) => {
    const href = anchor.getAttribute('href')
    if (!href || !isProbablyMediaUrl(href)) return
    const classified = classifyMediaUrl(href, pageUrl)
    if (!classified) return
    const text = (anchor.textContent ?? '').trim().slice(0, 80)
    add({
      url: classified.url,
      label: text || 'Link de mídia',
      kind: classified.kind,
      detail: 'Link encontrado na página'
    })
  })

  // Players incorporados.
  doc.querySelectorAll('iframe[src]').forEach((frame, index) => {
    const src = frame.getAttribute('src')
    if (!src || !/^https?:\/\//i.test(src)) return
    if (candidates.filter((candidate) => candidate.kind === 'embedded').length >= 4) return
    add({
      url: src,
      label: `Player incorporado ${index + 1}`,
      kind: 'embedded',
      detail: 'Iframe; o yt-dlp pode ou não suportar'
    })
  })

  // Recursos de mídia carregados pelo navegador.
  for (const resource of resources.slice(0, 300)) {
    if (candidates.length >= 25) break
    const isMediaInitiator = resource.initiatorType === 'video' || resource.initiatorType === 'audio'
    if (!isMediaInitiator && !isProbablyMediaUrl(resource.name)) continue
    const classified = classifyMediaUrl(resource.name, pageUrl)
    if (!classified) continue
    add({
      url: classified.url,
      label: 'Recurso de mídia carregado',
      kind: classified.kind,
      detail: 'Detectado via Performance API'
    })
  }

  // A própria página como candidata (o yt-dlp decide se suporta).
  add({
    url: pageUrl,
    label: doc.title?.trim() || 'Página atual',
    kind: 'page',
    detail: 'URL da página; o yt-dlp tentará extrair a mídia'
  })

  return {
    pageUrl,
    title: doc.title?.trim() || 'Página atual',
    candidates: candidates.slice(0, 30),
    warnings: [...new Set(warnings)].slice(0, 4)
  }
}

function collectJsonLd(
  value: unknown,
  pageUrl: string,
  add: (candidate: MediaCandidate) => void
): void {
  if (!value || typeof value !== 'object') return
  if (Array.isArray(value)) {
    value.forEach((item) => collectJsonLd(item, pageUrl, add))
    return
  }

  const record = value as Record<string, unknown>
  const type = record['@type']
  const isVideo = Array.isArray(type)
    ? type.some((t) => typeof t === 'string' && t.toLowerCase().includes('videoobject'))
    : typeof type === 'string' && type.toLowerCase().includes('videoobject')

  if (isVideo) {
    for (const key of ['contentUrl', 'embedUrl']) {
      const raw = record[key]
      if (typeof raw !== 'string') continue
      try {
        const parsed = new URL(raw, pageUrl)
        if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') continue
        const mediaKind = mediaKindFromUrl(parsed.href)
        add({
          url: parsed.href,
          label: typeof record.name === 'string' ? record.name.slice(0, 90) : 'Vídeo (JSON-LD)',
          kind: key === 'embedUrl' ? 'embedded' : mediaKind === 'audio' ? 'audio' : 'direct',
          detail: 'Metadados JSON-LD da página'
        })
      } catch {
        /* ignora */
      }
    }
  }

  for (const nested of Object.values(record)) {
    if (nested && typeof nested === 'object') collectJsonLd(nested, pageUrl, add)
  }
}
