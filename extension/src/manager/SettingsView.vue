<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import Icon from '../components/Icon.vue'
import { apiRequest, errorMessage } from '../services/api'
import {
  Commands,
  type AppConfig,
  type DependenciesReport,
  type DependencyInfo
} from '../shared/protocol'

const props = defineProps<{ enabled: boolean }>()

const loading = ref(false)
const saving = ref(false)
const checking = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const dependencies = ref<DependenciesReport | null>(null)

const form = ref<AppConfig>({
  downloadDir: '',
  ytDlpPath: null,
  ffmpegPath: null,
  maxConcurrentDownloads: 2,
  defaultContainer: 'mp4',
  defaultQuality: 'best'
})

const QUALITIES = [
  { value: 'best', label: 'Melhor disponível' },
  { value: '2160p', label: '2160p (4K)' },
  { value: '1440p', label: '1440p' },
  { value: '1080p', label: '1080p' },
  { value: '720p', label: '720p' },
  { value: '480p', label: '480p' },
  { value: '360p', label: '360p' },
  { value: 'audio-only', label: 'Somente áudio' }
]

const CONTAINERS = [
  { value: 'mp4', label: 'MP4' },
  { value: 'webm', label: 'WebM' },
  { value: 'mkv', label: 'MKV' },
  { value: 'original', label: 'Manter original' }
]

const dirty = ref(false)
const canSave = computed(() => !!form.value.downloadDir.trim() && !saving.value)

function markDirty(): void {
  dirty.value = true
  notice.value = null
}

