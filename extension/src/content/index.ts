import { scanDocument, type ResourceEntry } from './detect'

const FLAG = '__videoDownloaderContentLoaded'

interface FlaggedWindow extends Window {
  [FLAG]?: boolean
}

function collectResources(): ResourceEntry[] {
  try {
    return performance
      .getEntriesByType('resource')
      .slice(-300)
      .map((entry) => ({
        name: entry.name,
        initiatorType: (entry as PerformanceResourceTiming).initiatorType
      }))
  } catch {
    return []
  }
}

if (!(window as FlaggedWindow)[FLAG]) {
  ;(window as FlaggedWindow)[FLAG] = true

  chrome.runtime.onMessage.addListener((message: unknown, _sender, sendResponse) => {
    if (!message || typeof message !== 'object') return false
    const type = (message as { type?: string }).type
    if (type === 'VD_SCAN_PAGE') {
      try {
        sendResponse(scanDocument(document, location.href, collectResources()))
      } catch (error) {
        sendResponse({
          pageUrl: location.href,
          title: document.title,
          candidates: [],
          warnings: [error instanceof Error ? error.message : 'Falha ao analisar a página.']
        })
      }
      return false
    }
    if (type === 'VD_PING_CONTENT') {
      sendResponse({ ok: true, url: location.href })
      return false
    }
    return false
  })
}
