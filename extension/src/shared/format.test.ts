import { describe, expect, it } from 'vitest'
import {
  audioFormatLabel,
  clampProgress,
  containerLabel,
  formatBytes,
  formatDate,
  formatDuration,
  formatEta,
  formatPercent,
  formatSpeed,
  qualitySummary,
  stateLabel,
  stateTone,
  truncateMiddle
} from './format'

describe('formatação de bytes e velocidade', () => {
  it('formata bytes em unidades legíveis', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(999)).toBe('999 B')
    expect(formatBytes(1024)).toBe('1.0 KB')
    expect(formatBytes(1536)).toBe('1.5 KB')
    expect(formatBytes(10 * 1024 * 1024)).toBe('10.0 MB')
    expect(formatBytes(120 * 1024 * 1024)).toBe('120 MB')
  })

  it('trata valores ausentes ou inválidos como travessão', () => {
    expect(formatBytes(null)).toBe('—')
    expect(formatBytes(undefined)).toBe('—')
    expect(formatBytes(Number.NaN)).toBe('—')
    expect(formatBytes(-5)).toBe('—')
    expect(formatSpeed(null)).toBe('—')
    expect(formatSpeed(0)).toBe('—')
    expect(formatSpeed(2048)).toBe('2.0 KB/s')
  })
})

describe('tempo', () => {
  it('formata ETA com e sem horas', () => {
    expect(formatEta(0)).toBe('0:00')
    expect(formatEta(65)).toBe('1:05')
    expect(formatEta(3661)).toBe('1:01:01')
    expect(formatEta(null)).toBe('—')
    expect(formatEta(-1)).toBe('—')
  })

  it('formata duração e rejeita valores não positivos', () => {
    expect(formatDuration(90)).toBe('1:30')
    expect(formatDuration(0)).toBe('—')
    expect(formatDuration(undefined)).toBe('—')
  })

  it('formata datas válidas em pt-BR', () => {
    const formatted = formatDate(Date.UTC(2026, 0, 2, 15, 4))
    expect(formatted).toMatch(/2026/)
    expect(formatted).not.toBe('—')
    expect(formatDate(null)).toBe('—')
  })
})

describe('progresso e rótulos', () => {
  it('limita o progresso ao intervalo 0–100', () => {
    expect(clampProgress(-10)).toBe(0)
    expect(clampProgress(42)).toBe(42)
    expect(clampProgress(150)).toBe(100)
    expect(clampProgress(Number.NaN)).toBe(0)
    expect(formatPercent(0)).toBe('0%')
    expect(formatPercent(42.4)).toBe('42%')
    expect(formatPercent(100)).toBe('100%')
  })

  it('mapeia estados para rótulos em português', () => {
    expect(stateLabel('queued')).toBe('Aguardando')
    expect(stateLabel('downloading')).toBe('Baixando')
    expect(stateLabel('completed')).toBe('Concluído')
    expect(stateLabel('failed')).toBe('Falhou')
    expect(stateTone('completed')).toBe('success')
    expect(stateTone('failed')).toBe('danger')
    expect(stateTone('downloading')).toBe('info')
  })

  it('rotula contêineres e formatos de áudio', () => {
    expect(containerLabel('mp4')).toBe('MP4')
    expect(containerLabel('original')).toBe('Original')
    expect(containerLabel(null)).toBe('Original')
    expect(audioFormatLabel('m4a')).toBe('M4A')
    expect(qualitySummary('mp4', null)).toBe('MP4')
    expect(qualitySummary(null, 'mp3')).toBe('Áudio MP3')
  })

  it('encurta textos longos no meio', () => {
    expect(truncateMiddle('curto', 10)).toBe('curto')
    const result = truncateMiddle('a'.repeat(20) + 'z'.repeat(20), 11)
    expect(result).toContain('…')
    expect(result.length).toBeLessThanOrEqual(11)
  })
})
