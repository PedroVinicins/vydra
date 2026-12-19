<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import ConnectionBadge from '../components/ConnectionBadge.vue'
import DownloadCard from '../components/DownloadCard.vue'
import Icon from '../components/Icon.vue'
import { useRuntime } from '../composables/useRuntime'
import { apiRequest, connectHost, errorMessage } from '../services/api'
import type { MediaCandidate, PageScan } from '../content/detect'
import { formatBytes, formatDuration } from '../shared/format'
import {
  Commands,
  type AppConfig,
  type DownloadStatus,
  type ExtractedInfo,
  type QualityOption,
  type StartDownloadResult
} from '../shared/protocol'
import { validateHttpUrl } from '../shared/url'

type Tone = 'idle' | 'success' | 'error' | 'info'

const {
  state: runtime,
  runningDownloads,
  connectionError,
  connectingManually,
  reconnect,
  refresh
} = useRuntime()

const tabId = ref<number | null>(null)
const tabUrl = ref('')
const tabTitle = ref('')
const pageSupported = computed(() => /^https?:\/\//i.test(tabUrl.value))

const scan = ref<PageScan | null>(null)
const scanning = ref(false)
const scanError = ref<string | null>(null)

const manualUrl = ref('')
const selectedUrl = ref('')

const analysis = ref<ExtractedInfo | null>(null)
const analyzing = ref(false)
const analyzeError = ref<string | null>(null)

const config = ref<AppConfig | null>(null)
const selectedQualityId = ref('')
const selectedContainer = ref('mp4')
const selectedAudioFormat = ref('mp3')
const starting = ref(false)
const startedDownloadId = ref<string | null>(null)

const toast = ref<{ tone: Exclude<Tone, 'idle'>; message: string } | null>(null)
let toastTimer: ReturnType<typeof setTimeout> | null = null

const connected = computed(() => runtime.value.connection.state === 'connected')
const candidates = computed(() => scan.value?.candidates ?? [])
const selectedCandidate = computed(
  () => candidates.value.find((candidate) => candidate.url === selectedUrl.value) ?? null
)
const effectiveUrl = computed(() => manualUrl.value.trim() || selectedUrl.value || tabUrl.value)
const selectedQuality = computed<QualityOption | null>(
  () => analysis.value?.qualities.find((quality) => quality.id === selectedQualityId.value) ?? null
)
const isAudioQuality = computed(() => selectedQuality.value?.kind === 'audio')
const recentDownloads = computed<DownloadStatus[]>(() =>
  runtime.value.downloads.slice(0, 4)
)
const errorText = computed(() => analyzeError.value)

const CONTAINERS = ['mp4', 'webm', 'mkv', 'original'] as const
const AUDIO_FORMATS = ['mp3', 'm4a', 'wav', 'original'] as const

function notify(message: string, tone: Exclude<Tone, 'idle'> = 'info'): void {
  toast.value = { message, tone }
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    toast.value = null
    toastTimer = null
  }, 5000)
}

function qualityHint(quality: QualityOption): string {
  const parts: string[] = []
  if (quality.height) parts.push(`${quality.height}p`)
  if (quality.fps) parts.push(`${Math.round(quality.fps)} fps`)
  if (quality.ext && quality.ext !== 'auto') parts.push(quality.ext.toUpperCase())
  if (quality.fileSize) parts.push(formatBytes(quality.fileSize))
  if (quality.needsMerging) parts.push('vídeo + áudio')
  return parts.join(' · ')
}

function selectQuality(qualityId: string): void {
  selectedQualityId.value = qualityId
  const quality = analysis.value?.qualities.find((item) => item.id === qualityId)
  if (!quality) return
  if (quality.kind === 'audio') {
    if (!AUDIO_FORMATS.includes(selectedAudioFormat.value as (typeof AUDIO_FORMATS)[number])) {
      selectedAudioFormat.value = 'mp3'
    }
  } else if (!CONTAINERS.includes(selectedContainer.value as (typeof CONTAINERS)[number])) {
    selectedContainer.value = 'mp4'
  }
}

function applyExtractedInfo(info: ExtractedInfo): void {
  analysis.value = info
  analyzeError.value = null
  startedDownloadId.value = null

  const preferred =
    findPreferredQuality(info.qualities, config.value?.defaultQuality) ??
    info.qualities.find((quality) => quality.id === 'best') ??
    info.qualities[0]
  if (preferred) selectQuality(preferred.id)

  const container = config.value?.defaultContainer
  if (container && (CONTAINERS as readonly string[]).includes(container)) {
    selectedContainer.value = container
  }
}

