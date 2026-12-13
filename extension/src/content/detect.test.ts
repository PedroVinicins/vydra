import { describe, expect, it } from 'vitest'
import { candidateKindLabel, classifyMediaUrl } from './detect'

describe('classificação de fontes de mídia', () => {
  it('reconhece arquivos diretos de vídeo e áudio', () => {
    expect(classifyMediaUrl('https://cdn.example.com/a.mp4', 'https://example.com/')).toEqual({
      url: 'https://cdn.example.com/a.mp4',
      kind: 'direct'
    })
    expect(classifyMediaUrl('https://cdn.example.com/a.mp3', 'https://example.com/')).toEqual({
      url: 'https://cdn.example.com/a.mp3',
      kind: 'audio'
    })
  })

  it('reconhece streams HLS e DASH', () => {
    expect(classifyMediaUrl('https://cdn.example.com/live.m3u8', 'https://example.com/')?.kind).toBe(
      'stream'
    )
    expect(classifyMediaUrl('https://cdn.example.com/live.mpd', 'https://example.com/')?.kind).toBe(
      'stream'
    )
  })

  it('resolve URLs relativas com a URL da página', () => {
    expect(classifyMediaUrl('/media/video.webm', 'https://example.com/page')).toEqual({
      url: 'https://example.com/media/video.webm',
      kind: 'direct'
    })
  })

  it('rejeita blob, data, protocolos não HTTP e URLs sem extensão de mídia', () => {
    const base = 'https://example.com/'
    expect(classifyMediaUrl('blob:https://example.com/123', base)).toBeNull()
    expect(classifyMediaUrl('data:video/mp4;base64,AAAA', base)).toBeNull()
    expect(classifyMediaUrl('ftp://example.com/a.mp4', base)).toBeNull()
    expect(classifyMediaUrl('https://example.com/pagina', base)).toBeNull()
    expect(classifyMediaUrl('', base)).toBeNull()
  })

  it('rotula os tipos de candidato', () => {
    expect(candidateKindLabel('html5')).toBe('HTML5')
    expect(candidateKindLabel('direct')).toBe('Arquivo direto')
    expect(candidateKindLabel('stream')).toBe('Stream')
    expect(candidateKindLabel('page')).toBe('Página')
  })
})
