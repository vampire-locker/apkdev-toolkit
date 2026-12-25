<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { THEME_OPTIONS, normalizeTheme } from './theme'
import { LOCALE_OPTIONS, normalizeLocale, useT } from './i18n'
import Icon from './Icon.vue'

const theme = defineModel('theme', { type: String, default: 'system' })
const localePref = defineModel('locale', { type: String, default: 'system' })
const props = defineProps({
  resolvedTheme: { type: String, default: 'light' },
  resolvedLocale: { type: String, default: 'zh-CN' },
})

const { t } = useT()

const currentTheme = computed(() => normalizeTheme(theme.value))
const currentLocale = computed(() => normalizeLocale(localePref.value))

const proxyMode = ref('system')
const proxyUrl = ref('')
const savedProxyUrl = ref('')
const bypassChina = ref(false)
const detectedSystemProxy = ref(null)
const proxyBusy = ref(false)
const proxyError = ref('')
const proxySaved = ref(false)
const proxyInput = ref()
let savedTimer

const isDesktop = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

const PROXY_OPTIONS = [
  { id: 'system', glyph: 'OS', labelKey: 'appearance.proxySystem' },
  { id: 'direct', glyph: '—', labelKey: 'appearance.proxyDirect' },
  { id: 'custom', glyph: 'URL', labelKey: 'appearance.proxyCustom' },
]

const proxyBadge = computed(() => {
  if (proxyMode.value === 'direct') return t('appearance.proxyBadgeDirect')
  if (proxyMode.value === 'custom') return t('appearance.proxyBadgeCustom')
  return detectedSystemProxy.value
    ? t('appearance.proxyBadgeSystemOn')
    : t('appearance.proxyBadgeSystemOff')
})

function applyProxyStatus(status) {
  proxyMode.value = status.mode || 'system'
  proxyUrl.value = status.url || ''
  savedProxyUrl.value = status.url || ''
  bypassChina.value = Boolean(status.bypassChina)
  detectedSystemProxy.value = status.detectedSystemProxy || null
}

function flashProxySaved() {
  proxySaved.value = true
  clearTimeout(savedTimer)
  savedTimer = setTimeout(() => {
    proxySaved.value = false
  }, 2600)
}

async function loadProxy() {
  if (!isDesktop()) return
  proxyBusy.value = true
  proxyError.value = ''
  try {
    applyProxyStatus(await invoke('proxy_settings'))
  } catch (e) {
    proxyError.value = String(e)
  } finally {
    proxyBusy.value = false
  }
}

async function persistProxy(nextMode, nextUrl, nextBypass) {
  proxyError.value = ''
  proxySaved.value = false
  if (!isDesktop()) {
    proxyMode.value = nextMode
    proxyUrl.value = nextUrl
    savedProxyUrl.value = nextUrl
    bypassChina.value = nextBypass
    flashProxySaved()
    return
  }
  proxyBusy.value = true
  try {
    const status = await invoke('save_proxy', {
      config: { mode: nextMode, url: nextUrl, bypassChina: nextBypass },
    })
    applyProxyStatus(status)
    flashProxySaved()
  } catch (e) {
    proxyError.value = String(e)
  } finally {
    proxyBusy.value = false
  }
}

function selectProxyMode(next) {
  if (proxyBusy.value) return
  proxyError.value = ''
  proxySaved.value = false
  if (next === 'custom') {
    proxyMode.value = 'custom'
    if (savedProxyUrl.value.trim()) {
      void persistProxy('custom', proxyUrl.value.trim() || savedProxyUrl.value, bypassChina.value)
    } else {
      nextTick(() => proxyInput.value?.focus({ preventScroll: true }))
    }
    return
  }
  void persistProxy(next, savedProxyUrl.value, bypassChina.value)
}

function saveCustomProxy() {
  if (proxyBusy.value) return
  void persistProxy('custom', proxyUrl.value.trim(), bypassChina.value)
}

function toggleBypassChina(checked) {
  if (proxyBusy.value) return
  bypassChina.value = checked
  if (proxyMode.value === 'custom' && !proxyUrl.value.trim()) return
  void persistProxy(
    proxyMode.value,
    proxyMode.value === 'custom' ? proxyUrl.value.trim() : savedProxyUrl.value,
    checked,
  )
}

onMounted(() => {
  void loadProxy()
})
onBeforeUnmount(() => clearTimeout(savedTimer))

