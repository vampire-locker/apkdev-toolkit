import assert from 'node:assert/strict'
import { test } from 'node:test'
import { ref } from 'vue'
import { applyDocumentTheme, normalizeTheme, resolveTheme, useTheme } from '../src/theme.js'

test('normalizeTheme falls back to system for invalid inputs', () => {
  assert.equal(normalizeTheme('light'), 'light')
  assert.equal(normalizeTheme('dark'), 'dark')
  assert.equal(normalizeTheme('system'), 'system')
  for (const bad of [undefined, null, '', 'auto', 'neon', 123, {}]) {
    assert.equal(normalizeTheme(bad), 'system')
  }
})

test('resolveTheme maps light, dark and system modes', () => {
  assert.equal(resolveTheme('light', true), 'light')
  assert.equal(resolveTheme('dark', false), 'dark')
  assert.equal(resolveTheme('system', false), 'light')
  assert.equal(resolveTheme('system', true), 'dark')
})

test('useTheme applies document theme, follows system updates, and syncs native theme', () => {
  let listener = null
  const media = {
    matches: false,
    addEventListener(type, fn) {
      if (type === 'change') listener = fn
    },
    removeEventListener(type, fn) {
      if (type === 'change' && listener === fn) listener = null
    },
  }
  const doc = { documentElement: { dataset: {}, style: {} } }
  const nativeCalls = []
  const preference = ref('system')

  const { resolved, dispose } = useTheme(preference, {
    matchMedia: () => media,
    doc,
    syncNative: value => nativeCalls.push(value),
  })

  assert.equal(resolved.value, 'light')
  assert.equal(doc.documentElement.dataset.theme, 'light')
  assert.equal(doc.documentElement.style.colorScheme, 'light')
  assert.deepEqual(nativeCalls, ['system'])

  // OS switches to dark while following system
  listener({ matches: true })
  assert.equal(resolved.value, 'dark')
  assert.equal(doc.documentElement.dataset.theme, 'dark')
  assert.equal(doc.documentElement.style.colorScheme, 'dark')

  // User explicitly chooses light; OS dark should no longer override it
  preference.value = 'light'
  assert.equal(resolved.value, 'light')
  assert.equal(doc.documentElement.dataset.theme, 'light')
  assert.equal(nativeCalls.at(-1), 'light')

  // User explicitly chooses dark
  preference.value = 'dark'
  assert.equal(resolved.value, 'dark')
  assert.equal(doc.documentElement.dataset.theme, 'dark')
  assert.equal(nativeCalls.at(-1), 'dark')

  dispose()
  assert.equal(listener, null)
})

test('applyDocumentTheme updates dataset and colorScheme directly', () => {
  const doc = { documentElement: { dataset: {}, style: {} } }
  assert.equal(applyDocumentTheme('dark', false, doc), 'dark')
  assert.equal(doc.documentElement.dataset.theme, 'dark')
  assert.equal(doc.documentElement.style.colorScheme, 'dark')
})
