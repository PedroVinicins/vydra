import type { DownloadStatus } from '../shared/protocol'

export const DOWNLOADS_STORAGE_KEY = 'vd.downloads.v1'
const MAX_STORED = 100

export async function loadStoredDownloads(): Promise<DownloadStatus[]> {
  try {
    const stored = await chrome.storage.local.get(DOWNLOADS_STORAGE_KEY)
    const value = stored[DOWNLOADS_STORAGE_KEY]
    if (!Array.isArray(value)) return []
    return value
      .filter(
        (item): item is DownloadStatus =>
          !!item &&
          typeof item === 'object' &&
          typeof (item as DownloadStatus).id === 'string' &&
          typeof (item as DownloadStatus).title === 'string'
      )
      // Preenche campos adicionados depois (cache criado por versões antigas).
      .map((item) => ({
        ...item,
        downloadDir: item.downloadDir ?? null,
        tempPath: item.tempPath ?? null,
        resumeSupported: item.resumeSupported ?? null,
        resumeReason: item.resumeReason ?? null,
        attempt: item.attempt ?? 1
      }))
      .slice(0, MAX_STORED)
  } catch {
    return []
  }
}

export async function saveDownloads(downloads: DownloadStatus[]): Promise<void> {
  try {
    await chrome.storage.local.set({
      [DOWNLOADS_STORAGE_KEY]: downloads.slice(0, MAX_STORED)
    })
  } catch {
    /* armazenamento pode falhar em modo privado; não interrompe downloads */
  }
}
