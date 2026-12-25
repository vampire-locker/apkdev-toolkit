import { computed, getCurrentInstance, inject, provide, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

const ENVIRONMENT_KEY = Symbol('apkdev-environment')

export function createEnvironmentStore(runDoctor = () => invoke('doctor')) {
  const checks = ref([])
  const checking = ref(false)
  const checked = ref(false)
  const error = ref('')
  const awaitingCheck = ref(new Set())
  const missingOverride = ref(false)
  const needsRefresh = ref(false)
  let inFlight = null

  const status = computed(() => {
    if (missingOverride.value || awaitingCheck.value.size > 0) return 'missing'
    if (checks.value.length > 0) {
      return checks.value.every(c => c.available) ? 'ready' : 'missing'
    }
    if (checking.value) return 'checking'
    return ''
  })

  function refresh() {
    if (inFlight) return inFlight
    checking.value = true
    error.value = ''
    let settled = false
    let run = null
    run = (async () => {
      try {
        const result = await runDoctor()
        checks.value = Array.isArray(result) ? result : []
        checked.value = true
        awaitingCheck.value = new Set()
        missingOverride.value = false
        needsRefresh.value = false
        return checks.value
      } catch (e) {
        error.value = String(e)
        return null
      } finally {
        settled = true
        checking.value = false
        if (run && inFlight === run) inFlight = null
      }
    })()
    if (!settled) inFlight = run
    return run
  }

  function ensureChecked() {
    if (inFlight) return inFlight
    if (!checked.value || needsRefresh.value) return refresh()
    return Promise.resolve(checks.value)
  }

  function markInstalled(packageId) {
    const next = new Set(awaitingCheck.value)
    next.add(packageId)
    awaitingCheck.value = next
    missingOverride.value = true
  }

  function markMissing({ refreshOnVisit = false } = {}) {
    missingOverride.value = true
    if (refreshOnVisit) needsRefresh.value = true
  }

  return {
    checks,
    checking,
    checked,
    error,
    awaitingCheck,
    needsRefresh,
    status,
    refresh,
    ensureChecked,
    markInstalled,
    markMissing,
  }
}

export function provideEnvironment(store = createEnvironmentStore()) {
  if (getCurrentInstance()) provide(ENVIRONMENT_KEY, store)
  return store
}

export function useEnvironment() {
  return inject(ENVIRONMENT_KEY, null) ?? createEnvironmentStore()
}
