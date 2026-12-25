<script setup>
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { open, save } from '@tauri-apps/plugin-dialog'
import example from '../profiles.example.json?raw'
import { useT } from './i18n'
import Icon from './Icon.vue'

const config = defineModel('config', { required: true })
const name = defineModel('name', { required: true })
const emit = defineEmits(['selection', 'refresh'])
const { t } = useT()
const filters = [{ name: 'JSON', extensions: ['json'] }]
const entries = ref([])
const resolvedPath = ref('')
const selected = computed(() => entries.value.find(item => item.name === name.value))
const loading = ref(false)
const error = ref('')
const help = ref()
const copied = ref(false)
const savedPath = ref('')
const saveError = ref('')
let revision = 0
let timer
let lastFile

// Immediately invalidate the old preview. Edits and slow reads can overlap.
function reload(delay = 0) {
  clearTimeout(timer)
  const id = ++revision
  const path = config.value.trim()
  entries.value = []
  error.value = ''
  loading.value = true
  emit('selection', null)
  timer = setTimeout(async () => {
    try {
      const data = await invoke('preview_profiles', { config: path })
      if (id !== revision) return
      resolvedPath.value = data.path
      const prefer = lastFile === undefined || lastFile === data.path ? name.value : 'release'
      lastFile = data.path
      const profiles = data.profiles
      name.value = (profiles.find(p => p.name === prefer) ??
        profiles.find(p => p.name === 'release') ?? profiles[0])?.name ?? ''
      entries.value = profiles
    } catch (e) {
      if (id === revision) error.value = String(e)
    } finally {
      if (id === revision) loading.value = false
    }
  }, delay)
}
watch(config, (_, old) => reload(old === undefined ? 0 : 300), { immediate: true, flush: 'sync' })
watch(selected, value => emit('selection', value ?? null))
onBeforeUnmount(() => { ++revision; clearTimeout(timer) })

function refresh() {
  emit('refresh')
  reload()
}

async function choose() {
  try {
    const path = await open({ title: t('jsonProfiles.chooseDialogTitle'), filters })
    if (!path) return
    if (path === config.value) refresh()
    else config.value = path
  } catch (e) { error.value = String(e) }
}

async function copyExample() {
  saveError.value = ''
  try {
    await navigator.clipboard.writeText(example)
    copied.value = true
    setTimeout(() => { copied.value = false }, 1800)
  } catch {
    saveError.value = t('jsonProfiles.copyFailed')
  }
}

async function saveTemplate() {
  saveError.value = ''
  try {
    const path = await save({ title: t('jsonProfiles.saveTemplateTitle'), defaultPath: 'profiles.json', filters })
    if (!path) return
    savedPath.value = await invoke('save_profile_template', { path })
  } catch (e) { saveError.value = String(e) }
}
async function revealTemplate() {
  try { await invoke('show_location', { path: savedPath.value }) }
  catch (e) { saveError.value = String(e) }
}
</script>

