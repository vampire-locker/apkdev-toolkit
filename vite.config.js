import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  plugins: [vue()],
  // dist/ is also a documented destination for user-generated APKs.
  build: { outDir: 'dist-desktop' },
  clearScreen: false,
  server: { host: '127.0.0.1', watch: { ignored: ['**/src-tauri/**'] } },
})
