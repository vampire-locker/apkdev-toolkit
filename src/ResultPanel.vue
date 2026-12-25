<script setup>
import { onBeforeUnmount, ref } from 'vue'
import Icon from './Icon.vue'
import { copyText } from './clipboard'
import { useT } from './i18n'

defineProps({ info: { type: Object, required: true } })
const { t } = useT()
const copied = ref('')
const error = ref('')
let timer

async function copy(id, value) {
  clearTimeout(timer)
  copied.value = ''
  error.value = ''
  try {
    await copyText(value)
    copied.value = id
    timer = setTimeout(() => { copied.value = '' }, 1500)
  } catch {
    error.value = t('resultPanel.copyFailed')
  }
}
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <section class="panel result-panel" :aria-label="info.title">
    <div class="row info-head">
      <h2>{{ info.title }}
        <span v-if="info.passed" class="ready"><Icon name="check" :size="14"/>{{ t('resultPanel.verified') }}</span>
      </h2>
      <div class="row"><span class="hint" role="status">{{ copied ? t('resultPanel.copiedHint') : t('resultPanel.clickToCopy') }}</span><slot/></div>
    </div>
    <p v-if="info.warning" class="notice error">{{ info.warning }}</p>
    <p v-if="error" class="notice error" role="alert">{{ error }}</p>
    <button v-for="([label, value], i) in info.rows" :key="i" class="info-row"
      type="button" :title="t('resultPanel.copyItemTitle', { label })" @click="copy(label, value)">
      <span class="label">{{ label }}</span>
      <span class="value">{{ value }}</span>
      <Icon :name="copied === label ? 'check' : 'copy'" :size="15"/>
    </button>
    <details v-if="info.permissions?.length">
      <summary>{{ t('resultPanel.permissions', { count: info.permissions.length }) }}</summary>
      <button v-for="permission in info.permissions" :key="permission" type="button"
        class="info-row permission" :title="t('resultPanel.copyPermissionTitle')" @click="copy(permission, permission)">
        <span class="value">{{ permission }}</span>
        <Icon :name="copied === permission ? 'check' : 'copy'" :size="15"/>
      </button>
    </details>
  </section>
</template>

<style scoped>
.result-panel { overflow: hidden; }
.info-head { padding: 0 20px; min-height: 48px; }
.info-head .ready {
  gap: 4px;
  padding: 2px 9px;
  border-radius: 999px;
  background: var(--success-bg);
  font-size: 11.5px;
}
.info-row, summary { padding: 11px 20px; border-top: 1px solid var(--line-soft); font-size: 13px; }
.info-row { display: grid; grid-template-columns: 122px minmax(0,1fr) 16px; gap: 12px; width: 100%; border-radius: 0; text-align: left; white-space: normal; line-height: 1.55; }
.info-row:hover, summary:hover { background: var(--surface-soft); }
.info-row:focus-visible { outline-offset: -3px; }
.label { color: var(--muted); }
.value { font-family: var(--font-mono); font-size: 12.5px; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; user-select: text; color: var(--ink); }
.info-row svg { color: var(--muted-2); opacity: .55; transition: opacity .14s ease, color .14s ease; }
.info-row:hover svg, .info-row:focus-visible svg { color: var(--ink-strong); opacity: 1; }
summary { display: flex; width: 100%; color: var(--link-ink); cursor: pointer; font-weight: 500; }
summary:hover { color: var(--ink-strong); }
.permission { grid-template-columns: minmax(0,1fr) 16px; padding-left: 36px; }
details[open] { max-height: 260px; overflow: auto; }
</style>
