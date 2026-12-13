<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import Icon from '../components/Icon.vue'
import { apiRequest, errorMessage } from '../services/api'
import {
  Commands,
  PROTOCOL_VERSION,
  type DependenciesReport,
  type VersionPayload
} from '../shared/protocol'

const props = defineProps<{ enabled: boolean }>()

const version = ref<VersionPayload | null>(null)
const dependencies = ref<DependenciesReport | null>(null)
const error = ref<string | null>(null)
const loading = ref(false)

const ERRORS = [
  ['INVALID_URL', 'A URL não pôde ser interpretada ou não é HTTP/HTTPS.'],
  ['BLOCKED_URL', 'O host bloqueou endereços locais, privados ou de metadados.'],
  ['DEPENDENCY_MISSING', 'yt-dlp ou FFmpeg não foram encontrados.'],
  ['EXTRACTION_FAILED', 'O yt-dlp não conseguiu extrair a mídia da página.'],
  ['DOWNLOAD_FAILED', 'O processo de download falhou; veja o erro do yt-dlp.'],
  ['HOST_UNAVAILABLE', 'A porta com o aplicativo local foi encerrada.'],
  ['TIMEOUT', 'O host não respondeu dentro do limite de tempo.']
]

async function load(): Promise<void> {
  if (!props.enabled) return
  loading.value = true
  error.value = null
  try {
    const [versionPayload, deps] = await Promise.all([
      apiRequest<VersionPayload>(Commands.GetVersion),
      apiRequest<DependenciesReport>(Commands.CheckDependencies)
    ])
    version.value = versionPayload
    dependencies.value = deps
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    loading.value = false
  }
}

onMounted(load)
watch(
  () => props.enabled,
  (enabled) => {
    if (enabled) void load()
  }
)
</script>

