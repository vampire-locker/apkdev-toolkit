import { computed, getCurrentInstance, inject, provide, ref } from 'vue'
import { Channel, invoke } from '@tauri-apps/api/core'

const ENVIRONMENT_KEY = Symbol('apkdev-environment')

export const PACKAGE_ORDER = ['java', 'apktool', 'platform-tools', 'build-tools']

export function normalizeInstallError(err) {
  if (err && typeof err === 'object' && typeof err.summary === 'string') {
    return {
      kind: err.kind || 'other',
      summary: err.summary,
      detail: typeof err.detail === 'string' ? err.detail : '',
    }
  }
  return {
    kind: 'other',
    summary: err instanceof Error ? err.message : String(err),
    detail: '',
  }
}

function defaultOps() {
  return {
    installTool(name, acceptedAndroidLicense, onProgress) {
      const channel = new Channel()
      channel.onmessage = progress => onProgress?.(progress)
      return invoke('install_tool', { name, acceptedAndroidLicense, onProgress: channel })
    },
    cancelInstall() {
      return invoke('cancel_install')
    },
    importTool(name, path) {
      return invoke('import_tool', { name, path })
    },
  }
}

export function createEnvironmentStore(runDoctor = () => invoke('doctor'), customOps = null) {
  const ops = { ...defaultOps(), ...(customOps || {}) }
  const checks = ref([])
  const checking = ref(false)
  const checked = ref(false)
  const error = ref('')
  const awaitingCheck = ref(new Set())
  const missingOverride = ref(false)
  const needsRefresh = ref(false)

  // Persistent background installation queue & per-component progress/errors.
  const activeInstall = ref(null)
  const queue = ref([])
  const installErrors = ref({})
  const batchSummary = ref(null)
  const batchTotal = ref(0)
  const batchCompleted = ref(0)

  let inFlight = null
  let draining = false

  const installing = computed(() => activeInstall.value !== null || queue.value.length > 0)

  const status = computed(() => {
    if (installing.value) return 'installing'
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

  function clearInstallError(id) {
    if (!installErrors.value[id]) return
    const next = { ...installErrors.value }
    delete next[id]
    installErrors.value = next
  }

  function clearBatchSummary() {
    batchSummary.value = null
  }

  function isQueued(id) {
    return queue.value.some(item => item.id === id)
  }

  function removeFromQueue(id) {
    const before = queue.value.length
    queue.value = queue.value.filter(item => item.id !== id)
    if (queue.value.length < before && batchTotal.value > 0) {
      batchTotal.value = Math.max(batchCompleted.value + (activeInstall.value ? 1 : 0), batchTotal.value - 1)
    }
  }

  async function drainQueue() {
    if (draining) return
    draining = true
    const installedIds = []
    const failedIds = []
    let cancelledCount = 0

    try {
      while (queue.value.length > 0) {
        const [item, ...rest] = queue.value
        queue.value = rest
        clearInstallError(item.id)
        activeInstall.value = {
          id: item.id,
          stage: 'downloading',
          downloaded: 0,
          total: 0,
          speedBps: 0,
          attempt: 1,
          maxAttempts: 3,
          message: '',
        }
        try {
          await ops.installTool(item.id, item.acceptedAndroidLicense, progress => {
            if (!activeInstall.value || activeInstall.value.id !== item.id) return
            activeInstall.value = {
              id: item.id,
              stage: progress.stage || 'downloading',
              downloaded: Number(progress.downloaded) || 0,
              total: Number(progress.total) || 0,
              speedBps: Number(progress.speedBps) || 0,
              attempt: Number(progress.attempt) || 1,
              maxAttempts: Number(progress.maxAttempts) || 3,
              message: progress.message || '',
            }
          })
          if (activeInstall.value?.id === item.id) {
            activeInstall.value = {
              ...activeInstall.value,
              stage: 'checking',
              speedBps: 0,
            }
          }
          await refresh()
          installedIds.push(item.id)
        } catch (e) {
          const normalized = normalizeInstallError(e)
          if (normalized.kind === 'cancelled') {
            cancelledCount++
          } else {
            installErrors.value = { ...installErrors.value, [item.id]: normalized }
            failedIds.push(item.id)
          }
        } finally {
          batchCompleted.value += 1
        }
      }
    } finally {
      activeInstall.value = null
      draining = false
      const ran = installedIds.length + failedIds.length + cancelledCount
      if (ran > 1 || (installedIds.length > 0 && failedIds.length === 0)) {
        batchSummary.value = {
          installed: installedIds,
          failed: failedIds,
          cancelled: cancelledCount,
        }
      }
      batchTotal.value = 0
      batchCompleted.value = 0
    }
  }

  function enqueue(ids, { acceptedAndroidLicense = false } = {}) {
    const list = (Array.isArray(ids) ? ids : [ids]).filter(Boolean)
    const ordered = [...new Set(list)].sort((a, b) => {
      const ia = PACKAGE_ORDER.indexOf(a)
      const ib = PACKAGE_ORDER.indexOf(b)
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib)
    })
    const additions = []
    for (const id of ordered) {
      if (activeInstall.value?.id === id || isQueued(id)) continue
      clearInstallError(id)
      additions.push({ id, acceptedAndroidLicense })
    }
    if (!additions.length) return
    batchSummary.value = null
    if (!draining) {
      batchTotal.value = additions.length
      batchCompleted.value = 0
    } else {
      batchTotal.value += additions.length
    }
    queue.value = [...queue.value, ...additions]
    void drainQueue()
  }

  async function cancelInstall({ clearQueue = false } = {}) {
    if (clearQueue) {
      queue.value = []
    }
    if (activeInstall.value) {
      try {
        await ops.cancelInstall()
      } catch {
        // Ignore if backend already completed.
      }
    }
  }

  async function importLocal(id, path) {
    if (!path || activeInstall.value?.id === id) return false
    clearInstallError(id)
    batchSummary.value = null
    const wasIdle = !activeInstall.value
    if (wasIdle) {
      activeInstall.value = {
        id,
        stage: 'importing',
        downloaded: 0,
        total: 0,
        speedBps: 0,
        attempt: 1,
        maxAttempts: 1,
        message: '',
      }
    }
    try {
      await ops.importTool(id, path)
      if (activeInstall.value?.id === id) {
        activeInstall.value = { ...activeInstall.value, stage: 'checking' }
      }
      await refresh()
      return true
    } catch (e) {
      installErrors.value = { ...installErrors.value, [id]: normalizeInstallError(e) }
      return false
    } finally {
      if (wasIdle && activeInstall.value?.id === id) {
        activeInstall.value = null
      }
    }
  }

  return {
    checks,
    checking,
    checked,
    error,
    awaitingCheck,
    needsRefresh,
    activeInstall,
    queue,
    installErrors,
    batchSummary,
    batchTotal,
    batchCompleted,
    installing,
    status,
    refresh,
    ensureChecked,
    markInstalled,
    markMissing,
    enqueue,
    isQueued,
    removeFromQueue,
    cancelInstall,
    importLocal,
    clearInstallError,
    clearBatchSummary,
  }
}

export function provideEnvironment(store = createEnvironmentStore()) {
  if (getCurrentInstance()) provide(ENVIRONMENT_KEY, store)
  return store
}

export function useEnvironment() {
  return inject(ENVIRONMENT_KEY, null) ?? createEnvironmentStore()
}
