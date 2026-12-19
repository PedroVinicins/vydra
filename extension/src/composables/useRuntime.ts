import { computed, onMounted, onUnmounted, ref } from 'vue'
import {
  isDownloadStatus,
  isRunningState,
  isTerminalState,
  needsAttention,
  type DownloadStatus
} from '../shared/protocol'
import {
  mergeDownload,
  type ConnectionState,
  type RuntimeState
} from '../shared/runtime'
import { connectHost, errorMessage, getRuntimeState } from '../services/api'

const INITIAL_CONNECTION: ConnectionState = {
  state: 'idle',
  error: null,
  hostVersion: null
}

export function useRuntime() {
  const state = ref<RuntimeState>({
    connection: { ...INITIAL_CONNECTION },
    downloads: []
  })
  const connected = computed(() => state.value.connection.state === 'connected')
  const connecting = computed(() => state.value.connection.state === 'connecting')
  const activeDownloads = computed(() =>
    state.value.downloads.filter((download) => !isTerminalState(download.state))
  )
  const runningDownloads = computed(() =>
    state.value.downloads.filter((download) => isRunningState(download.state))
  )
  const attentionDownloads = computed(() =>
    state.value.downloads.filter((download) => needsAttention(download.state))
  )
  const finishedDownloads = computed(() =>
    state.value.downloads.filter((download) => isTerminalState(download.state))
  )
  const connectionError = ref<string | null>(null)
  const connectingManually = ref(false)

  let pollTimer: ReturnType<typeof setInterval> | null = null

  function applyDownload(download: DownloadStatus): void {
    state.value = {
      ...state.value,
      downloads: mergeDownload(state.value.downloads, download)
    }
  }

  function handleMessage(message: unknown): void {
    if (!message || typeof message !== 'object') return
    const record = message as {
      type?: string
      event?: string
      payload?: unknown
      connection?: ConnectionState
    }
    if (record.type === 'VD_EVENT' && isDownloadStatus(record.payload)) {
      applyDownload(record.payload)
      return
    }
    if (record.type === 'VD_DOWNLOAD_REMOVED') {
      const id = (record.payload as { id?: unknown } | undefined)?.id
      if (typeof id === 'string') {
        state.value = {
          ...state.value,
          downloads: state.value.downloads.filter((download) => download.id !== id)
        }
      }
      return
    }
    if (record.type === 'VD_CONNECTION' && record.connection) {
      state.value = { ...state.value, connection: record.connection }
      if (record.connection.state === 'connected') connectionError.value = null
    }
  }

  async function refresh(): Promise<void> {
    try {
      const next = await getRuntimeState()
      state.value = next
      if (next.connection.state === 'connected') connectionError.value = null
    } catch (error) {
      connectionError.value = errorMessage(error)
    }
  }

  async function reconnect(): Promise<void> {
    connectingManually.value = true
    connectionError.value = null
    try {
      state.value = await connectHost()
    } catch (error) {
      connectionError.value = errorMessage(error)
      await refresh()
    } finally {
      connectingManually.value = false
    }
  }

  onMounted(() => {
    chrome.runtime.onMessage.addListener(handleMessage)
    void refresh()
    pollTimer = setInterval(() => {
      void refresh()
    }, 2500)
  })

  onUnmounted(() => {
    chrome.runtime.onMessage.removeListener(handleMessage)
    if (pollTimer) clearInterval(pollTimer)
    pollTimer = null
  })

  return {
    state,
    connected,
    connecting,
    activeDownloads,
    runningDownloads,
    attentionDownloads,
    finishedDownloads,
    connectionError,
    connectingManually,
    refresh,
    reconnect,
    applyDownload
  }
}
