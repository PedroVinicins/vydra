<script setup lang="ts">
import { computed, ref } from 'vue'
import DownloadCard from '../components/DownloadCard.vue'
import EmptyState from '../components/EmptyState.vue'
import Icon from '../components/Icon.vue'
import { apiRequest, errorMessage } from '../services/api'
import { Commands, isTerminalState, type DownloadStatus } from '../shared/protocol'

const props = defineProps<{
  downloads: DownloadStatus[]
  activeCount: number
  connected: boolean
}>()

const emit = defineEmits<{ refresh: [] }>()

const actionError = ref<string | null>(null)

const active = computed(() => props.downloads.filter((item) => !isTerminalState(item.state)))
const finished = computed(() => props.downloads.filter((item) => isTerminalState(item.state)))
const completed = computed(
  () => props.downloads.filter((item) => item.state === 'completed').length
)
const failed = computed(
  () => props.downloads.filter((item) => item.state === 'failed').length
)
const cancelled = computed(
  () => props.downloads.filter((item) => item.state === 'cancelled').length
)

async function cancel(id: string): Promise<void> {
  actionError.value = null
  try {
    await apiRequest(Commands.CancelDownload, { downloadId: id })
    emit('refresh')
  } catch (error) {
    actionError.value = errorMessage(error)
  }
}

async function open(id: string): Promise<void> {
  actionError.value = null
  try {
    await apiRequest(Commands.OpenLocation, { downloadId: id })
  } catch (error) {
    actionError.value = errorMessage(error)
  }
}

async function openFolder(): Promise<void> {
  actionError.value = null
  try {
    await apiRequest(Commands.OpenLocation, {})
  } catch (error) {
    actionError.value = errorMessage(error)
  }
}
</script>

<template>
  <div class="space-y-5">
    <section class="grid grid-cols-2 gap-3 lg:grid-cols-4">
      <div class="vd-panel px-3.5 py-3">
        <p class="vd-label">Em andamento</p>
        <p class="mt-1 text-[20px] font-semibold tabular-nums text-mist-100">
          {{ active.length }}
        </p>
      </div>
      <div class="vd-panel px-3.5 py-3">
        <p class="vd-label">Concluídos</p>
        <p class="mt-1 text-[20px] font-semibold tabular-nums text-success-400">
          {{ completed }}
        </p>
      </div>
      <div class="vd-panel px-3.5 py-3">
        <p class="vd-label">Falharam</p>
        <p class="mt-1 text-[20px] font-semibold tabular-nums text-danger-400">{{ failed }}</p>
      </div>
      <div class="vd-panel px-3.5 py-3">
        <p class="vd-label">Cancelados</p>
        <p class="mt-1 text-[20px] font-semibold tabular-nums text-mist-400">
          {{ cancelled }}
        </p>
      </div>
    </section>

    <div
      v-if="actionError"
      class="flex items-start gap-2 rounded-xl border border-danger-400/20 bg-danger-400/10 px-3 py-2 text-[10.5px] leading-relaxed text-danger-400"
    >
      <Icon name="alert" :size="12" class="mt-0.5 shrink-0" />
      {{ actionError }}
    </div>

    <section class="space-y-2">
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          <h3 class="text-[12px] font-semibold text-mist-200">Fila e downloads ativos</h3>
          <span class="vd-chip-accent">{{ activeCount }}</span>
        </div>
        <button type="button" class="vd-btn-ghost h-7 px-2.5 text-[10px]" @click="openFolder">
          <Icon name="folder" :size="11" />
          Abrir pasta
        </button>
      </div>

      <div v-if="active.length" class="space-y-2">
        <DownloadCard
          v-for="download in active"
          :key="download.id"
          :download="download"
          show-url
          @cancel="cancel"
          @open="open"
        />
      </div>
      <div v-else class="vd-panel">
        <EmptyState
          icon="download"
          title="Nenhum download em andamento"
          :description="
            connected
              ? 'Abra o popup da extensão em uma página de vídeo para iniciar um download.'
              : 'Conecte o aplicativo local para ver e controlar os downloads.'
          "
        />
      </div>
    </section>

    <section class="space-y-2">
      <h3 class="text-[12px] font-semibold text-mist-200">Histórico desta sessão</h3>
      <div v-if="finished.length" class="space-y-2">
        <DownloadCard
          v-for="download in finished.slice(0, 40)"
          :key="download.id"
          :download="download"
          show-url
          @cancel="cancel"
          @open="open"
        />
      </div>
      <div v-else class="vd-panel">
        <EmptyState
          icon="clock"
          title="Nada concluído ainda"
          description="Downloads finalizados, cancelados ou com erro aparecem aqui e no histórico persistente."
        />
      </div>
    </section>
  </div>
</template>
