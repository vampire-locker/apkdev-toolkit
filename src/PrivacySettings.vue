<script setup>
import { computed, onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { useT } from './i18n'
import HistoryDialog from './HistoryDialog.vue'
import Icon from './Icon.vue'

const { t } = useT()
const groupKeys = ['credentials', 'account', 'device', 'contact', 'identity', 'bank']
const groups = computed(() =>
  groupKeys.map(key => [key, ...t('privacy.groups.' + key)]),
)
function defaults() {
  return { enabled: true, categories: groupKeys.slice(), custom: '', history: true }
}
const options = ref(defaults())
const sample = ref('uid=Alice login failed, uid=Alice retry, uid=Bob login succeeded\nCookie: sid=sample; theme=dark\norderNo=ORD-20261223')
const preview = ref('')
const busy = ref(false)
const error = ref('')
const status = ref('')
const dialog = ref()
const summary = ref('')
function reset() {
  preview.value = status.value = error.value = ''
}
async function run(action) {
  busy.value = true
  reset()
  try {
    if (action === 'load') options.value = await invoke('privacy_settings')
    if (action === 'save') {
      await invoke('save_privacy', { policy: options.value })
      status.value = t('privacy.savedNotice')
    }
    if (action === 'test') preview.value = await invoke('test_redaction', { policy: options.value, text: sample.value })
  } catch (e) { error.value = String(e) }
  finally { busy.value = false }
}
onMounted(() => run('load'))
</script>

<template>
  <form class="panel task privacy-settings" @submit.prevent="run('save')">
    <div class="row">
      <h2><Icon name="verify"/>{{ t('privacy.heading') }}</h2>
      <button type="button" class="link" :disabled="busy" @click="options = defaults(); reset()">{{ t('privacy.restoreDefaults') }}</button>
    </div>
    <fieldset :disabled="busy" @input="reset">
      <label class="toggle"><input v-model="options.enabled" type="checkbox"/>{{ t('privacy.enableRedaction') }}</label>
      <p>{{ t('privacy.enableRedactionDesc') }}</p>
      <template v-if="options.enabled">
        <div class="groups">
          <label v-for="[key, title, desc] in groups" :key="key">
            <input v-model="options.categories" type="checkbox" :value="key"/>
            <span>{{ title }}<small>{{ desc }}</small></span>
          </label>
        </div>
        <label for="custom-rules">{{ t('privacy.customRegexLabel') }}</label>
        <textarea id="custom-rules" rows="3" v-model="options.custom" spellcheck="false" :placeholder="t('privacy.customRegexPlaceholder')" />
        <p>{{ t('privacy.customRegexHintBefore') }}<code>orderNo=(?P&lt;value&gt;ORD-\d+)</code>{{ t('privacy.customRegexHintAfter') }}</p>
      </template>
      <p v-else class="notice error">{{ t('privacy.disabledWarning') }}</p>
      <details>
        <summary>{{ t('privacy.testSummary') }}</summary>
        <textarea :aria-label="t('privacy.testInputLabel')" rows="4" v-model="sample" maxlength="10000" spellcheck="false"/>
        <button type="button" class="secondary" :disabled="!sample" @click="run('test')">{{ t('privacy.testButton') }}</button>
        <p>{{ t('privacy.testOfflineNote') }}</p>
        <textarea v-if="preview" :aria-label="t('privacy.testOutputLabel')" readonly rows="4" :value="preview"/>
      </details>
      <div class="row history">
        <label><input v-model="options.history" type="checkbox"/>{{ t('privacy.saveHistory') }}</label>
        <button class="link" type="button" @click="dialog.open()">{{ t('privacy.manageHistory') }}</button>
      </div>
      <p>{{ t('privacy.historyDesc') }}</p>
      <p v-if="summary">{{ summary }}</p>
      <div class="row submit"><p>{{ t('privacy.saveNote') }}</p><button class="primary">{{ t('privacy.saveButton') }}</button></div>
    </fieldset>
    <p v-if="error" class="notice error" role="alert">{{ error }}</p>
    <p v-if="status" role="status" class="notice">{{ status }}</p>
  </form>
  <HistoryDialog ref="dialog" manage-only @summary="summary = $event"/>
</template>

<style scoped>
label { display:flex; align-items:flex-start; gap:8px; line-height:1.55; }
input { margin:4px 0 0; }
.toggle { margin-top:20px; }
p { margin-top:7px; }
.groups { display:grid; grid-template-columns:repeat(auto-fit,minmax(210px,1fr)); gap:14px; background:var(--surface-soft); padding:16px; border-radius:10px; margin:14px 0 18px; }
small { display:block; font-size:12px; color:var(--muted); font-weight:400; }
textarea { display:block; width:100%; padding:10px; border-radius:8px; border:1px solid var(--input-border); background:var(--input-bg); color:inherit; margin:8px 0; font-family:var(--font-mono); font-size:12.5px; line-height:1.65; resize:vertical; }
details { margin-top:12px; }
summary { cursor:pointer; color:var(--link-ink); font-size:13px; font-weight:500; }
summary:hover { color:var(--ink-strong); }
.history { margin-top:20px; padding-top:14px; border-top:1px solid var(--line); }
</style>