function findPreferredQuality(
  qualities: QualityOption[],
  preferred: string | undefined
): QualityOption | undefined {
  if (!preferred) return undefined
  const exact = qualities.find((quality) => quality.id === preferred)
  if (exact) return exact
  // A preferência "1080p" também deve casar com "1080p60".
  const heightMatch = /^(\d+)p$/.exec(preferred)
  if (heightMatch?.[1]) {
    const height = Number(heightMatch[1])
    return qualities.find((quality) => quality.kind === 'video' && quality.height === height)
  }
  return undefined
}

async function loadConfig(): Promise<void> {
  if (!connected.value) return
  try {
    config.value = await apiRequest<AppConfig>(Commands.GetConfig)
  } catch {
    /* configuração é opcional para a interface */
  }
}

async function ensureHost(): Promise<void> {
  if (connected.value) return
  await connectHost()
  await loadConfig()
}

async function analyze(url = effectiveUrl.value): Promise<void> {
  if (!url) {
    notify('Selecione uma fonte ou cole uma URL para analisar.', 'error')
    return
  }
  const validation = validateHttpUrl(url)
  if (!validation.ok) {
    analyzeError.value = validation.error
    return
  }

  analyzing.value = true
  analyzeError.value = null
  startedDownloadId.value = null
  try {
    await ensureHost()
    const info = await apiRequest<ExtractedInfo>(Commands.ExtractInfo, {
      url: validation.url.href
    })
    applyExtractedInfo(info)
    if (!info.qualities.length) {
      notify('Nenhum formato foi encontrado para esta mídia.', 'error')
    }
  } catch (error) {
    analysis.value = null
    analyzeError.value = errorMessage(error)
  } finally {
    analyzing.value = false
  }
}

function selectCandidate(candidate: MediaCandidate): void {
  manualUrl.value = ''
  selectedUrl.value = candidate.url
  analysis.value = null
  analyzeError.value = null
  if (!candidate.protected) {
    void analyze(candidate.url)
  }
}

function useManualUrl(): void {
  const value = manualUrl.value.trim()
  if (!value) {
    notify('Cole uma URL para analisar.', 'error')
    return
  }
  selectedUrl.value = ''
  void analyze(value)
}

async function scanTab(): Promise<void> {
  scanning.value = true
  scanError.value = null
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
    if (!tab) {
      scanError.value = 'Nenhuma aba ativa foi encontrada.'
      return
    }
    tabId.value = tab.id ?? null
    tabUrl.value = tab.url ?? ''
    tabTitle.value = tab.title ?? 'Página atual'

    if (!pageSupported.value) {
      scan.value = {
        pageUrl: tabUrl.value,
        title: tabTitle.value,
        candidates: [],
        warnings: []
      }
      scanError.value =
        'Esta página não é HTTP/HTTPS. Abra uma página de vídeo normal para detectar mídia.'
      return
    }

    if (tab.id === undefined) return
    let result: PageScan | undefined
    try {
      result = await chrome.tabs.sendMessage(tab.id, { type: 'VD_SCAN_PAGE' })
    } catch {
      // A aba pode ter sido aberta antes de a extensão ser instalada/recarregada.
      try {
        await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ['content.js'] })
        result = await chrome.tabs.sendMessage(tab.id, { type: 'VD_SCAN_PAGE' })
      } catch {
        result = undefined
      }
    }

    if (result) {
      scan.value = result
    } else {
      scan.value = {
        pageUrl: tabUrl.value,
        title: tabTitle.value,
        candidates: [
          {
            url: tabUrl.value,
            label: tabTitle.value || 'Página atual',
            kind: 'page',
            detail: 'URL da página; o yt-dlp tentará extrair a mídia'
          }
        ],
        warnings: [
          'Não foi possível inspecionar a página; use a URL da página para tentar extrair a mídia.'
        ]
      }
      scanError.value =
        'O script de detecção não respondeu nesta aba. A URL da página continua disponível para análise.'
    }

    const first = scan.value.candidates[0]
    if (first) {
      selectedUrl.value = first.url
    }
  } catch (error) {
    scanError.value = errorMessage(error)
  } finally {
    scanning.value = false
  }
}