const previewMode = computed(() =>
  currentTheme.value === 'system' ? props.resolvedTheme : currentTheme.value,
)

const stageBadge = computed(() => {
  if (currentTheme.value === 'light') return t('appearance.stageLight')
  if (currentTheme.value === 'dark') return t('appearance.stageDark')
  return props.resolvedTheme === 'dark'
    ? t('appearance.stageSystemDark')
    : t('appearance.stageSystemLight')
})

const languageBadge = computed(() => {
  if (currentLocale.value === 'zh-CN') return t('appearance.langBadgeZh')
  if (currentLocale.value === 'en') return t('appearance.langBadgeEn')
  return props.resolvedLocale === 'en'
    ? t('appearance.langBadgeSystemEn')
    : t('appearance.langBadgeSystemZh')
})

function themeLabel(id) {
  if (id === 'light') return t('appearance.light')
  if (id === 'dark') return t('appearance.dark')
  return t('appearance.followSystem')
}

function onRadioKeydown(event, index, list, apply) {
  const len = list.length
  let next = -1
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') next = (index + 1) % len
  else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') next = (index - 1 + len) % len
  if (next < 0) return
  event.preventDefault()
  apply(list[next].id)
  const buttons = event.currentTarget?.parentElement?.querySelectorAll('[role="radio"]')
  buttons?.[next]?.focus()
}
</script>

