<script setup lang="ts">
import { computed } from 'vue'
import type { MediaCandidate, PageScan } from '../content/detect'
import { candidateKindLabel } from '../content/detect'
import Icon from '../components/Icon.vue'

const props = defineProps<{
  scan: PageScan | null
  scanning: boolean
  error: string | null
  selectedUrl: string
}>()

const emit = defineEmits<{ select: [candidate: MediaCandidate]; rescan: [] }>()

const candidates = computed(() => props.scan?.candidates ?? [])

const kindClass = (kind: MediaCandidate['kind']) => {
  switch (kind) {
    case 'html5':
    case 'direct':
      return 'vd-chip-accent'
    case 'audio':
      return 'vd-chip-warning'
    case 'stream':
      return 'vd-chip-warning'
    case 'embedded':
      return 'vd-chip'
    default:
      return 'vd-chip'
  }
}
</script>

<template>
  <section class="vd-panel px-3 py-2.5">
    <div class="mb-2 flex items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <span class="vd-label">Fontes na página</span>
        <span class="vd-chip">{{ candidates.length }}</span>
      </div>
      <button
        type="button"
        class="vd-btn-icon size-6"
        title="Analisar novamente"
        :disabled="scanning"
        @click="emit('rescan')"
      >
        <Icon :name="scanning ? 'refresh' : 'search'" :size="12" />
      </button>
    </div>

    <p v-if="error" class="mb-2 rounded-lg bg-danger-400/10 px-2 py-1.5 text-[9.5px] leading-relaxed text-danger-400">
      {{ error }}
    </p>

    <div v-if="scanning" class="space-y-1.5">
      <div v-for="index in 2" :key="index" class="h-9 animate-pulse rounded-lg bg-white/5" />
    </div>

    <div v-else-if="candidates.length" class="vd-scroll max-h-40 space-y-1 overflow-y-auto pr-0.5">
      <button
        v-for="candidate in candidates"
        :key="candidate.url"
        type="button"
        class="group flex w-full items-center gap-2 rounded-lg border px-2 py-1.5 text-left transition-colors"
        :class="
          selectedUrl === candidate.url
            ? 'border-accent-500/50 bg-accent-500/10'
            : 'border-transparent hover:border-white/10 hover:bg-white/5'
        "
        :title="candidate.detail ?? candidate.url"
        @click="emit('select', candidate)"
      >
        <span
          class="grid size-6 shrink-0 place-items-center rounded-md border border-white/10 bg-white/5 text-mist-400"
        >
          <Icon
            :name="candidate.kind === 'audio' ? 'music' : candidate.protected ? 'lock' : 'play'"
            :size="10"
            filled
          />
        </span>
        <span class="min-w-0 flex-1">
          <span class="flex items-center gap-1.5">
            <span class="truncate text-[10.5px] font-medium text-mist-200">{{ candidate.label }}</span>
            <span :class="kindClass(candidate.kind)">{{ candidateKindLabel(candidate.kind) }}</span>
            <span v-if="candidate.protected" class="vd-chip-danger">DRM</span>
          </span>
          <span class="mt-0.5 block truncate text-[9px] text-mist-600">{{ candidate.url }}</span>
        </span>
        <Icon name="chevron-right" :size="11" class="shrink-0 text-mist-600 group-hover:text-mist-400" />
      </button>
    </div>

    <p v-else class="px-1 py-2 text-[10px] leading-relaxed text-mist-600">
      Nenhuma fonte direta encontrada. Use a URL da página acima: o yt-dlp pode extrair a mídia
      mesmo quando o player não expõe um arquivo.
    </p>

    <div
      v-if="scan?.warnings.length"
      class="mt-2 space-y-1 rounded-lg border border-warning-400/15 bg-warning-400/[0.06] px-2 py-1.5"
    >
      <p
        v-for="warning in scan.warnings"
        :key="warning"
        class="flex gap-1.5 text-[9px] leading-relaxed text-warning-400/90"
      >
        <Icon name="alert" :size="10" class="mt-0.5 shrink-0" />
        {{ warning }}
      </p>
    </div>
  </section>
</template>
