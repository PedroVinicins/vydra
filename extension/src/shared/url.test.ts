import { describe, expect, it } from 'vitest'
import {
  fileExtension,
  isBlockedHostname,
  isPrivateIp,
  isProbablyMediaUrl,
  mediaKindFromUrl,
  validateHttpUrl
} from './url'

describe('validateHttpUrl', () => {
  it('aceita URLs HTTP e HTTPS públicas', () => {
    for (const value of [
      'https://example.com/video.mp4',
      'http://example.com/watch?v=1',
      'https://sub.example.co.uk/path/file.m3u8?token=abc'
    ]) {
      const result = validateHttpUrl(value)
      expect(result.ok, value).toBe(true)
    }
  })

  it('normaliza espaços ao redor da URL', () => {
    const result = validateHttpUrl('  https://example.com/a.mp4  ')
    expect(result.ok).toBe(true)
    if (result.ok) expect(result.url.hostname).toBe('example.com')
  })

  it('rejeita entradas vazias, relativas ou com protocolo inválido', () => {
    for (const value of ['', '   ', 'exemplo.com/video', 'file:///tmp/a.mp4', 'ftp://example.com/a']) {
      const result = validateHttpUrl(value)
      expect(result.ok, value).toBe(false)
    }
  })

  it('rejeita credenciais embutidas', () => {
    expect(validateHttpUrl('https://user:pass@example.com/a.mp4').ok).toBe(false)
    expect(validateHttpUrl('https://user@example.com/a.mp4').ok).toBe(false)
  })

  it('rejeita hosts locais e redes privadas', () => {
    for (const value of [
      'http://localhost:8080/a.mp4',
      'http://127.0.0.1/a.mp4',
      'http://10.0.0.5/a.mp4',
      'http://172.16.4.2/a.mp4',
      'http://192.168.1.10/a.mp4',
      'http://169.254.169.254/latest/meta-data',
      'http://[::1]/a.mp4',
      'http://printer.local/a.mp4',
      'http://intranet/a.mp4'
    ]) {
      const result = validateHttpUrl(value)
      expect(result.ok, value).toBe(false)
    }
  })

  it('rejeita URL maior que o limite', () => {
    const long = `https://example.com/${'a'.repeat(3000)}`
    expect(validateHttpUrl(long).ok).toBe(false)
  })
})

describe('helpers de host e IP', () => {
  it('identifica hosts bloqueados', () => {
    expect(isBlockedHostname('localhost')).toBe(true)
    expect(isBlockedHostname('metadata.google.internal')).toBe(true)
    expect(isBlockedHostname('foo.local')).toBe(true)
    expect(isBlockedHostname('example.com')).toBe(false)
    expect(isBlockedHostname('intranet')).toBe(true)
  })

  it('identifica endereços IPv4 privados e especiais', () => {
    for (const ip of [
      '0.0.0.0',
      '10.1.2.3',
      '127.0.0.1',
      '100.64.0.1',
      '169.254.169.254',
      '172.16.0.1',
      '172.31.255.255',
      '192.168.0.1',
      '198.18.0.1',
      '224.0.0.1',
      '255.255.255.255'
    ]) {
      expect(isPrivateIp(ip), ip).toBe(true)
    }
    expect(isPrivateIp('8.8.8.8')).toBe(false)
    expect(isPrivateIp('172.32.0.1')).toBe(false)
  })

  it('identifica endereços IPv6 especiais', () => {
    expect(isPrivateIp('::1')).toBe(true)
    expect(isPrivateIp('fc00::1')).toBe(true)
    expect(isPrivateIp('fd12::1')).toBe(true)
    expect(isPrivateIp('fe80::1')).toBe(true)
    expect(isPrivateIp('2001:4860:4860::8888')).toBe(false)
  })
})

describe('extensões e tipos de mídia', () => {
  it('extrai extensão de URLs com query string', () => {
    expect(fileExtension('https://example.com/v/Video.MP4?token=1')).toBe('mp4')
    expect(fileExtension('https://example.com/v/arquivo')).toBeNull()
    expect(fileExtension('https://example.com/v/arquivo.')).toBeNull()
    expect(fileExtension('not a url')).toBeNull()
  })

  it('reconhece mídia provável', () => {
    expect(isProbablyMediaUrl('https://example.com/a.mp4')).toBe(true)
    expect(isProbablyMediaUrl('https://example.com/a.m3u8')).toBe(true)
    expect(isProbablyMediaUrl('https://example.com/a.html')).toBe(false)
  })

  it('classifica o tipo de mídia pela extensão', () => {
    expect(mediaKindFromUrl('https://example.com/a.webm')).toBe('video')
    expect(mediaKindFromUrl('https://example.com/a.mp3')).toBe('audio')
    expect(mediaKindFromUrl('https://example.com/a.mpd')).toBe('stream')
    expect(mediaKindFromUrl('https://example.com/a.pdf')).toBeNull()
  })
})
