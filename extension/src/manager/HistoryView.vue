<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import EmptyState from '../components/EmptyState.vue'
import Icon from '../components/Icon.vue'
import { apiRequest, errorMessage } from '../services/api'
import {
  formatBytes,
  formatDate,
  stateLabel,
  stateTone,
  truncateMiddle
} from '../shared/format'
import {
  Commands,
  type DownloadState,
  type HistoryItem,
  type HistoryListPayload
} from '../shared/protocol'

const props = defineProps<{ enabled: boolean }>()

const items = ref<HistoryItem[]>([])
const total = ref(0)
const loading = ref(false)
const error = ref<string | null>(null)
const search = ref('')
const pendingDelete = ref<string | null>(null)
const busyId = ref<string | null>(null)

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase()
  if (!term) return items.value
  return items.value.filter(
    (item) =>
      item.title.toLowerCase().includes(term) ||
      item.url.toLowerCase().includes(term) ||
      (item.filePath ?? '').toLowerCase().includes(term)
  )
})

function statusOf(item: HistoryItem): DownloadState {
  return item.status as DownloadState
}

function chipClass(item: HistoryItem): string {
  switch (stateTone(statusOf(item))) {
    case 'success':
      return 'vd-chip-success'
    case 'warning':
      return 'vd-chip-warning'
    case 'danger':
      return 'vd-chip-danger'
    case 'info':
      return 'vd-chip-accent'
    default:
      return 'vd-chip'
  }
}

async function load(): Promise<void> {
  if (!props.enabled) return
  loading.value = true
  error.value = null
  try {
    const payload = await apiRequest<HistoryListPayload>(Commands.GetHistory, {
      limit: 200,
      offset: 0
    })
    items.value = payload.items
    total.value = payload.total
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    loading.value = false
  }
}

async function open(item: HistoryItem): Promise<void> {
  if (!item.filePath) {
    error.value = 'O arquivo não está mais associado a este registro.'
    return
  }
  busyId.value = item.id
  error.value = null
  try {
    await apiRequest(Commands.OpenLocation, { downloadId: item.id })
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    busyId.value = null
  }
}

async function remove(item: HistoryItem): Promise<void> {
  if (pendingDelete.value !== item.id) {
    pendingDelete.value = item.id
    return
  }
  busyId.value = item.id
  error.value = null
  try {
    await apiRequest(Commands.DeleteHistory, { downloadId: item.id })
    pendingDelete.value = null
    await load()
  } catch (caught) {
    error.value = errorMessage(caught)
  } finally {
    busyId.value = null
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
  <div class="space-y-4">
    <section class="flex flex-wrap items-center gap-2">
      <div class="relative min-w-[220px] flex-1">
        <Icon
          name="search"
          :size="12"
          class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-mist-600"
        />
        <input
          v-model="search"
          type="search"
          class="vd-input h-8 pl-7 text-[11px]"
          placeholder="Filtrar por título, URL ou caminho"
          autocomplete="off"
        />
      </div>
      <span class="vd-chip">{{ filtered.length }} de {{ total }} registros</span>
      <button
        type="button"
        class="vd-btn-ghost h-8 px-3 text-[10.5px]"
        :disabled="loading || !enabled"
        @click="load"
      >
        <span v-if="loading" class="vd-spinner" />
        <Icon v-else name="refresh" :size="12" />
        Recarregar
      </button>
    </section>

    <p
      v-if="error"
      class="flex items-start gap-2 rounded-xl border border-danger-400/20 bg-danger-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-danger-400"
    >
      <Icon name="alert" :size="12" class="mt-0.5 shrink-0" />
      {{ error }}
    </p>

    <p
      v-if="!enabled"
      class="rounded-xl border border-warning-400/20 bg-warning-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-warning-400"
    >
      Conecte o aplicativo local para consultar o histórico. Os registros ficam em um banco SQLite
      no seu Mac e não são enviados para nenhum servidor.
    </p>

    <div v-if="loading" class="space-y-2">
      <div v-for="index in 4" :key="index" class="h-14 animate-pulse rounded-xl bg-white/5" />
    </div>

    <div v-else-if="filtered.length" class="vd-panel divide-y divide-white/6 overflow-hidden">
      <article
        v-for="item in filtered"
        :key="item.id"
        class="flex items-center gap-3 px-3.5 py-2.5 transition-colors hover:bg-white/4"
      >
        <div
          class="grid size-8 shrink-0 place-items-center rounded-lg border border-white/10 bg-white/5 text-mist-400"
        >
          <Icon :name="item.audioFormat ? 'music' : 'play'" :size="12" filled />
        </div>

        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <p class="min-w-0 truncate text-[11.5px] font-medium text-mist-100" :title="item.title">
              {{ item.title || 'Sem título' }}
            </p>
            <span :class="chipClass(item)">{{ stateLabel(statusOf(item)) }}</span>
          </div>
          <p class="mt-0.5 truncate font-mono text-[9px] text-mist-600" :title="item.filePath ?? ''">
            {{ item.filePath ? truncateMiddle(item.filePath, 88) : truncateMiddle(item.url, 88) }}
          </p>
          <p v-if="item.error" class="mt-0.5 line-clamp-1 text-[9px] text-danger-400/90">
            {{ item.error }}
          </p>
        </div>

        <div class="hidden shrink-0 text-right sm:block">
          <p class="text-[9.5px] tabular-nums text-mist-400">
            {{ item.fileSize ? formatBytes(item.fileSize) : '—' }}
          </p>
          <p class="mt-0.5 text-[9px] text-mist-600">{{ formatDate(item.createdAt) }}</p>
        </div>

        <div class="flex shrink-0 items-center gap-1">
          <button
            type="button"
            class="vd-btn-icon size-7"
            title="Mostrar no Finder"
            :disabled="busyId === item.id || !item.filePath"
            @click="open(item)"
          >
            <Icon name="folder" :size="12" />
          </button>
          <button
            type="button"
            class="vd-btn-icon size-7"
            :class="pendingDelete === item.id ? 'bg-danger-400/15 text-danger-400' : ''"
            :title="
              pendingDelete === item.id
                ? 'Clique novamente para remover o registro (o arquivo é mantido)'
                : 'Remover registro do histórico (o arquivo é mantido)'
            "
            :disabled="busyId === item.id"
            @click="remove(item)"
          >
            <Icon :name="pendingDelete === item.id ? 'check' : 'trash'" :size="12" />
          </button>
        </div>
      </article>
    </div>

    <div v-else class="vd-panel">
      <EmptyState
        icon="clock"
        title="Histórico vazio"
        :description="
          search
            ? 'Nenhum registro corresponde ao filtro.'
            : 'Os downloads concluídos, cancelados e com erro aparecem aqui. Remover um registro não apaga o arquivo do disco.'
        "
      />
    </div>

    <p class="text-[9.5px] leading-relaxed text-mist-600">
      Remover um registro do histórico apaga apenas a linha no banco SQLite. O arquivo baixado
      continua na pasta de downloads.
    </p>
  </div>
</template>