async function loadConfig(): Promise<void> {
  if (!props.enabled) return
  loading.value = true
  error.value = null
  try {
    form.value = await apiRequest<AppConfig>(Commands.GetConfig)
    dirty.value = false
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  saving.value = true
  error.value = null
  notice.value = null
  try {
    const saved = await apiRequest<AppConfig>(Commands.SetConfig, {
      config: {
        downloadDir: form.value.downloadDir.trim(),
        ytDlpPath: form.value.ytDlpPath?.trim() || null,
        ffmpegPath: form.value.ffmpegPath?.trim() || null,
        maxConcurrentDownloads: form.value.maxConcurrentDownloads,
        defaultContainer: form.value.defaultContainer,
        defaultQuality: form.value.defaultQuality
      }
    })
    form.value = saved
    dirty.value = false
    notice.value = 'Configuração salva. Novos downloads já usam estes valores.'
    await checkDependencies(false)
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    saving.value = false
  }
}

async function checkDependencies(showSpinner = true): Promise<void> {
  if (!props.enabled) return
  if (showSpinner) checking.value = true
  error.value = null
  try {
    dependencies.value = await apiRequest<DependenciesReport>(Commands.CheckDependencies)
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    if (showSpinner) checking.value = false
  }
}

async function openFolder(): Promise<void> {
  error.value = null
  try {
    await apiRequest(Commands.OpenLocation, {})
  } catch (caught) {
    error.value = errorMessage(caught)
  }
}

function dependencyTone(dependency: DependencyInfo): string {
  return dependency.available ? 'text-success-400' : 'text-danger-400'
}

onMounted(async () => {
  await loadConfig()
  await checkDependencies()
})

watch(
  () => props.enabled,
  (enabled) => {
    if (!enabled) return
    void loadConfig()
    void checkDependencies()
  }
)
</script>

<template>
  <div class="max-w-[760px] space-y-4">
    <p
      v-if="!enabled"
      class="rounded-xl border border-warning-400/20 bg-warning-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-warning-400"
    >
      Conecte o aplicativo local para ler e alterar a configuração. O arquivo fica no seu Mac e
      nunca é enviado para a rede.
    </p>

    <p
      v-if="error"
      class="flex items-start gap-2 rounded-xl border border-danger-400/20 bg-danger-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-danger-400"
    >
      <Icon name="alert" :size="12" class="mt-0.5 shrink-0" />
      {{ error }}
    </p>
    <p
      v-if="notice"
      class="flex items-start gap-2 rounded-xl border border-success-400/20 bg-success-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-success-400"
    >
      <Icon name="check" :size="12" class="mt-0.5 shrink-0" />
      {{ notice }}
    </p>

    <section class="vd-panel space-y-3 px-4 py-4">
      <div class="flex items-center gap-2">
        <Icon name="folder" :size="14" class="text-accent-400" />
        <h3 class="text-[12px] font-semibold text-mist-100">Armazenamento</h3>
      </div>

      <div>
        <label class="vd-label" for="download-dir">Pasta de downloads</label>
        <div class="mt-1 flex gap-2">
          <input
            id="download-dir"
            v-model="form.downloadDir"
            class="vd-input flex-1"
            type="text"
            spellcheck="false"
            placeholder="~/Downloads/VideoDownloader"
            @input="markDirty"
          />
          <button
            type="button"
            class="vd-btn-ghost shrink-0 px-3"
            :disabled="!enabled"
            @click="openFolder"
          >
            <Icon name="folder" :size="12" />
            Abrir
          </button>
        </div>
        <p class="mt-1 text-[9.5px] leading-relaxed text-mist-600">
          Caminhos absolutos ou com <code class="font-mono">~</code> são aceitos. A pasta é criada
          automaticamente e testada antes de salvar.
        </p>
      </div>
    </section>

    <section class="vd-panel space-y-3 px-4 py-4">
      <div class="flex items-center gap-2">
        <Icon name="monitor" :size="14" class="text-accent-400" />
        <h3 class="text-[12px] font-semibold text-mist-100">Binários</h3>
      </div>

      <div class="grid gap-3 sm:grid-cols-2">
        <div>
          <label class="vd-label" for="ytdlp-path">yt-dlp (opcional)</label>
          <input
            id="ytdlp-path"
            v-model="form.ytDlpPath"
            class="vd-input mt-1 font-mono text-[11px]"
            type="text"
            spellcheck="false"
            placeholder="Detectar automaticamente"
            @input="markDirty"
          />
        </div>
        <div>
          <label class="vd-label" for="ffmpeg-path">FFmpeg (opcional)</label>
          <input
            id="ffmpeg-path"
            v-model="form.ffmpegPath"
            class="vd-input mt-1 font-mono text-[11px]"
            type="text"
            spellcheck="false"
            placeholder="Detectar automaticamente"
            @input="markDirty"
          />
        </div>
      </div>
      <p class="text-[9.5px] leading-relaxed text-mist-600">
        Deixe em branco para procurar em <code class="font-mono">~/.local/bin</code>,
        <code class="font-mono">/opt/homebrew/bin</code>, <code class="font-mono">/usr/local/bin</code>,
        <code class="font-mono">/usr/bin</code>, <code class="font-mono">/bin</code> e no PATH do
        host. Um caminho configurado inválido gera erro explícito.
      </p>
    </section>

    <section class="vd-panel space-y-3 px-4 py-4">
      <div class="flex items-center gap-2">
        <Icon name="download" :size="14" class="text-accent-400" />
        <h3 class="text-[12px] font-semibold text-mist-100">Padrões de download</h3>
      </div>

      <div class="grid gap-3 sm:grid-cols-3">
        <div>
          <label class="vd-label" for="default-container">Contêiner</label>
          <select
            id="default-container"
            v-model="form.defaultContainer"
            class="vd-select mt-1"
            :disabled="!enabled"
            @change="markDirty"
          >
            <option v-for="item in CONTAINERS" :key="item.value" :value="item.value">
              {{ item.label }}
            </option>
          </select>
        </div>
        <div>
          <label class="vd-label" for="default-quality">Qualidade</label>
          <select
            id="default-quality"
            v-model="form.defaultQuality"
            class="vd-select mt-1"
            :disabled="!enabled"
            @change="markDirty"
          >
            <option v-for="item in QUALITIES" :key="item.value" :value="item.value">
              {{ item.label }}
            </option>
          </select>
        </div>
        <div>
          <label class="vd-label" for="max-concurrent">Downloads simultâneos</label>
          <select
            id="max-concurrent"
            v-model.number="form.maxConcurrentDownloads"
            class="vd-select mt-1"
            :disabled="!enabled"
            @change="markDirty"
          >
            <option v-for="value in [1, 2, 3, 4, 5, 6]" :key="value" :value="value">
              {{ value }}
            </option>
          </select>
        </div>
      </div>
      <p class="text-[9.5px] leading-relaxed text-mist-600">
        A qualidade padrão é aplicada quando a opção existe na mídia analisada; caso contrário, a
        melhor disponível é escolhida.
      </p>

      <div class="flex items-center gap-2 pt-1">
        <button
          type="button"
          class="vd-btn-primary px-4"
          :disabled="!canSave || !enabled"
          @click="save"
        >
          <span v-if="saving" class="vd-spinner" />
          <Icon v-else name="check" :size="12" />
          {{ saving ? 'Salvando…' : 'Salvar configuração' }}
        </button>
        <span v-if="dirty" class="text-[9.5px] text-warning-400">Alterações não salvas</span>
        <button
          type="button"
          class="vd-btn-ghost ml-auto px-3"
          :disabled="!enabled || loading"
          @click="loadConfig"
        >
          <Icon name="refresh" :size="12" />
          Descartar
        </button>
      </div>
    </section>

    <section class="vd-panel space-y-3 px-4 py-4">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Icon name="check" :size="14" class="text-accent-400" />
          <h3 class="text-[12px] font-semibold text-mist-100">Diagnóstico</h3>
        </div>
        <button
          type="button"
          class="vd-btn-ghost h-7 px-2.5 text-[10px]"
          :disabled="!enabled || checking"
          @click="checkDependencies()"
        >
          <span v-if="checking" class="vd-spinner" />
          <Icon v-else name="refresh" :size="11" />
          Verificar dependências
        </button>
      </div>

      <div v-if="dependencies" class="grid gap-2 sm:grid-cols-2">
        <div
          v-for="dependency in [dependencies.ytDlp, dependencies.ffmpeg]"
          :key="dependency.name"
          class="vd-panel-subtle px-3 py-2"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="text-[11px] font-medium text-mist-200">{{ dependency.name }}</span>
            <span
              class="inline-flex items-center gap-1 text-[9px] font-semibold"
              :class="dependencyTone(dependency)"
            >
              <Icon :name="dependency.available ? 'check' : 'alert'" :size="10" />
              {{ dependency.available ? 'Disponível' : 'Ausente' }}
            </span>
          </div>
          <p class="mt-1 truncate font-mono text-[9px] text-mist-600" :title="dependency.path ?? ''">
            {{ dependency.path ?? 'não localizado' }}
          </p>
          <p v-if="dependency.version" class="mt-0.5 truncate text-[9px] text-mist-500">
            {{ dependency.version }}
          </p>
          <p v-if="dependency.error" class="mt-0.5 text-[9px] leading-relaxed text-danger-400/90">
            {{ dependency.error }}
          </p>
        </div>
      </div>

      <div v-if="dependencies" class="space-y-1 border-t border-white/6 pt-2">
        <p class="flex flex-wrap gap-x-2 text-[9px] text-mist-500">
          <span class="text-mist-600">Pasta:</span>
          <span class="font-mono">{{ dependencies.downloadDir }}</span>
          <span :class="dependencies.downloadDirWritable ? 'text-success-400' : 'text-danger-400'">
            {{ dependencies.downloadDirWritable ? '(gravável)' : '(sem permissão de escrita)' }}
          </span>
        </p>
        <p class="flex flex-wrap gap-x-2 text-[9px] text-mist-500">
          <span class="text-mist-600">Config:</span>
          <span class="font-mono">{{ dependencies.configPath }}</span>
        </p>
        <p class="flex flex-wrap gap-x-2 text-[9px] text-mist-500">
          <span class="text-mist-600">Histórico:</span>
          <span class="font-mono">{{ dependencies.historyPath }}</span>
        </p>
      </div>
    </section>
  </div>
</template>