async function startDownload(): Promise<void> {
  const info = analysis.value
  const quality = selectedQuality.value
  if (!info || !quality) {
    notify('Analise a mídia e escolha uma qualidade antes de baixar.', 'error')
    return
  }

  starting.value = true
  try {
    await ensureHost()
    const audio = quality.kind === 'audio'
    const result = await apiRequest<StartDownloadResult>(Commands.StartDownload, {
      url: info.sourceUrl || effectiveUrl.value,
      selector: quality.selector,
      container: audio ? null : selectedContainer.value,
      audioFormat: audio ? selectedAudioFormat.value : null,
      title: info.title || tabTitle.value || undefined
    })
    startedDownloadId.value = result.download.id
    notify(`Download iniciado: ${result.download.title}`, 'success')
    await refresh()
  } catch (error) {
    notify(errorMessage(error), 'error')
  } finally {
    starting.value = false
  }
}

async function cancelDownload(id: string): Promise<void> {
  try {
    await apiRequest(Commands.CancelDownload, { downloadId: id })
    notify('Download cancelado.', 'info')
    await refresh()
  } catch (error) {
    notify(errorMessage(error), 'error')
  }
}

async function openDownload(id: string): Promise<void> {
  try {
    await apiRequest(Commands.OpenLocation, { downloadId: id })
  } catch (error) {
    notify(errorMessage(error), 'error')
  }
}

async function handleReconnect(): Promise<void> {
  await reconnect()
  if (connected.value) {
    notify('Aplicativo local conectado.', 'success')
    await loadConfig()
  }
}

function openManager(): void {
  void chrome.tabs.create({ url: chrome.runtime.getURL('manager.html') })
}

onMounted(async () => {
  await refresh()
  if (!connected.value) {
    void reconnect().then(loadConfig)
  } else {
    void loadConfig()
  }
  await scanTab()
})
</script>