<template>
  <div class="max-w-[760px] space-y-4">
    <p
      v-if="error"
      class="flex items-start gap-2 rounded-xl border border-danger-400/20 bg-danger-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-danger-400"
    >
      <Icon name="alert" :size="12" class="mt-0.5 shrink-0" />
      {{ error }}
    </p>

    <section class="vd-panel px-4 py-4">
      <div class="flex items-start gap-3">
        <div
          class="grid size-10 shrink-0 place-items-center rounded-xl bg-gradient-to-br from-accent-400 to-accent-600 text-white shadow-[0_8px_22px_rgba(111,111,242,0.32)]"
        >
          <Icon name="download" :size="18" :stroke-width="2" />
        </div>
        <div class="min-w-0">
          <h3 class="text-[14px] font-semibold text-mist-100">Video Downloader</h3>
          <p class="mt-0.5 text-[10.5px] leading-relaxed text-mist-400">
            Extensão pessoal para macOS que usa yt-dlp e FFmpeg localmente, sem enviar URLs,
            arquivos ou histórico para servidores de terceiros.
          </p>
          <div class="mt-2 flex flex-wrap gap-1.5">
            <span class="vd-chip-accent">Extensão MV3</span>
            <span class="vd-chip">Vue 3 + TypeScript</span>
            <span class="vd-chip">Host nativo em Rust</span>
            <span class="vd-chip">SQLite local</span>
          </div>
        </div>
      </div>
    </section>

    <section v-if="loading" class="vd-panel px-4 py-4">
      <div class="flex items-center gap-2 text-[10.5px] text-mist-400">
        <span class="vd-spinner" />
        Consultando o host local…
      </div>
    </section>

    <section v-else class="grid gap-3 sm:grid-cols-2">
      <div class="vd-panel px-4 py-3">
        <p class="vd-label">Host local</p>
        <p class="mt-1 text-[18px] font-semibold tabular-nums text-mist-100">
          {{ version?.hostVersion ?? '—' }}
        </p>
        <p class="mt-0.5 text-[9.5px] text-mist-500">
          Protocolo {{ version?.protocolVersion ?? PROTOCOL_VERSION }}
        </p>
      </div>
      <div class="vd-panel px-4 py-3">
        <p class="vd-label">Plataforma</p>
        <p class="mt-1 text-[18px] font-semibold text-mist-100">
          {{ version ? `${version.os} · ${version.arch}` : '—' }}
        </p>
        <p class="mt-0.5 text-[9.5px] text-mist-500">Native Messaging stdio</p>
      </div>
    </section>

    <section class="vd-panel space-y-2 px-4 py-4">
      <h3 class="text-[12px] font-semibold text-mist-100">Dependências detectadas</h3>
      <div class="grid gap-2 sm:grid-cols-2">
        <div
          v-for="dependency in [dependencies?.ytDlp, dependencies?.ffmpeg]"
          :key="dependency?.name ?? 'pendente'"
          class="vd-panel-subtle px-3 py-2"
        >
          <div class="flex items-center justify-between">
            <span class="text-[11px] font-medium text-mist-200">
              {{ dependency?.name ?? 'Aguardando conexão' }}
            </span>
            <span
              v-if="dependency"
              class="text-[9px] font-semibold"
              :class="dependency.available ? 'text-success-400' : 'text-danger-400'"
            >
              {{ dependency.available ? 'OK' : 'AUSENTE' }}
            </span>
          </div>
          <p class="mt-1 truncate font-mono text-[9px] text-mist-600">
            {{ dependency?.path ?? '—' }}
          </p>
          <p v-if="dependency?.version" class="mt-0.5 truncate text-[9px] text-mist-500">
            {{ dependency.version }}
          </p>
        </div>
      </div>
      <p v-if="dependencies" class="text-[9px] text-mist-600">
        Configuração: <span class="font-mono">{{ dependencies.configPath }}</span>
      </p>
    </section>

    <section class="vd-panel space-y-2 px-4 py-4">
      <h3 class="text-[12px] font-semibold text-mist-100">Limites conhecidos</h3>
      <ul class="space-y-1.5 text-[10px] leading-relaxed text-mist-400">
        <li class="flex gap-2">
          <Icon name="lock" :size="11" class="mt-0.5 shrink-0 text-mist-600" />
          Não contorna DRM, paywall ou autenticação. Conteúdo protegido é recusado quando o
          yt-dlp ou o player indicam proteção.
        </li>
        <li class="flex gap-2">
          <Icon name="link" :size="11" class="mt-0.5 shrink-0 text-mist-600" />
          A detecção na página é heurística. Players com MSE/blob podem não expor um arquivo
          direto; nesses casos, a URL da página é enviada ao yt-dlp.
        </li>
        <li class="flex gap-2">
          <Icon name="monitor" :size="11" class="mt-0.5 shrink-0 text-mist-600" />
          A porta com o host nativo pode ser encerrada quando o Chrome suspende o service worker.
          O host não é um daemon permanente; downloads ativos podem ser interrompidos nesse caso.
        </li>
        <li class="flex gap-2">
          <Icon name="alert" :size="11" class="mt-0.5 shrink-0 text-mist-600" />
          Alguns sites exigem um runtime JavaScript (por exemplo, Deno) para resolver desafios do
          YouTube. Sem ele, a extração pode falhar e o erro é exibido sem esconder a causa.
        </li>
      </ul>
    </section>

    <section class="vd-panel space-y-2 px-4 py-4">
      <h3 class="text-[12px] font-semibold text-mist-100">Códigos de erro</h3>
      <div class="grid gap-1.5 sm:grid-cols-2">
        <div v-for="[code, description] in ERRORS" :key="code" class="flex gap-2">
          <span class="shrink-0 font-mono text-[9px] text-mist-500">{{ code }}</span>
          <span class="text-[9px] leading-relaxed text-mist-600">{{ description }}</span>
        </div>
      </div>
    </section>

    <p class="px-1 text-[9px] leading-relaxed text-mist-600">
      Use somente com conteúdo que você tem direito de baixar. A documentação completa do projeto
      fica em <span class="font-mono">docs/</span>, no repositório local.
    </p>
  </div>
</template>
