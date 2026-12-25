import assert from 'node:assert/strict'
import { test } from 'node:test'
import { actions } from '../src/actions.js'
import { usePreferences } from '../src/preferences.js'

function fixture(initial = null) {
  const writes = []
  const storage = {
    getItem: () => writes.at(-1) ?? initial,
    setItem: (_, raw) => writes.push(raw),
  }
  return { open: () => usePreferences(() => storage), writes }
}

function fillPasswords({ signing }) {
  signing.storePassword = 'test-store-password'
  signing.keyPassword = 'test-key-password'
}

function assertEmpty({ signing }) {
  assert.equal(signing.storePassword, '')
  assert.equal(signing.keyPassword, '')
}

test('first launch and invalid settings open the first tool', () => {
  for (const data of [null, '{', 'null', '{"active":"removed"}', '{"active":1}']) {
    assert.equal(fixture(data).open().active.value, actions[0].id)
  }
  const state = usePreferences(() => { throw Error('storage disabled') })
  state.active.value = 'verify'
  assert.equal(state.active.value, 'verify')
})

test('navigation is remembered without storing either password', () => {
  const { open, writes } = fixture()
  const state = open()
  state.signing.keystore = 'C:/游戏 keys/game.jks'
  state.signing.alias = 'game'
  const count = writes.length
  fillPasswords(state)
  assert.equal(writes.length, count)
  for (const page of [...actions.map(a => a.id), 'environment', 'sign']) {
    state.active.value = page
    assert.equal(open().active.value, page)
  }
  assert.equal(state.signing.storePassword, 'test-store-password')
  assert.equal(state.signing.keyPassword, 'test-key-password')
  const restored = open()
  assert.equal(restored.signing.keystore, state.signing.keystore)
  assert.equal(restored.signing.alias, 'game')
  assertEmpty(restored)
  assert.doesNotMatch(writes.join(''), /password/i)
})

test('changing the key, mode, configuration or profile clears both fields', () => {
  const { open } = fixture()
  const state = open()
  state.signing.keystore = 'old.jks'
  fillPasswords(state)
  state.signing.keystore = 'old.jks'
  assert.equal(state.signing.storePassword, 'test-store-password')
  state.signing.keystore = 'new.jks'
  assertEmpty(state)
  fillPasswords(state)
  state.direct.value = false
  assertEmpty(state)
  fillPasswords(state)
  state.signing.config = '/my profiles.json'
  assertEmpty(state)
  fillPasswords(state)
  state.signing.profile = 'channel'
  assertEmpty(state)
  const restored = open()
  assert.equal(restored.direct.value, false)
  assert.equal(restored.signing.config, '/my profiles.json')
  assert.equal(restored.signing.profile, 'channel')
})

test('returning to the same profile retains passwords unless the resolved key changed', () => {
  const state = fixture().open()
  state.direct.value = false
  const key = { keystore: 'release.jks', alias: 'release' }
  state.setPreview(key)
  fillPasswords(state)
  state.setPreview(null)
  state.setPreview({ ...key })
  assert.equal(state.signing.keyPassword, 'test-key-password')
  state.setPreview({ ...key, alias: 'another' })
  assertEmpty(state)
  fillPasswords(state)
  state.setPreview({ ...key, alias: 'another', keystore: 'different.jks' })
  assertEmpty(state)
})

test('stored passwords and unrecognized fields cannot be restored', () => {
  const state = fixture('{"active":"sign","theme":"neon","locale":"fr","storePassword":"no","keyPassword":"no","alias":123,"config":{},"keystore":42,"direct":"false"}').open()
  assertEmpty(state)
  assert.equal(state.theme.value, 'system')
  assert.equal(state.locale.value, 'system')
  assert.equal(state.direct.value, true)
  assert.equal(state.signing.keystore, '')
  assert.equal(state.signing.config, '')
  assert.equal(state.signing.alias, '')
})

test('theme defaults to system and persists valid choices', () => {
  const { open } = fixture()
  const state = open()
  assert.equal(state.theme.value, 'system')
  for (const mode of ['light', 'dark', 'system']) {
    state.theme.value = mode
    assert.equal(open().theme.value, mode)
  }
  state.theme.value = 'invalid'
  assert.equal(open().theme.value, 'system')
})

test('locale defaults to system and persists valid choices', () => {
  const { open } = fixture()
  const state = open()
  assert.equal(state.locale.value, 'system')
  for (const mode of ['zh-CN', 'en', 'system']) {
    state.locale.value = mode
    assert.equal(open().locale.value, mode)
  }
  state.locale.value = 'ja-JP'
  assert.equal(open().locale.value, 'system')
})

test('sidebarCollapsed defaults to false and persists boolean values', () => {
  const { open } = fixture()
  const state = open()
  assert.equal(state.sidebarCollapsed.value, false)
  state.sidebarCollapsed.value = true
  assert.equal(open().sidebarCollapsed.value, true)
  state.sidebarCollapsed.value = false
  assert.equal(open().sidebarCollapsed.value, false)
  assert.equal(fixture('{"sidebarCollapsed":"yes"}').open().sidebarCollapsed.value, false)
})

test('logMultiProcess defaults to false and persists boolean values', () => {
  const { open } = fixture()
  const state = open()
  assert.equal(state.logMultiProcess.value, false)
  state.logMultiProcess.value = true
  assert.equal(open().logMultiProcess.value, true)
  state.logMultiProcess.value = false
  assert.equal(open().logMultiProcess.value, false)
  assert.equal(fixture('{"logMultiProcess":"yes"}').open().logMultiProcess.value, false)
})
