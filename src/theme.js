import { computed, getCurrentInstance, onBeforeUnmount, ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'

export const THEME_OPTIONS = [
  { id: 'light', label: '浅色', desc: '明亮清爽的浅色界面' },
  { id: 'dark', label: '深色', desc: '低眩光的深色界面' },
  { id: 'system', label: '跟随系统', desc: '自动与操作系统外观保持一致' },
]

const VALID_THEMES = new Set(THEME_OPTIONS.map(item => item.id))

export function normalizeTheme(value) {
  return typeof value === 'string' && VALID_THEMES.has(value) ? value : 'system'
}

export function resolveTheme(preference, systemDark = false) {
  const mode = normalizeTheme(preference)
  if (mode === 'system') return systemDark ? 'dark' : 'light'
  return mode
}

export function applyDocumentTheme(preference, systemDark = false, doc = globalThis.document) {
  const resolved = resolveTheme(preference, systemDark)
  if (doc?.documentElement) {
    doc.documentElement.dataset.theme = resolved
    doc.documentElement.style.colorScheme = resolved
  }
  return resolved
}

export function useTheme(preference, {
  matchMedia = globalThis.matchMedia?.bind(globalThis),
  doc = globalThis.document,
  syncNative = value => {
    if (isTauri()) invoke('set_window_theme', { theme: value }).catch(() => {})
  },
} = {}) {
  const media = typeof matchMedia === 'function'
    ? matchMedia('(prefers-color-scheme: dark)')
    : null
  const systemDark = ref(Boolean(media?.matches))
  const resolved = computed(() => resolveTheme(preference.value, systemDark.value))

  function onMediaChange(event) {
    systemDark.value = Boolean(event?.matches)
  }

  if (media) {
    if (typeof media.addEventListener === 'function') {
      media.addEventListener('change', onMediaChange)
    } else if (typeof media.addListener === 'function') {
      media.addListener(onMediaChange)
    }
  }

  const stop = watch([preference, systemDark], ([mode, dark]) => {
    const normalized = normalizeTheme(mode)
    applyDocumentTheme(normalized, dark, doc)
    syncNative?.(normalized)
  }, { immediate: true, flush: 'sync' })

  function dispose() {
    stop()
    if (!media) return
    if (typeof media.removeEventListener === 'function') {
      media.removeEventListener('change', onMediaChange)
    } else if (typeof media.removeListener === 'function') {
      media.removeListener(onMediaChange)
    }
  }

  if (getCurrentInstance()) onBeforeUnmount(dispose)

  return { systemDark, resolved, dispose }
}
