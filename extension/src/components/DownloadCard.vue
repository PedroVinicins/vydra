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
import { isTerminalState } from '../shared/protocol'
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

const emit = defineEmits<{ cancel: [id: string]; open: [id: string] }>()

const active = computed(() => !isTerminalState(props.download.state))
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
  if (active.value) {
    const total = props.download.totalBytes
    if (total) {
      parts.push(`${formatBytes(props.download.downloadedBytes)} de ${formatBytes(total)}`)
    } else if (props.download.downloadedBytes) {
      parts.push(formatBytes(props.download.downloadedBytes))
    }
    if (props.download.speedBytesPerSecond) parts.push(formatSpeed(props.download.speedBytesPerSecond))
    if (props.download.etaSeconds != null) parts.push(`ETA ${formatEta(props.download.etaSeconds)}`)
  }
  return parts.filter(Boolean).join(' · ')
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

        <div v-if="active" class="mt-2 flex items-center gap-2">
          <ProgressBar
            :progress="download.progress"
            :active="download.state === 'downloading'"
            :tone="barTone"
            :height="3"
            class="flex-1"
          />
          <span class="w-9 text-right text-[9.5px] tabular-nums text-mist-400">{{ percent }}</span>
        </div>

        <p v-if="stats" class="mt-1.5 text-[9.5px] tabular-nums text-mist-500">{{ stats }}</p>

        <p
          v-if="download.error && download.state !== 'completed'"
          class="mt-1.5 line-clamp-2 text-[9.5px] leading-relaxed text-danger-400/90"
        >
          {{ download.error }}
        </p>

        <p v-if="fileName" class="mt-1 truncate font-mono text-[9px] text-mist-600" :title="fileName">
          {{ truncateMiddle(fileName, 52) }}
        </p>

        <p v-if="showUrl" class="mt-1 truncate text-[9px] text-mist-600" :title="download.url">
          {{ truncateMiddle(download.url, 70) }}
        </p>

        <div v-if="!compact" class="mt-2 flex items-center gap-2">
          <button
            v-if="active"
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
            Mostrar no Finder
          </button>
        </div>
      </div>
    </div>
  </article>
</template>
