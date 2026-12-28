import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createEnvironmentStore } from '../src/environment.js'

function deferred() {
  let resolve
  let reject
  const promise = new Promise((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

test('startup refresh checks once, deduplicates concurrent calls, and caches results for Environment page', async () => {
  const gate = deferred()
  let calls = 0
  const store = createEnvironmentStore(() => {
    calls++
    return gate.promise
  })

  assert.equal(store.status.value, '')
  assert.equal(store.checked.value, false)

  // Startup refresh and simultaneous page mount ensureChecked share one doctor invocation.
  const first = store.refresh()
  const second = store.ensureChecked()
  assert.equal(calls, 1)
  assert.equal(store.checking.value, true)
  assert.equal(store.status.value, 'checking')

  gate.resolve([
    { name: 'java', available: true, detail: 'ok' },
    { name: 'adb', available: true, detail: 'ok' },
  ])
  await Promise.all([first, second])

  assert.equal(store.checking.value, false)
  assert.equal(store.checked.value, true)
  assert.equal(store.status.value, 'ready')

  // Opening Environment page later reuses cached results without re-running doctor.
  await store.ensureChecked()
  assert.equal(calls, 1)
})

test('missing tools and post-install awaitingCheck set missing status until refreshed', async () => {
  let available = false
  let calls = 0
  const store = createEnvironmentStore(async () => {
    calls++
    return [
      { name: 'java', available: true, detail: 'ok' },
      { name: 'adb', available, detail: available ? 'ok' : 'missing' },
    ]
  })

  await store.refresh()
  assert.equal(store.status.value, 'missing')

  available = true
  await store.refresh()
  assert.equal(store.status.value, 'ready')

  // Installing a component marks it awaitingCheck and missing without forcing auto-refresh.
  store.markInstalled('platform-tools')
  assert.equal(store.awaitingCheck.value.has('platform-tools'), true)
  assert.equal(store.status.value, 'missing')
  await store.ensureChecked()
  assert.equal(calls, 2)

  // Manual refresh clears awaitingCheck and restores ready status.
  await store.refresh()
  assert.equal(calls, 3)
  assert.equal(store.awaitingCheck.value.size, 0)
  assert.equal(store.status.value, 'ready')
})

test('runtime environment error marks missing and triggers re-check on next Environment visit', async () => {
  let calls = 0
  const store = createEnvironmentStore(async () => {
    calls++
    return [{ name: 'aapt', available: calls === 1, detail: calls === 1 ? 'ok' : 'missing' }]
  })

  await store.refresh()
  assert.equal(store.status.value, 'ready')
  assert.equal(calls, 1)

  store.markMissing({ refreshOnVisit: true })
  assert.equal(store.status.value, 'missing')
  assert.equal(store.needsRefresh.value, true)

  await store.ensureChecked()
  assert.equal(calls, 2)
  assert.equal(store.needsRefresh.value, false)
  assert.equal(store.status.value, 'missing')
})

test('doctor errors expose message, reset checking state, and allow retry via ensureChecked', async () => {
  let calls = 0
  const store = createEnvironmentStore(async () => {
    calls++
    if (calls === 1) throw new Error('probe failed')
    return [{ name: 'java', available: true, detail: 'ok' }]
  })

  await store.refresh()
  assert.equal(store.checking.value, false)
  assert.equal(store.checked.value, false)
  assert.match(store.error.value, /probe failed/)
  assert.equal(store.status.value, '')

  await store.ensureChecked()
  assert.equal(calls, 2)
  assert.equal(store.error.value, '')
  assert.equal(store.checked.value, true)
  assert.equal(store.status.value, 'ready')
})

test('synchronous throw from doctor does not wedge inFlight and allows later refresh', async () => {
  let calls = 0
  const store = createEnvironmentStore(() => {
    calls++
    if (calls === 1) throw new TypeError('missing invoke')
    return Promise.resolve([{ name: 'java', available: true, detail: 'ok' }])
  })

  await store.refresh()
  assert.equal(store.checking.value, false)
  assert.match(store.error.value, /missing invoke/)

  await store.refresh()
  assert.equal(calls, 2)
  assert.equal(store.status.value, 'ready')
})

test('batch enqueue installs in dependency order, auto-refreshes each item, and continues past errors', async () => {
  const ready = new Set()
  let doctorCalls = 0
  const started = []
  const store = createEnvironmentStore(
    async () => {
      doctorCalls++
      return [
        { name: 'java', available: ready.has('java'), detail: '' },
        { name: 'apktool', available: ready.has('apktool'), detail: '' },
        { name: 'adb', available: ready.has('platform-tools'), detail: '' },
      ]
    },
    {
      async installTool(name, accepted, onProgress) {
        started.push({ name, accepted })
        onProgress({ name, stage: 'downloading', downloaded: 50, total: 100, speedBps: 25, attempt: 1, maxAttempts: 3 })
        if (name === 'apktool') {
          throw { kind: 'network', summary: 'GitHub timeout', detail: 'curl (exit 56)' }
        }
        ready.add(name)
      },
      async cancelInstall() {},
      async importTool() {},
    },
  )

  store.enqueue(['platform-tools', 'apktool', 'java'], { acceptedAndroidLicense: true })
  assert.equal(store.status.value, 'installing')

  while (store.installing.value) {
    await new Promise(resolve => setTimeout(resolve, 5))
  }

  assert.deepEqual(started.map(s => s.name), ['java', 'apktool', 'platform-tools'])
  assert.equal(doctorCalls, 2)
  assert.equal(store.installErrors.value.apktool?.kind, 'network')
  assert.equal(store.installErrors.value.apktool?.detail, 'curl (exit 56)')
  assert.deepEqual(store.batchSummary.value, {
    installed: ['java', 'platform-tools'],
    failed: ['apktool'],
    cancelled: 0,
  })
  assert.equal(store.status.value, 'missing')
})

test('local import verifies and automatically refreshes environment status', async () => {
  let hasApktool = false
  let imported = null
  const store = createEnvironmentStore(
    async () => [{ name: 'apktool', available: hasApktool, detail: hasApktool ? 'ok' : 'missing' }],
    {
      async installTool() {},
      async cancelInstall() {},
      async importTool(name, path) {
        imported = { name, path }
        hasApktool = true
      },
    },
  )

  await store.refresh()
  assert.equal(store.status.value, 'missing')

  const ok = await store.importLocal('apktool', '/downloads/apktool_3.0.3.jar')
  assert.equal(ok, true)
  assert.deepEqual(imported, { name: 'apktool', path: '/downloads/apktool_3.0.3.jar' })
  assert.equal(store.status.value, 'ready')
})
