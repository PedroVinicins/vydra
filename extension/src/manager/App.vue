<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import ConnectionBadge from '../components/ConnectionBadge.vue'
import Icon from '../components/Icon.vue'
import { useRuntime } from '../composables/useRuntime'
import { connectHost, errorMessage } from '../services/api'
import type { IconName } from '../components/icons'
import DownloadsView from './DownloadsView.vue'
import HistoryView from './HistoryView.vue'
import SettingsView from './SettingsView.vue'
import AboutView from './AboutView.vue'

type View = 'downloads' | 'history' | 'settings' | 'about'

interface NavItem {
  id: View
  label: string
  icon: IconName
  description: string
}

const NAV: NavItem[] = [
  {
    id: 'downloads',
    label: 'Downloads',
    icon: 'download',
    description: 'Fila, progresso e arquivos concluídos'
  },
  {
    id: 'history',
    label: 'Histórico',
    icon: 'clock',
    description: 'Registros salvos no banco local'
  },
  {
    id: 'settings',
    label: 'Configurações',
    icon: 'settings',
    description: 'Pasta, binários e padrões de download'
  },
  {
    id: 'about',
    label: 'Sobre',
    icon: 'sparkle',
    description: 'Versões, dependências e limites'
  }
]

const view = ref<View>('downloads')
const {
  state: runtime,
  runningDownloads,
  activeDownloads,
  connectionError,
  connectingManually,
  reconnect,
  refresh
} = useRuntime()
const refreshing = ref(false)
const actionError = ref<string | null>(null)

const current = computed(() => NAV.find((item) => item.id === view.value) ?? NAV[0]!)
const connected = computed(() => runtime.value.connection.state === 'connected')

async function refreshAll(): Promise<void> {
  refreshing.value = true
  actionError.value = null
  try {
    await refresh()
  } catch (error) {
    actionError.value = errorMessage(error)
  } finally {
    refreshing.value = false
  }
}

async function handleReconnect(): Promise<void> {
  actionError.value = null
  try {
    await reconnect()
  } catch (error) {
    actionError.value = errorMessage(error)
  }
}

onMounted(async () => {
  await refresh()
  if (!connected.value) {
    connectHost().catch(() => {
      /* o estado de conexão já é exibido no rodapé */
    })
  }
})
</script>

<template>
  <div class="flex h-screen overflow-hidden">
    <aside
      class="flex w-[228px] shrink-0 flex-col border-r border-white/8 bg-black/20 backdrop-blur-xl"
    >
      <div class="flex items-center gap-2.5 px-4 pt-5 pb-4">
        <div
          class="grid size-8 place-items-center rounded-[10px] bg-gradient-to-br from-accent-400 to-accent-600 text-white shadow-[0_6px_18px_rgba(111,111,242,0.32)]"
        >
          <Icon name="download" :size="15" :stroke-width="2" />
        </div>
        <div class="min-w-0">
          <p class="truncate text-[12.5px] font-semibold text-mist-100">Video Downloader</p>
          <p class="text-[9px] text-mist-500">Gerenciador pessoal</p>
        </div>
      </div>

      <nav class="flex-1 space-y-0.5 px-2">
        <button
          v-for="item in NAV"
          :key="item.id"
          type="button"
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors"
          :class="
            view === item.id
              ? 'bg-white/8 text-mist-100'
              : 'text-mist-400 hover:bg-white/5 hover:text-mist-200'
          "
          @click="view = item.id"
        >
          <Icon :name="item.icon" :size="14" :class="view === item.id ? 'text-accent-400' : ''" />
          <span class="flex-1 text-[11.5px] font-medium">{{ item.label }}</span>
          <span
            v-if="item.id === 'downloads' && activeDownloads.length"
            class="vd-chip-accent px-1.5 py-0"
          >
            {{ activeDownloads.length }}
          </span>
        </button>
      </nav>

      <div class="space-y-2 border-t border-white/8 px-3 py-3">
        <ConnectionBadge :connection="runtime.connection" @reconnect="handleReconnect" />
        <p
          v-if="connectionError || runtime.connection.error"
          class="line-clamp-3 text-[9px] leading-relaxed text-mist-600"
          :title="connectionError ?? runtime.connection.error ?? undefined"
        >
          {{ connectionError || runtime.connection.error }}
        </p>
        <p v-else class="text-[9px] leading-relaxed text-mist-600">
          Host v{{ runtime.connection.hostVersion ?? '—' }} · protocolo local
        </p>
        <button
          v-if="!connected"
          type="button"
          class="vd-btn-ghost h-7 w-full text-[10px]"
          :disabled="connectingManually"
          @click="handleReconnect"
        >
          <span v-if="connectingManually" class="vd-spinner" />
          <Icon v-else name="refresh" :size="11" />
          Conectar
        </button>
      </div>
    </aside>

    <div class="flex min-w-0 flex-1 flex-col">
      <header class="flex items-center gap-3 border-b border-white/8 px-6 py-4">
        <div class="min-w-0 flex-1">
          <h2 class="text-[15px] font-semibold tracking-[-0.01em] text-mist-100">
            {{ current.label }}
          </h2>
          <p class="mt-0.5 text-[10.5px] text-mist-500">{{ current.description }}</p>
        </div>
        <button
          type="button"
          class="vd-btn-ghost h-8 px-3 text-[10.5px]"
          :disabled="refreshing"
          @click="refreshAll"
        >
          <span v-if="refreshing" class="vd-spinner" />
          <Icon v-else name="refresh" :size="12" />
          Atualizar
        </button>
      </header>

      <p
        v-if="actionError"
        class="mx-6 mt-4 flex items-start gap-2 rounded-xl border border-danger-400/20 bg-danger-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-danger-400"
      >
        <Icon name="alert" :size="12" class="mt-0.5 shrink-0" />
        {{ actionError }}
      </p>

      <div class="vd-scroll min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <DownloadsView
          v-if="view === 'downloads'"
          :downloads="runtime.downloads"
          :active-count="runningDownloads.length"
          :connected="connected"
          @refresh="refreshAll"
        />
        <HistoryView v-else-if="view === 'history'" :enabled="connected" />
        <SettingsView v-else-if="view === 'settings'" :enabled="connected" />
        <AboutView v-else :enabled="connected" />
      </div>
    </div>
  </div>
</template>
