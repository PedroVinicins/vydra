import { defineConfig } from 'vite'
import { fileURLToPath } from 'node:url'

const entry = fileURLToPath(new URL('src/content/index.ts', import.meta.url))

/**
 * O script de conteúdo é compilado separadamente como IIFE: manifest V3 não
 * aceita scripts de conteúdo declarados como módulos ES.
 */
export default defineConfig({
  build: {
    outDir: 'dist',
    emptyOutDir: false,
    target: 'chrome110',
    lib: {
      entry,
      name: 'VideoDownloaderContent',
      formats: ['iife'],
      fileName: () => 'content.js'
    }
  }
})