<template>
  <section class="panel appearance-card">
    <div class="stage" :class="previewMode" aria-hidden="true">
      <span class="stage-pill">{{ stageBadge }}</span>
      <div class="mock-window">
        <div class="mock-aside">
          <div class="mock-dots">
            <span class="dot red"></span>
            <span class="dot yellow"></span>
            <span class="dot green"></span>
          </div>
          <div class="mock-brand">
            <span class="mock-logo"></span>
            <span class="mock-title">APKDev</span>
          </div>
          <div class="mock-nav">
            <span class="mock-item active"></span>
            <span class="mock-item"></span>
            <span class="mock-item short"></span>
            <span class="mock-item"></span>
          </div>
          <div class="mock-foot">
            <span class="mock-item short"></span>
          </div>
        </div>
        <div class="mock-main">
          <div class="mock-head">
            <span class="mock-h1"></span>
            <span class="mock-sub"></span>
          </div>
          <div class="mock-drop">
            <span class="mock-drop-icon"></span>
            <span class="mock-drop-line"></span>
            <span class="mock-drop-btn"></span>
          </div>
          <div class="mock-console">
            <div class="mock-console-head">
              <span class="mock-console-title"></span>
              <span class="mock-console-badge"></span>
            </div>
            <div class="mock-console-lines">
              <span class="line w70"></span>
              <span class="line w52"></span>
              <span class="line w60"></span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="theme-section">
      <div class="row">
        <div>
          <h2>{{ t('appearance.themeHeading') }}</h2>
          <p>{{ t('appearance.themeDesc') }}</p>
        </div>
      </div>

      <div class="theme-grid" role="radiogroup" :aria-label="t('appearance.themeGroupLabel')">
        <button
          v-for="(item, index) in THEME_OPTIONS"
          :key="item.id"
          type="button"
          class="theme-option"
          :class="{ active: currentTheme === item.id }"
          role="radio"
          :aria-checked="currentTheme === item.id"
          :tabindex="currentTheme === item.id ? 0 : -1"
          @click="theme = item.id"
          @keydown="onRadioKeydown($event, index, THEME_OPTIONS, id => (theme = id))"
        >
          <span class="thumb" :class="item.id" aria-hidden="true">
            <span v-if="item.id === 'system'" class="split">
              <span class="half light">
                <span class="mini-win">
                  <span class="mini-side">
                    <span class="mini-pill"></span>
                    <span class="mini-line"></span>
                    <span class="mini-line short"></span>
                  </span>
                  <span class="mini-body">
                    <span class="mini-bar"></span>
                    <span class="mini-card"></span>
                    <span class="mini-card tall"></span>
                  </span>
                </span>
              </span>
              <span class="half dark">
                <span class="mini-win">
                  <span class="mini-side">
                    <span class="mini-pill"></span>
                    <span class="mini-line"></span>
                    <span class="mini-line short"></span>
                  </span>
                  <span class="mini-body">
                    <span class="mini-bar"></span>
                    <span class="mini-card"></span>
                    <span class="mini-card tall"></span>
                  </span>
                </span>
              </span>
            </span>
            <span v-else class="mini-win">
              <span class="mini-side">
                <span class="mini-pill"></span>
                <span class="mini-line"></span>
                <span class="mini-line short"></span>
              </span>
              <span class="mini-body">
                <span class="mini-bar"></span>
                <span class="mini-card"></span>
                <span class="mini-card tall"></span>
              </span>
            </span>
          </span>
          <span class="option-label">{{ themeLabel(item.id) }}</span>
        </button>
      </div>
    </div>
  </section>

  <section class="panel language-card">
    <div class="row language-head">
      <div>
        <h2><Icon name="globe" :size="16" />{{ t('appearance.languageHeading') }}</h2>
        <p>{{ t('appearance.languageDesc') }}</p>
      </div>
      <span class="lang-pill">{{ languageBadge }}</span>
    </div>

    <div class="lang-grid" role="radiogroup" :aria-label="t('appearance.languageGroupLabel')">
      <button
        v-for="(item, index) in LOCALE_OPTIONS"
        :key="item.id"
        type="button"
        class="lang-option"
        :class="{ active: currentLocale === item.id }"
        role="radio"
        :aria-checked="currentLocale === item.id"
        :tabindex="currentLocale === item.id ? 0 : -1"
        @click="localePref = item.id"
        @keydown="onRadioKeydown($event, index, LOCALE_OPTIONS, id => (localePref = id))"
      >
        <span class="lang-glyph" aria-hidden="true">{{ item.glyph }}</span>
        <span class="lang-label">{{ t(item.labelKey) }}</span>
      </button>
    </div>
  </section>

  <section class="panel proxy-card">
    <div class="row language-head">
      <div>
        <h2><Icon name="link" :size="16" />{{ t('appearance.proxyHeading') }}</h2>
        <p>{{ t('appearance.proxyDesc') }}</p>
      </div>
      <div class="proxy-head-right">
        <span
          class="lang-pill"
          :class="{ 'proxy-active-pill': proxyMode === 'custom' || (proxyMode === 'system' && !!detectedSystemProxy) }"
        >{{ proxyBadge }}</span>
        <button
          v-if="proxyMode === 'system'"
          type="button"
          class="secondary proxy-refresh"
          :disabled="proxyBusy"
          :title="t('appearance.proxyRefresh')"
          :aria-label="t('appearance.proxyRefresh')"
          @click="loadProxy"
        >
          <Icon name="refresh" :class="{ spin: proxyBusy }" :size="14" />
        </button>
      </div>
    </div>

    <div class="lang-grid" role="radiogroup" :aria-label="t('appearance.proxyGroupLabel')">
      <button
        v-for="(item, index) in PROXY_OPTIONS"
        :key="item.id"
        type="button"
        class="lang-option"
        :class="{ active: proxyMode === item.id }"
        role="radio"
        :aria-checked="proxyMode === item.id"
        :tabindex="proxyMode === item.id ? 0 : -1"
        :disabled="proxyBusy"
        @click="selectProxyMode(item.id)"
        @keydown="onRadioKeydown($event, index, PROXY_OPTIONS, selectProxyMode)"
      >
        <span class="lang-glyph" aria-hidden="true">{{ item.glyph }}</span>
        <span class="lang-label">{{ t(item.labelKey) }}</span>
      </button>
    </div>

    <div v-if="proxyMode === 'system'" class="proxy-status-bar">
      <span class="proxy-dot" :class="{ active: !!detectedSystemProxy }"></span>
      <span v-if="detectedSystemProxy">
        {{ t('appearance.proxyDetectedLabel') }}
        <code>{{ detectedSystemProxy }}</code>
      </span>
      <span v-else>{{ t('appearance.proxyNotDetected') }}</span>
    </div>

    <div v-else-if="proxyMode === 'custom'" class="proxy-custom-box">
      <div class="picker">
        <input
          ref="proxyInput"
          v-model="proxyUrl"
          :disabled="proxyBusy"
          :aria-label="t('appearance.proxyUrlLabel')"
          :placeholder="t('appearance.proxyUrlPlaceholder')"
          spellcheck="false"
          @keydown.enter.prevent="saveCustomProxy"
        />
        <button
          type="button"
          class="primary proxy-save"
          :disabled="proxyBusy || !proxyUrl.trim()"
          @click="saveCustomProxy"
        >
          {{ t('common.save') }}
        </button>
      </div>
      <p class="proxy-hint">{{ t('appearance.proxyUrlHint') }}</p>
    </div>

    <label v-if="proxyMode !== 'direct'" class="bypass-row">
      <input
        type="checkbox"
        :checked="bypassChina"
        :disabled="proxyBusy"
        @change="toggleBypassChina($event.target.checked)"
      />
      <span>
        <strong>{{ t('appearance.proxyBypassChina') }}</strong>
        <small>{{ t('appearance.proxyBypassChinaDesc') }}</small>
      </span>
    </label>

    <p v-if="proxyError" class="notice error proxy-feedback" role="alert">{{ proxyError }}</p>
    <p v-else-if="proxySaved" class="proxy-saved" role="status">
      <Icon name="check" :size="13" />{{ t('appearance.proxySaved') }}
    </p>
    <p class="proxy-footnote">{{ t('appearance.proxyLocalNote') }}</p>
  </section>