<template>
  <div class="config-head row">
    <p>{{ t('jsonProfiles.intro') }}</p>
    <button type="button" class="link" @click="help.showModal()">
      <Icon name="help" :size="15"/>{{ t('jsonProfiles.helpButton') }}
    </button>
  </div>
  <div class="config-fields">
    <div>
      <label for="profile-file">{{ t('jsonProfiles.configFile') }}</label>
      <div class="picker">
        <input id="profile-file" v-model="config" :title="config || resolvedPath" :placeholder="config ? '' : resolvedPath || '~/.apkdev/profiles.json'" spellcheck="false" />
        <button type="button" class="secondary" @click="choose">{{ t('common.choose') }}</button>
        <button type="button" class="secondary reload" :aria-label="t('jsonProfiles.reloadTitle')" :title="t('jsonProfiles.reloadTitle')" @click="refresh()">
          <Icon name="refresh" :class="{ spin: loading }" :size="16"/>
        </button>
      </div>
    </div>
    <label>{{ t('jsonProfiles.profileName') }}
      <select v-model="name" :disabled="!entries.length">
        <option v-if="!entries.length" :value="name">{{ loading ? t('jsonProfiles.loading') : t('jsonProfiles.chooseConfigPlaceholder') }}</option>
        <option v-for="item in entries" :key="item.name" :value="item.name">{{ item.name }}{{ item.error ? t('jsonProfiles.needsCheck') : '' }}</option>
      </select>
    </label>
  </div>
  <div aria-live="polite" class="preview-area">
    <p v-if="error" class="notice error">{{ error }}</p>
    <p v-else-if="!loading && !entries.length">{{ t('jsonProfiles.notFound') }}</p>
    <template v-else-if="selected">
      <div v-if="selected.keystore" class="key-preview">
        <span>{{ t('jsonProfiles.keystore') }}</span><b>{{ selected.keystore }}</b>
        <span>{{ t('jsonProfiles.alias') }}</span><b>{{ selected.alias || t('jsonProfiles.notFilled') }}</b>
      </div>
      <p v-if="selected.error" class="notice error">{{ selected.error }}{{ t('jsonProfiles.reloadAfterEdit') }}</p>
    </template>
  </div>

  <dialog ref="help" aria-labelledby="config-guide">
    <div class="row">
      <h2 id="config-guide">{{ t('jsonProfiles.guideTitle') }}</h2>
      <button type="button" class="close" :aria-label="t('jsonProfiles.closeGuideAria')" @click="help.close()"><Icon name="close"/></button>
    </div>
    <p>{{ t('jsonProfiles.guideP1Before') }}<code>keystore</code>{{ t('jsonProfiles.guideP1Mid') }}<code>alias</code>{{ t('jsonProfiles.guideP1After') }}</p>
    <div class="code-box">
      <div class="row">
        <strong>profiles.json</strong>
        <button class="link" type="button" @click="copyExample">
          <Icon :name="copied ? 'check' : 'copy'" :size="15"/>{{ copied ? t('common.copied') : t('jsonProfiles.copyExample') }}
        </button>
      </div>
      <pre>{{ example.trim() }}</pre>
    </div>
    <p><code>release</code>{{ t('jsonProfiles.guideP2Before') }}<code>channel</code>{{ t('jsonProfiles.guideP2Mid') }}<code>D:/keys/game.jks</code>.</p>
    <p>{{ t('jsonProfiles.guideP3Before') }}<code>store_pass_env</code>{{ t('jsonProfiles.guideP3Mid') }}<code>key_pass_env</code>{{ t('jsonProfiles.guideP3After') }}</p>
    <p v-if="savedPath" class="notice" role="status">{{ t('jsonProfiles.templateSaved', { path: savedPath }) }} <button class="link" type="button" @click="revealTemplate">{{ t('jsonProfiles.openContainingDir') }}</button></p>
    <p v-if="saveError" class="notice error" role="alert">{{ saveError }}</p>
    <div class="buttons">
      <button type="button" class="secondary" @click="help.close()">{{ t('common.close') }}</button>
      <button type="button" class="primary" @click="saveTemplate"><Icon name="down" :size="16"/>{{ t('jsonProfiles.saveTemplate') }}</button>
    </div>
  </dialog>
</template>

<style scoped>
.config-head { margin: 3px 0 10px; }
.config-fields { display: grid; grid-template-columns: minmax(0, 1.8fr) minmax(0, 1fr); gap: 12px; }
.picker { gap: 6px; }
.reload { width: 38px; padding: 0; }
select { margin-top: 8px; display: block; }
.preview-area { margin: 9px 0 12px; }
.key-preview { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 6px 12px; padding: 11px 13px; background: var(--soft); border-radius: 8px; color: var(--muted); font-size: 12px; line-height: 1.6; }
.key-preview b { font-weight: 500; color: var(--ink-strong); overflow-wrap: anywhere; user-select: text; }
.key-preview + p { margin-top: 7px; }
.preview-area .notice { padding: 8px 12px; }
dialog { width: min(510px, 88vw); max-height: 91vh; overflow-y: auto; }
.close { color: var(--muted); padding: 6px; }
.close:hover { background: var(--soft); }
.code-box { margin-top: 14px; padding: 10px 16px 13px; background: var(--surface-subtle); border: 1px solid var(--line); border-radius: 10px; font-size: 13px; }
.code-box .row { border-bottom: 1px solid var(--line); padding-bottom: 6px; }
dialog .link { margin: 0; }
.code-box pre { position: static; padding: 8px 0 0; line-height: 1.45; user-select: text; }
code { color: var(--inline-code-ink); overflow-wrap: anywhere; }
</style>
