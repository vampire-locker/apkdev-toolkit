import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { ref } from 'vue'
import zhCN from '../src/locales/zh-CN.js'
import en from '../src/locales/en.js'
import { detectSystemLocale, normalizeLocale, resolveLocale, translate, useI18n } from '../src/i18n.js'
import { formatTools } from '../src/actions.js'
import { capabilityLabel, signingDescription, verificationAdvice } from '../src/alignment.js'
import { apkInfo, signingInfo } from '../src/resultFields.js'

function flattenKeys(obj, prefix = '') {
  const keys = []
  for (const [k, v] of Object.entries(obj)) {
    const path = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      keys.push(...flattenKeys(v, path))
    } else {
      keys.push(path)
    }
  }
  return keys.sort()
}

test('zh-CN and en locale dictionaries contain the exact same keys', () => {
  assert.deepEqual(flattenKeys(zhCN), flattenKeys(en))
})

test('all static t(...) keys referenced in src/ exist in both locale dictionaries', () => {
  const valid = new Set(flattenKeys(zhCN))
  const srcDir = fileURLToPath(new URL('../src', import.meta.url))
  const missing = []
  for (const name of readdirSync(srcDir)) {
    if (!name.endsWith('.vue') && !name.endsWith('.js')) continue
    const text = readFileSync(join(srcDir, name), 'utf8')
    for (const match of text.matchAll(/(?<![A-Za-z0-9_])t\(\s*['"]([a-zA-Z0-9_.-]+)['"]/g)) {
      const key = match[1]
      if (key.endsWith('.')) continue
      if (!valid.has(key)) missing.push(`${name}: ${key}`)
    }
  }
  assert.deepEqual(missing, [])
})

test('normalizeLocale falls back to system for invalid inputs', () => {
  assert.equal(normalizeLocale('zh-CN'), 'zh-CN')
  assert.equal(normalizeLocale('en'), 'en')
  assert.equal(normalizeLocale('system'), 'system')
  for (const bad of [undefined, null, '', 'zh', 'fr', 42, {}]) {
    assert.equal(normalizeLocale(bad), 'system')
  }
})

test('detectSystemLocale maps Chinese tags to zh-CN and others to en', () => {
  assert.equal(detectSystemLocale({ language: 'zh-CN' }), 'zh-CN')
  assert.equal(detectSystemLocale({ languages: ['zh-Hans-CN', 'en-US'] }), 'zh-CN')
  assert.equal(detectSystemLocale({ language: 'zh_TW' }), 'zh-CN')
  assert.equal(detectSystemLocale({ language: 'en-US' }), 'en')
  assert.equal(detectSystemLocale({ languages: ['en-GB', 'zh-CN'] }), 'en')
  assert.equal(detectSystemLocale({ language: 'ja-JP' }), 'en')
  assert.equal(detectSystemLocale({}), 'zh-CN')
})

test('resolveLocale resolves system and explicit locales', () => {
  assert.equal(resolveLocale('zh-CN', 'en'), 'zh-CN')
  assert.equal(resolveLocale('en', 'zh-CN'), 'en')
  assert.equal(resolveLocale('system', 'zh-CN'), 'zh-CN')
  assert.equal(resolveLocale('system', 'en'), 'en')
})

test('translate resolves keys and interpolates parameters in both languages', () => {
  assert.equal(translate('zh-CN', 'settings.title'), '设置')
  assert.equal(translate('en', 'settings.title'), 'Settings')
  assert.equal(translate('zh-CN', 'workspace.needsTools', { tools: 'aapt' }), '需要 aapt')
  assert.equal(translate('en', 'workspace.needsTools', { tools: 'aapt' }), 'Requires aapt')
})

test('useI18n tracks languagechange, updates document lang, and cleans up on dispose', () => {
  let listener = null
  const nav = { language: 'zh-CN' }
  const win = {
    navigator: nav,
    addEventListener(type, fn) {
      if (type === 'languagechange') listener = fn
    },
    removeEventListener(type, fn) {
      if (type === 'languagechange' && listener === fn) listener = null
    },
  }
  const doc = { documentElement: { lang: '' } }
  const synced = []
  const pref = ref('system')
  const { locale, t, dispose } = useI18n(pref, {
    win,
    doc,
    nav,
    syncNative: (val) => synced.push(val),
  })

  assert.equal(locale.value, 'zh-CN')
  assert.equal(doc.documentElement.lang, 'zh-CN')
  assert.equal(t('nav.settings'), '设置')

  nav.language = 'en-US'
  listener()
  assert.equal(locale.value, 'en')
  assert.equal(doc.documentElement.lang, 'en')
  assert.equal(t('nav.settings'), 'Settings')

  pref.value = 'zh-CN'
  assert.equal(locale.value, 'zh-CN')
  assert.equal(doc.documentElement.lang, 'zh-CN')

  pref.value = 'en'
  assert.equal(locale.value, 'en')
  assert.equal(doc.documentElement.lang, 'en')

  assert.deepEqual(synced, ['zh-CN', 'en', 'zh-CN', 'en'])

  dispose()
  assert.equal(listener, null)
})

test('alignment and resultFields support English locale without affecting Chinese defaults', () => {
  const adviceEn = verificationAdvice(
    { alignment: { status: 'passed' }, signature: { status: 'unsigned' }, canAutoAlign: true },
    'en',
  )
  assert.equal(adviceEn.label, 'Go to Sign')
  assert.equal(capabilityLabel(true, 'en'), 'Supported')
  assert.match(signingDescription(null, 'en'), /Environment/)

  const infoEn = apkInfo({ bytes: 512, badging: ["package: name='com.demo.app' versionCode='7' versionName='2.1'"] }, '/demo.apk', 'en')
  assert.equal(infoEn.title, 'APK Info')
  assert.equal(Object.fromEntries(infoEn.rows).Package, 'com.demo.app')

  const signEn = signingInfo({ output: '/out.apk', alias: 'release', signature: { status: 'passed', details: ['Verified using v2 scheme: true'] } }, 'en')
  assert.equal(signEn.title, 'Signing Result')
  assert.equal(Object.fromEntries(signEn.rows).Schemes, 'v2')

  assert.equal(formatTools('Java、Apktool、zipalign、apksigner', 'en'), 'Java, Apktool, zipalign, apksigner')
  assert.equal(formatTools('Java、Apktool', 'zh-CN'), 'Java、Apktool')
  assert.equal(formatTools('', 'en'), '')
})
