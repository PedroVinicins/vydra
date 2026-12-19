<script setup lang="ts">
import { computed } from 'vue'
import {
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
  stateLabel,
  stateTone,
  truncateMiddle
} from '../shared/format'
import type { DownloadStatus } from '../shared/protocol'
import { canResumeState, isRunningState, isTerminalState } from '../shared/protocol'
import Icon from './Icon.vue'
import ProgressBar from './ProgressBar.vue'

const props = withDefaults(
  defineProps<{
    download: DownloadStatus
    compact?: boolean
    showUrl?: boolean
  }>(),
  { compact: false, showUrl: false }
)

const emit = defineEmits<{
  cancel: [id: string]
  pause: [id: string]
  resume: [id: string]
  restart: [id: string]
  remove: [id: string]
  open: [id: string]
}>()

const running = computed(() => isRunningState(props.download.state))
const terminal = computed(() => isTerminalState(props.download.state))
const resumable = computed(() => canResumeState(props.download))
const showProgress = computed(() => !terminal.value && props.download.progress > 0)
const percent = computed(() => formatPercent(props.download.progress))
const toneClass = computed(() => {
  switch (stateTone(props.download.state)) {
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
})
const barTone = computed(() => {
  switch (props.download.state) {
    case 'completed':
      return 'success' as const
    case 'failed':
    case 'restart_required':
      return 'danger' as const
    case 'cancelled':
      return 'neutral' as const
    default:
      return 'accent' as const
  }
})
const fileName = computed(() => {
  const path = props.download.filePath ?? props.download.filename
  if (!path) return null
  const parts = path.split(/[\\/]/)
  return parts[parts.length - 1] || path
})
const stats = computed(() => {
  const parts: string[] = []
  if (props.download.state === 'completed') {
    if (props.download.fileSize) parts.push(formatBytes(props.download.fileSize))
    return parts.join(' · ')
  }
  if (running.value) {
    const total = props.download.totalBytes
    if (total) {
      parts.push(`${formatBytes(props.download.downloadedBytes)} de ${formatBytes(total)}`)
    } else if (props.download.downloadedBytes) {
      parts.push(formatBytes(props.download.downloadedBytes))
    }
    if (props.download.speedBytesPerSecond) {
      parts.push(formatSpeed(props.download.speedBytesPerSecond))
    }
    if (props.download.etaSeconds != null) parts.push(`ETA ${formatEta(props.download.etaSeconds)}`)
    return parts.filter(Boolean).join(' · ')
  }
  // Pausado/interrompido: mostra o que já foi baixado, sem inventar velocidade.
  if (props.download.downloadedBytes) parts.push(formatBytes(props.download.downloadedBytes))
  if (props.download.attempt > 1) parts.push(`tentativa ${props.download.attempt}`)
  return parts.filter(Boolean).join(' · ')
})
const notice = computed(() => {
  if (props.download.state === 'restart_required') {
    return props.download.resumeReason ?? props.download.error
  }
  if (props.download.state === 'interrupted' || props.download.state === 'paused') {
    return props.download.resumeReason
  }
  if (props.download.state === 'failed') return props.download.error
  if (props.download.error && props.download.state !== 'completed') return props.download.error
  return null
})
</script>

<template>
  <article class="vd-panel-subtle px-3 py-2.5">
    <div class="flex items-start gap-2.5">
      <div
        class="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg border border-white/10 bg-white/5 text-mist-400"
      >
        <Icon :name="download.audioFormat ? 'music' : 'play'" :size="13" filled />
      </div>

      <div class="min-w-0 flex-1">
        <div class="flex items-start gap-2">
          <p class="min-w-0 flex-1 truncate text-[11.5px] font-medium text-mist-100">
            {{ download.title || 'Download' }}
          </p>
          <span :class="toneClass" class="shrink-0">{{ stateLabel(download.state) }}</span>
        </div>

        <div v-if="showProgress" class="mt-2 flex items-center gap-2">
          <ProgressBar
            :progress="download.progress"
            :active="download.state === 'downloading' || download.state === 'resuming'"
            :tone="barTone"
            :height="3"
            class="flex-1"
          />
          <span class="w-9 text-right text-[9.5px] tabular-nums text-mist-400">{{ percent }}</span>
        </div>

        <p v-if="stats" class="mt-1.5 text-[9.5px] tabular-nums text-mist-500">{{ stats }}</p>

        <p
          v-if="notice"
          class="mt-1.5 line-clamp-2 text-[9.5px] leading-relaxed"
          :class="download.state === 'restart_required' || download.state === 'failed'
            ? 'text-danger-400/90'
            : 'text-mist-400'"
        >
          {{ notice }}
        </p>

        <p v-if="fileName" class="mt-1 truncate font-mono text-[9px] text-mist-600" :title="fileName">
          {{ truncateMiddle(fileName, 52) }}
        </p>

        <p v-if="showUrl" class="mt-1 truncate text-[9px] text-mist-600" :title="download.url">
          {{ truncateMiddle(download.url, 70) }}
        </p>

        <div v-if="!compact" class="mt-2 flex flex-wrap items-center gap-2">
          <button
            v-if="running"
            type="button"
            class="vd-btn-ghost h-7 px-2.5 text-[10px]"
            @click="emit('pause', download.id)"
          >
            <Icon name="pause" :size="11" />
            Pausar
          </button>
          <button
            v-if="resumable"
            type="button"
            class="vd-btn-ghost h-7 px-2.5 text-[10px]"
            @click="emit('resume', download.id)"
          >
            <Icon name="play" :size="11" filled />
            Retomar
          </button>
          <button
            v-if="!running"
            type="button"
            class="vd-btn-ghost h-7 px-2.5 text-[10px]"
            @click="emit('restart', download.id)"
          >
            <Icon name="refresh" :size="11" />
            Reiniciar
          </button>
          <button
            v-if="running"
            type="button"
            class="vd-btn-danger h-7"
            @click="emit('cancel', download.id)"
          >
            <Icon name="close" :size="11" />
            Cancelar
          </button>
          <button
            v-if="download.state === 'completed' && download.filePath"
            type="button"
            class="vd-btn-ghost h-7 px-2.5 text-[10px]"
            @click="emit('open', download.id)"
          >
            <Icon name="folder" :size="11" />
            Mostrar
          </button>
          <button
            v-if="!running"
            type="button"
            class="vd-btn-ghost h-7 px-2.5 text-[10px] text-danger-400/80 hover:text-danger-400"
            @click="emit('remove', download.id)"
          >
            <Icon name="trash" :size="11" />
            Remover
          </button>
        </div>
      </div>
    </div>
  </article>
</template>