</template>

<style scoped>
.appearance-card,
.language-card,
.proxy-card {
  padding: 22px;
  display: flex;
  flex-direction: column;
  gap: 22px;
}

.language-card,
.proxy-card {
  gap: 16px;
}

.proxy-head-right {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: none;
}

.proxy-active-pill {
  background: var(--success-bg);
  color: var(--success);
}

.proxy-refresh {
  width: 28px;
  height: 28px;
  padding: 0;
  justify-content: center;
}

.proxy-status-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--surface-subtle);
  border: 1px solid var(--line);
  font-size: 12.5px;
  color: var(--ink-secondary);
  overflow-wrap: anywhere;
}

.proxy-status-bar code {
  margin-left: 4px;
  padding: 1px 6px;
  border-radius: 5px;
  background: var(--inline-code-bg);
  color: var(--inline-code-ink);
  font-size: 12px;
}

.proxy-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--muted-2);
  flex: none;
}

.proxy-dot.active {
  background: var(--success);
}

.proxy-custom-box {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.proxy-custom-box .picker {
  gap: 8px;
}

.proxy-save {
  height: 38px;
  padding: 0 16px;
  flex: none;
}

.proxy-hint {
  font-size: 12px;
  color: var(--muted);
}

.bypass-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 11px 13px;
  border-radius: 10px;
  background: var(--surface-soft);
  border: 1px solid var(--line);
  font-weight: 400;
  cursor: pointer;
}

.bypass-row input {
  margin-top: 3px;
  flex: none;
}

.bypass-row span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.bypass-row strong {
  font-size: 13px;
  font-weight: 500;
  color: var(--ink-strong);
}

.bypass-row small {
  font-size: 12px;
  color: var(--muted);
  line-height: 1.5;
}

.proxy-feedback {
  margin-top: 0;
}

.proxy-saved {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--success);
}

.proxy-footnote {
  font-size: 12px;
  color: var(--muted-2);
}

.language-head {
  align-items: flex-start;
}

.lang-pill {
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--soft);
  color: var(--ink-secondary);
  font-size: 11.5px;
  font-weight: 500;
  white-space: nowrap;
}

.lang-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}

.lang-option {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 12px;
  background: var(--surface-soft);
  border: 1.5px solid var(--line);
  text-align: left;
  transition: border-color 0.16s ease, background 0.16s ease, box-shadow 0.16s ease;
}

.lang-option:hover {
  border-color: var(--btn-hover-border);
  background: var(--surface-subtle);
}

.lang-option.active {
  background: var(--surface);
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--focus-shadow);
}

.lang-glyph {
  min-width: 36px;
  height: 30px;
  padding: 0 8px;
  border-radius: 8px;
  background: var(--surface);
  border: 1px solid var(--line);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  font-weight: 600;
  color: var(--ink-secondary);
  flex: none;
}

.lang-option.active .lang-glyph {
  background: var(--primary-bg);
  border-color: var(--primary-border);
  color: var(--primary-ink);
}

.lang-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--ink-secondary);
}

.lang-option.active .lang-label {
  color: var(--ink-strong);
  font-weight: 600;
}

.stage {
  position: relative;
  border-radius: 12px;
  padding: 28px 28px 0;
  height: 244px;
  overflow: hidden;
  display: flex;
  justify-content: center;
  align-items: flex-end;
  border: 1px solid var(--line);
  transition: background 0.2s ease, border-color 0.2s ease;
}

.stage.light {
  background: #e8e8e8;
}

.stage.dark {
  background: #202020;
}

.stage-pill {
  position: absolute;
  top: 12px;
  right: 12px;
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.02em;
}

