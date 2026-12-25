import { computed, getCurrentInstance, inject, onBeforeUnmount, provide, ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import zhCN from './locales/zh-CN.js'
import en from './locales/en.js'

const MESSAGES = {
  'zh-CN': zhCN,
  en,
}

export const LOCALE_OPTIONS = [
  { id: 'zh-CN', glyph: '中', labelKey: 'appearance.langZh' },
  { id: 'en', glyph: 'En', labelKey: 'appearance.langEn' },
  { id: 'system', glyph: '中 / En', labelKey: 'appearance.followSystem' },
]

const VALID_LOCALES = new Set(LOCALE_OPTIONS.map(item => item.id))
const I18N_KEY = Symbol('apkdev-i18n')

export function normalizeLocale(value) {
  return typeof value === 'string' && VALID_LOCALES.has(value) ? value : 'system'
}

export function detectSystemLocale(nav = globalThis.navigator) {
  const candidates = []
  if (Array.isArray(nav?.languages)) candidates.push(...nav.languages)
  if (typeof nav?.language === 'string') candidates.push(nav.language)
  for (const tag of candidates) {
    if (typeof tag !== 'string' || !tag.trim()) continue
    return /^zh(?:\b|-|_)/i.test(tag.trim()) ? 'zh-CN' : 'en'
  }
  return 'zh-CN'
}

export function resolveLocale(preference, systemLocale = 'zh-CN') {
  const mode = normalizeLocale(preference)
  if (mode === 'system') return systemLocale === 'en' ? 'en' : 'zh-CN'
  return mode
}

function lookup(table, key) {
  let cursor = table
  for (const segment of key.split('.')) {
    if (cursor == null || typeof cursor !== 'object' || !Object.hasOwn(cursor, segment)) {
      return undefined
    }
    cursor = cursor[segment]
  }
  return cursor
}

export function translate(locale, key, params = null) {
  const resolved = locale === 'en' ? 'en' : 'zh-CN'
  const raw = lookup(MESSAGES[resolved], key) ?? lookup(MESSAGES['zh-CN'], key)
  if (typeof raw !== 'string') return raw ?? key
  if (!params) return raw
  return raw.replace(/\{(\w+)\}/g, (_, name) => (params[name] ?? `{${name}}`))
}

export function useI18n(preference, {
  win = globalThis.window,
  doc = globalThis.document,
  nav = globalThis.navigator,
  syncNative = value => {
    if (isTauri()) invoke('set_app_locale', { locale: value }).catch(() => {})
  },
} = {}) {
  const systemLocale = ref(detectSystemLocale(nav))
  const locale = computed(() => resolveLocale(preference.value, systemLocale.value))

  function onLanguageChange() {
    systemLocale.value = detectSystemLocale(win?.navigator ?? nav)
  }

  if (typeof win?.addEventListener === 'function') {
    win.addEventListener('languagechange', onLanguageChange)
  }

  const stop = watch(locale, value => {
    if (doc?.documentElement) doc.documentElement.lang = value
    syncNative?.(value)
  }, { immediate: true, flush: 'sync' })

  function t(key, params) {
    return translate(locale.value, key, params)
  }

  function dispose() {
    stop()
    if (typeof win?.removeEventListener === 'function') {
      win.removeEventListener('languagechange', onLanguageChange)
    }
  }

  const api = { locale, systemLocale, t, dispose }
  if (getCurrentInstance()) {
    provide(I18N_KEY, api)
    onBeforeUnmount(dispose)
  }
  return api
}

const fallback = {
  locale: computed(() => 'zh-CN'),
  systemLocale: ref('zh-CN'),
  t: (key, params) => translate('zh-CN', key, params),
}

export function useT() {
  return inject(I18N_KEY, fallback)
}