<template>
  <main class="flex h-full flex-col overflow-hidden">
    <header class="flex items-center gap-2.5 border-b border-white/8 px-3.5 py-2.5">
      <div
        class="grid size-8 shrink-0 place-items-center rounded-[10px] bg-gradient-to-br from-accent-400 to-accent-600 text-white shadow-[0_6px_18px_rgba(111,111,242,0.35)]"
      >
        <Icon name="download" :size="15" :stroke-width="2" />
      </div>
      <div class="min-w-0 flex-1">
        <h1 class="truncate text-[12.5px] font-semibold tracking-[-0.01em] text-mist-100">
          Video Downloader
        </h1>
        <p class="truncate text-[9.5px] text-mist-500">Gerenciador pessoal · local</p>
      </div>
      <ConnectionBadge
        :connection="runtime.connection"
        @reconnect="handleReconnect"
      />
      <button
        type="button"
        class="vd-btn-icon size-7"
        title="Abrir gerenciador"
        @click="openManager"
      >
        <Icon name="external" :size="13" />
      </button>
    </header>

    <div class="vd-scroll flex-1 space-y-2.5 overflow-y-auto px-3.5 py-3">
      <section v-if="!connected" class="vd-panel px-3 py-2.5">
        <div class="flex items-start gap-2">
          <Icon name="alert" :size="14" class="mt-0.5 shrink-0 text-warning-400" />
          <div class="min-w-0 flex-1">
            <p class="text-[11px] font-medium text-mist-200">
              {{
                runtime.connection.state === 'connecting' || connectingManually
                  ? 'Conectando ao aplicativo local…'
                  : 'Aplicativo local desconectado'
              }}
            </p>
            <p class="mt-0.5 text-[9.5px] leading-relaxed text-mist-500">
              {{
                connectionError ||
                runtime.connection.error ||
                'O host nativo conversa com o yt-dlp/FFmpeg no seu Mac.'
              }}
            </p>
            <button
              type="button"
              class="vd-btn-ghost mt-2 h-7 px-2.5 text-[10px]"
              :disabled="connectingManually"
              @click="handleReconnect"
            >
              <Icon name="refresh" :size="11" />
              Tentar novamente
            </button>
          </div>
        </div>
      </section>

      <section class="vd-panel-subtle px-3 py-2">
        <div class="flex items-center gap-2">
          <span class="vd-label shrink-0">Página</span>
          <span class="min-w-0 flex-1 truncate text-[10.5px] font-medium text-mist-200">
            {{ tabTitle || 'Aguardando aba ativa' }}
          </span>
        </div>
        <p class="mt-1 truncate font-mono text-[9px] text-mist-600" :title="tabUrl">
          {{ tabUrl || 'Abra uma página HTTP ou HTTPS.' }}
        </p>
      </section>

      <SourceList
        :scan="scan"
        :scanning="scanning"
        :error="scanError"
        :selected-url="selectedUrl"
        @select="selectCandidate"
        @rescan="scanTab"
      />

      <section class="vd-panel px-3 py-2.5">
        <label class="vd-label" for="manual-url">Analisar uma URL manualmente</label>
        <div class="mt-1.5 flex gap-1.5">
          <input
            id="manual-url"
            v-model="manualUrl"
            class="vd-input h-9 flex-1 text-[11px]"
            type="url"
            inputmode="url"
            autocomplete="off"
            spellcheck="false"
            placeholder="https://exemplo.com/video"
            @keydown.enter.prevent="useManualUrl"
            @input="analyzeError = null"
          />
          <button
            type="button"
            class="vd-btn-primary h-9 shrink-0 px-3 text-[11px]"
            :disabled="analyzing || !manualUrl.trim()"
            @click="useManualUrl"
          >
            <span v-if="analyzing" class="vd-spinner" />
            <Icon v-else name="search" :size="12" />
            Analisar
          </button>
        </div>
        <button
          v-if="pageSupported"
          type="button"
          class="mt-1.5 inline-flex items-center gap-1 text-[9.5px] text-accent-400 hover:text-accent-400/80"
          :disabled="analyzing"
          @click="analyze(scan?.pageUrl || tabUrl)"
        >
          <Icon name="sparkle" :size="10" />
          Analisar a página atual com o yt-dlp
        </button>
      </section>

      <section v-if="analyzing" class="vd-panel px-3 py-4">
        <div class="flex items-center gap-2 text-[11px] text-mist-300">
          <span class="vd-spinner" />
          Consultando o yt-dlp…
        </div>
        <p class="mt-1.5 text-[9.5px] leading-relaxed text-mist-600">
          A análise pode levar alguns segundos e depende da rede.
        </p>
      </section>

      <section v-else-if="errorText" class="vd-panel border-danger-400/25 px-3 py-2.5">
        <div class="flex items-start gap-2">
          <Icon name="alert" :size="13" class="mt-0.5 shrink-0 text-danger-400" />
          <div class="min-w-0">
            <p class="text-[11px] font-medium text-danger-400">Não foi possível analisar</p>
            <p class="mt-0.5 text-[9.5px] leading-relaxed text-mist-400">{{ errorText }}</p>
            <p class="mt-1 text-[9px] leading-relaxed text-mist-600">
              Dica: use a URL da página original em vez do link do player quando o site usa
              transmissão protegida.
            </p>
          </div>
        </div>
      </section>

      <section v-else-if="analysis" class="vd-panel overflow-hidden">
        <div class="flex items-start gap-2.5 px-3 pt-2.5">
          <div
            v-if="analysis.thumbnail"
            class="h-12 w-[86px] shrink-0 overflow-hidden rounded-md border border-white/10 bg-black/40"
          >
            <img
              :src="analysis.thumbnail"
              alt=""
              class="size-full object-cover"
              referrerpolicy="no-referrer"
            />
          </div>
          <div class="min-w-0 flex-1">
            <p class="line-clamp-2 text-[11.5px] font-semibold leading-snug text-mist-100">
              {{ analysis.title }}
            </p>
            <p class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[9px] text-mist-500">
              <span v-if="analysis.uploader">{{ analysis.uploader }}</span>
              <span v-if="analysis.durationSeconds">
                {{ formatDuration(analysis.durationSeconds) }}
              </span>
              <span v-if="analysis.isLive" class="vd-chip-warning">AO VIVO</span>
              <span v-if="analysis.hasDrm" class="vd-chip-danger">DRM</span>
            </p>
          </div>
        </div>

        <p
          v-if="analysis.hasDrm"
          class="mx-3 mt-2 rounded-lg border border-danger-400/20 bg-danger-400/10 px-2 py-1.5 text-[9.5px] leading-relaxed text-danger-400"
        >
          Este conteúdo indica proteção DRM e não será baixado. O aplicativo não contorna DRM.
        </p>
        <p
          v-else-if="analysis.notice"
          class="mx-3 mt-2 rounded-lg border border-warning-400/20 bg-warning-400/10 px-2 py-1.5 text-[9.5px] leading-relaxed text-warning-400"
        >
          {{ analysis.notice }}
        </p>

        <div class="space-y-2 px-3 py-2.5">
          <div>
            <label class="vd-label" for="quality">Qualidade</label>
            <select
              id="quality"
              class="vd-select mt-1"
              :value="selectedQualityId"
              @change="selectQuality(($event.target as HTMLSelectElement).value)"
            >
              <option v-for="quality in analysis.qualities" :key="quality.id" :value="quality.id">
                {{ quality.label }}{{ qualityHint(quality) ? ` · ${qualityHint(quality)}` : '' }}
              </option>
            </select>
          </div>

          <div class="grid grid-cols-2 gap-2">
            <div v-if="!isAudioQuality">
              <label class="vd-label" for="container">Formato</label>
              <select id="container" v-model="selectedContainer" class="vd-select mt-1">
                <option v-for="container in CONTAINERS" :key="container" :value="container">
                  {{ container === 'original' ? 'Original' : container.toUpperCase() }}
                </option>
              </select>
            </div>
            <div v-else>
              <label class="vd-label" for="audio-format">Áudio</label>
              <select id="audio-format" v-model="selectedAudioFormat" class="vd-select mt-1">
                <option
                  v-for="audioFormat in AUDIO_FORMATS"
                  :key="audioFormat"
                  :value="audioFormat"
                >
                  {{ audioFormat === 'original' ? 'Original' : audioFormat.toUpperCase() }}
                </option>
              </select>
            </div>
            <div class="flex items-end">
              <button
                type="button"
                class="vd-btn-primary h-9 w-full text-[11.5px]"
                :disabled="starting || !selectedQuality || analysis.hasDrm"
                @click="startDownload"
              >
                <span v-if="starting" class="vd-spinner" />
                <Icon v-else name="download" :size="13" :stroke-width="2" />
                {{ starting ? 'Iniciando…' : 'Baixar' }}
              </button>
            </div>
          </div>

          <p
            v-if="selectedQuality?.hint"
            class="text-[9px] leading-relaxed text-mist-600"
          >
            {{ selectedQuality.hint }}
          </p>
          <p
            v-if="selectedQuality?.needsMerging"
            class="text-[9px] leading-relaxed text-mist-600"
          >
            Esta qualidade combina faixas de vídeo e áudio; o FFmpeg é obrigatório.
          </p>
          <p
            v-if="startedDownloadId"
            class="flex items-center gap-1 text-[9.5px] text-success-400"
          >
            <Icon name="check" :size="10" />
            Download enviado para a fila. Acompanhe abaixo.
          </p>
        </div>
      </section>

      <section v-else-if="selectedUrl && !analyzing" class="vd-panel px-3 py-3">
        <p class="text-[10.5px] font-medium text-mist-200">Fonte selecionada</p>
        <p class="mt-1 truncate font-mono text-[9px] text-mist-600">{{ selectedUrl }}</p>
        <button
          type="button"
          class="vd-btn-primary mt-2 h-8 px-3 text-[10.5px]"
          :disabled="analyzing"
          @click="analyze(selectedUrl)"
        >
          <Icon name="search" :size="11" />
          Analisar fonte
        </button>
      </section>

      <section v-if="recentDownloads.length" class="space-y-1.5">
        <div class="flex items-center justify-between px-0.5">
          <div class="flex items-center gap-2">
            <span class="vd-label">Downloads</span>
            <span class="vd-chip">{{ runningDownloads.length }} ativos</span>
          </div>
          <button
            type="button"
            class="text-[9.5px] text-mist-500 hover:text-mist-300"
            @click="openManager"
          >
            Ver tudo
          </button>
        </div>
        <DownloadCard
          v-for="download in recentDownloads"
          :key="download.id"
          :download="download"
          compact
          @cancel="cancelDownload"
          @open="openDownload"
        />
      </section>
    </div>

    <footer
      v-if="toast"
      class="vd-fade-in border-t border-white/8 px-3.5 py-2"
      :class="{
        'bg-success-400/10': toast.tone === 'success',
        'bg-danger-400/10': toast.tone === 'error'
      }"
    >
      <p
        class="flex items-start gap-1.5 text-[9.5px] leading-relaxed"
        :class="{
          'text-success-400': toast.tone === 'success',
          'text-danger-400': toast.tone === 'error',
          'text-mist-300': toast.tone === 'info'
        }"
      >
        <Icon
          :name="toast.tone === 'success' ? 'check' : toast.tone === 'error' ? 'alert' : 'clock'"
          :size="11"
          class="mt-0.5 shrink-0"
        />
        {{ toast.message }}
      </p>
    </footer>

    <footer
      v-else
      class="flex items-center justify-between border-t border-white/8 px-3.5 py-1.5"
    >
      <span class="text-[8.5px] text-mist-600">
        v{{ runtime.connection.hostVersion ?? '0.2.0' }} · somente uso pessoal
      </span>
      <button
        type="button"
        class="inline-flex items-center gap-1 text-[9px] text-mist-500 hover:text-mist-300"
        @click="openManager"
      >
        <Icon name="settings" :size="10" />
        Gerenciador
      </button>
    </footer>
  </main>
</template>