.stage.light .stage-pill {
  background: #00000080;
  color: #ffffff;
}

.stage.dark .stage-pill {
  background: #ffffff1f;
  color: #e5e5e5;
}

.mock-window {
  width: min(560px, 100%);
  height: 206px;
  border-radius: 11px 11px 0 0;
  display: grid;
  grid-template-columns: 128px minmax(0, 1fr);
  overflow: hidden;
  border: 1px solid;
  border-bottom: 0;
  box-shadow: 0 14px 36px #00000024;
  transition: background 0.2s ease, border-color 0.2s ease;
}

.stage.light .mock-window {
  background: #ffffff;
  border-color: #dcdcdc;
}

.stage.dark .mock-window {
  background: #141414;
  border-color: #2b2b2b;
  box-shadow: 0 16px 40px #00000066;
}

.mock-aside {
  padding: 12px 10px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  border-right: 1px solid;
}

.stage.light .mock-aside {
  background: #f6f6f6;
  border-color: #ebebeb;
}

.stage.dark .mock-aside {
  background: #1b1b1b;
  border-color: #262626;
}

.mock-dots {
  display: flex;
  gap: 5px;
}

.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}

.dot.red { background: #ef6a5f; }
.dot.yellow { background: #f4be4f; }
.dot.green { background: #61c454; }

.mock-brand {
  display: flex;
  align-items: center;
  gap: 7px;
}

.mock-logo {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  background: linear-gradient(135deg, #27b89f, #087870);
}

.mock-title {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: -0.02em;
}

.stage.light .mock-title { color: #171717; }
.stage.dark .mock-title { color: #f2f2f2; }

.mock-nav,
.mock-foot {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.mock-foot {
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid;
}

.stage.light .mock-foot { border-color: #ebebeb; }
.stage.dark .mock-foot { border-color: #262626; }

.mock-item {
  height: 14px;
  border-radius: 4px;
  width: 82%;
}

.mock-item.short { width: 62%; }

.stage.light .mock-item { background: #ebebeb; }
.stage.light .mock-item.active { background: #dedede; width: 100%; }
.stage.dark .mock-item { background: #232323; }
.stage.dark .mock-item.active { background: #303030; width: 100%; }

.mock-main {
  padding: 16px 18px 0;
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.mock-head {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.mock-h1 {
  width: 96px;
  height: 11px;
  border-radius: 4px;
}

.mock-sub {
  width: 170px;
  height: 7px;
  border-radius: 3px;
}

.stage.light .mock-h1 { background: #1c1c1c; }
.stage.light .mock-sub { background: #d4d4d4; }
.stage.dark .mock-h1 { background: #e8e8e8; }
.stage.dark .mock-sub { background: #4a4a4a; }

.mock-drop {
  border-radius: 8px;
  padding: 12px;
  border: 1px dashed;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
}

.stage.light .mock-drop {
  background: #fafafa;
  border-color: #d6d6d6;
}

.stage.dark .mock-drop {
  background: #181818;
  border-color: #323232;
}

.mock-drop-icon {
  width: 28px;
  height: 20px;
  border-radius: 5px;
}

.stage.light .mock-drop-icon { background: #303030; }
.stage.dark .mock-drop-icon { background: #454545; }

.mock-drop-line {
  width: 110px;
  height: 7px;
  border-radius: 3px;
}

.stage.light .mock-drop-line { background: #d6d6d6; }
.stage.dark .mock-drop-line { background: #383838; }

.mock-drop-btn {
  width: 64px;
  height: 15px;
  border-radius: 4px;
}

.stage.light .mock-drop-btn { background: #181818; }
.stage.dark .mock-drop-btn { background: #f2f2f2; }

.mock-console {
  flex: 1;
  border-radius: 8px 8px 0 0;
  border: 1px solid;
  border-bottom: 0;
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.stage.light .mock-console {
  background: #fafafa;
  border-color: #eaeaea;
}

.stage.dark .mock-console {
  background: #1a1a1a;
  border-color: #292929;
}

.mock-console-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.mock-console-title {
  width: 56px;
  height: 7px;
  border-radius: 3px;
}

.mock-console-badge {
  width: 30px;
  height: 7px;
  border-radius: 3px;
  background: #109475;
}

.stage.dark .mock-console-badge { background: #34d399; }
.stage.light .mock-console-title { background: #8c8c8c; }
.stage.dark .mock-console-title { background: #737373; }

.mock-console-lines {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.mock-console-lines .line {
  height: 6px;
  border-radius: 3px;
}

.mock-console-lines .w70 { width: 70%; }
.mock-console-lines .w52 { width: 52%; }
.mock-console-lines .w60 { width: 60%; }

.stage.light .mock-console-lines .line { background: #e8e8e8; }
.stage.dark .mock-console-lines .line { background: #262626; }

.theme-section h2,
.language-card h2,
.proxy-card h2 {
  font-size: 15.5px;
}

.theme-grid {
  margin-top: 16px;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 18px;
}

.theme-option {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 9px;
  padding: 0;
  border-radius: 12px;
  background: transparent;
}

.theme-option:focus-visible {
  outline: none;
}

.theme-option:focus-visible .thumb {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.thumb {
  position: relative;
  width: 100%;
  aspect-ratio: 16 / 9.6;
  border-radius: 12px;
  overflow: hidden;
  border: 2px solid var(--line);
  padding: 10px 10px 0;
  display: flex;
  align-items: flex-end;
  transition: border-color 0.16s ease, transform 0.16s ease, box-shadow 0.16s ease;
}

.theme-option:hover .thumb {
  border-color: var(--btn-hover-border);
  transform: translateY(-1px);
}

.theme-option.active .thumb {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--focus-shadow);
}

.thumb.light {
  background: #ebebeb;
}

.thumb.dark {
  background: #2b2b2b;
}

.thumb.system {
  padding: 0;
}

.split {
  width: 100%;
  height: 100%;
  display: grid;
  grid-template-columns: 1fr 1fr;
}

.half {
  overflow: hidden;
  padding-top: 10px;
  display: flex;
  align-items: flex-end;
}

.half.light {
  background: #ebebeb;
  padding-left: 10px;
}

.half.dark {
  background: #2b2b2b;
  padding-right: 10px;
}

.half.light .mini-win {
  width: 200%;
  flex: none;
  border-radius: 8px 0 0 0;
}

.half.dark .mini-win {
  width: 200%;
  margin-left: -100%;
  flex: none;
  border-radius: 0 8px 0 0;
}

.mini-win {
  width: 100%;
  height: 100%;
  border-radius: 8px 8px 0 0;
  display: grid;
  grid-template-columns: 30% 70%;
  overflow: hidden;
  border: 1px solid;
  border-bottom: 0;
}

.thumb.light .mini-win,
.half.light .mini-win {
  background: #ffffff;
  border-color: #dcdcdc;
}

.thumb.dark .mini-win,
.half.dark .mini-win {
  background: #171717;
  border-color: #363636;
}

.mini-side {
  padding: 8px 6px;
  display: flex;
  flex-direction: column;
  gap: 5px;
  border-right: 1px solid;
}

.thumb.light .mini-side,
.half.light .mini-side {
  background: #f5f5f5;
  border-color: #eaeaea;
}

.thumb.dark .mini-side,
.half.dark .mini-side {
  background: #202020;
  border-color: #2e2e2e;
}

.mini-pill {
  height: 8px;
  border-radius: 3px;
}

.thumb.light .mini-pill,
.half.light .mini-pill { background: #e0e0e0; }
.thumb.dark .mini-pill,
.half.dark .mini-pill { background: #3a3a3a; }

.mini-line {
  height: 5px;
  border-radius: 2px;
  width: 85%;
}

.mini-line.short { width: 58%; }

.thumb.light .mini-line,
.half.light .mini-line { background: #e8e8e8; }
.thumb.dark .mini-line,
.half.dark .mini-line { background: #2c2c2c; }

.mini-body {
  padding: 9px 8px 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.mini-bar {
  height: 6px;
  width: 46%;
  border-radius: 3px;
}

.thumb.light .mini-bar,
.half.light .mini-bar { background: #d4d4d4; }
.thumb.dark .mini-bar,
.half.dark .mini-bar { background: #4c4c4c; }

.mini-card {
  height: 16px;
  border-radius: 4px;
}

.mini-card.tall {
  flex: 1;
  border-radius: 4px 4px 0 0;
}

.thumb.light .mini-card,
.half.light .mini-card { background: #f3f3f3; }
.thumb.dark .mini-card,
.half.dark .mini-card { background: #262626; }

.option-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--ink-secondary);
}

.theme-option.active .option-label {
  color: var(--ink-strong);
  font-weight: 600;
}
</style>
