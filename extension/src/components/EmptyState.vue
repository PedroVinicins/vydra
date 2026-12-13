<script setup lang="ts">
import Icon from './Icon.vue'

defineProps<{
  icon?: 'play' | 'download' | 'search' | 'folder' | 'clock' | 'alert' | 'music'
  title: string
  description?: string
}>()
</script>

<template>
  <div class="flex flex-col items-center justify-center gap-2 px-6 py-8 text-center">
    <div class="grid size-10 place-items-center rounded-xl border border-white/8 bg-white/4 text-mist-500">
      <Icon :name="icon ?? 'play'" :size="17" />
    </div>
    <p class="text-[12px] font-medium text-mist-300">{{ title }}</p>
    <p v-if="description" class="max-w-[260px] text-[10.5px] leading-relaxed text-mist-600">
      {{ description }}
    </p>
    <slot />
  </div>
</template>
