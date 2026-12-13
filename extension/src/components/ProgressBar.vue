<script setup lang="ts">
import { computed } from 'vue'
import { clampProgress } from '../shared/format'

const props = withDefaults(
  defineProps<{
    progress: number
    active?: boolean
    tone?: 'accent' | 'success' | 'danger' | 'neutral'
    height?: number
  }>(),
  { active: false, tone: 'accent', height: 4 }
)

const width = computed(() => `${clampProgress(props.progress)}%`)
const toneClass = computed(() => {
  switch (props.tone) {
    case 'success':
      return 'bg-success-400'
    case 'danger':
      return 'bg-danger-400'
    case 'neutral':
      return 'bg-mist-600'
    default:
      return 'bg-accent-500'
  }
})
</script>

<template>
  <div
    class="overflow-hidden rounded-full bg-white/8"
    :style="{ height: `${height}px` }"
    role="progressbar"
    :aria-valuenow="Math.round(progress)"
    aria-valuemin="0"
    aria-valuemax="100"
  >
    <div
      class="h-full rounded-full transition-[width] duration-500 ease-out"
      :class="[toneClass, active ? 'vd-shimmer' : '']"
      :style="{ width }"
    />
  </div>
</template>
