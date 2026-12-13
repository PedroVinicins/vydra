<script setup lang="ts">
import { computed } from 'vue'
import type { ConnectionState } from '../shared/runtime'
import Icon from './Icon.vue'

const props = defineProps<{
  connection: ConnectionState
}>()

const emit = defineEmits<{ reconnect: [] }>()

const label = computed(() => {
  switch (props.connection.state) {
    case 'connected':
      return 'Conectado'
    case 'connecting':
      return 'Conectando'
    case 'disconnected':
      return 'Desconectado'
    default:
      return 'Verificando'
  }
})

const tone = computed(() => {
  switch (props.connection.state) {
    case 'connected':
      return 'vd-chip-success'
    case 'connecting':
      return 'vd-chip-warning'
    case 'disconnected':
      return 'vd-chip-danger'
    default:
      return 'vd-chip'
  }
})

const dotClass = computed(() => {
  switch (props.connection.state) {
    case 'connected':
      return 'bg-success-400'
    case 'connecting':
      return 'bg-warning-400 animate-pulse'
    case 'disconnected':
      return 'bg-danger-400'
    default:
      return 'bg-mist-500 animate-pulse'
  }
})
</script>

<template>
  <button
    type="button"
    :class="tone"
    class="cursor-pointer transition-opacity hover:opacity-85"
    :title="
      connection.state === 'connected'
        ? `Host local v${connection.hostVersion ?? '?'}`
        : connection.error ?? 'Clique para tentar reconectar'
    "
    @click="emit('reconnect')"
  >
    <span class="size-1.5 rounded-full" :class="dotClass" />
    {{ label }}
    <Icon
      v-if="connection.state === 'disconnected'"
      name="refresh"
      :size="10"
      class="opacity-70"
    />
  </button>
</template>
