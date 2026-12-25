import { reactive, ref, watch } from 'vue'
import { actions } from './actions.js'
import { normalizeLocale } from './i18n.js'
import { normalizeTheme } from './theme.js'

const storageKey = 'apkdev.preferences.v1'

function load(storage) {
  try {
    return JSON.parse(storage().getItem(storageKey)) ?? {}
  } catch {
    return {}
  }
}

export function usePreferences(storage = () => globalThis.localStorage) {
  const saved = load(storage)
  const validPage = ['environment', 'settings'].includes(saved.active) || actions.some(item => item.id === saved.active)
  const active = ref(validPage ? saved.active : actions[0].id)
  const theme = ref(normalizeTheme(saved.theme))
  const locale = ref(normalizeLocale(saved.locale))
  const sidebarCollapsed = ref(saved.sidebarCollapsed === true)
  const logMultiProcess = ref(saved.logMultiProcess === true)
  const direct = ref(saved.direct !== false)
  const signing = reactive({
    keystore: typeof saved.keystore === 'string' ? saved.keystore : '',
    alias: typeof saved.alias === 'string' ? saved.alias : '',
    config: typeof saved.config === 'string' ? saved.config : '',
    profile: typeof saved.profile === 'string' && saved.profile ? saved.profile : 'release',
    storePassword: '',
    keyPassword: '',
  })

  // Persist only these fields. Never serialize the whole signing form.
  watch(() => ({
    active: active.value,
    theme: normalizeTheme(theme.value),
    locale: normalizeLocale(locale.value),
    sidebarCollapsed: Boolean(sidebarCollapsed.value),
    logMultiProcess: Boolean(logMultiProcess.value),
    direct: direct.value,
    keystore: signing.keystore,
    alias: signing.alias,
    config: signing.config,
    profile: signing.profile,
  }), value => {
    try {
      storage().setItem(storageKey, JSON.stringify(value))
    } catch {
      // Keep the current session usable even if WebView storage is unavailable.
    }
  }, { flush: 'sync' })

  function clearPasswords() {
    signing.storePassword = ''
    signing.keyPassword = ''
  }

  watch([direct, () => signing.keystore, () => signing.config, () => signing.profile],
    clearPasswords, { flush: 'sync' })

  // A profile can change on disk while another tool is open. A temporary null
  // during reloading blocks submission, but does not itself mean the key changed.
  const preview = ref(null)
  let lastKey
  function setPreview(profile) {
    if (profile) {
      if (profile.error || (lastKey && (lastKey.keystore !== profile.keystore || lastKey.alias !== profile.alias))) {
        clearPasswords()
      }
      lastKey = profile
    }
    preview.value = profile
  }

  return { active, theme, locale, sidebarCollapsed, logMultiProcess, direct, signing, preview, setPreview, clearPasswords }
}
