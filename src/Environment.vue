<script setup>
import { computed, onActivated, onMounted, ref } from 'vue'
import { Channel, invoke } from '@tauri-apps/api/core'
import Icon from './Icon.vue'
import { capabilityLabel } from './alignment'
import { useEnvironment } from './environment'
import { useT } from './i18n'

const emit = defineEmits(['busy'])
const { t, locale } = useT()
const env = useEnvironment()
const packageList = [
  { id: 'java', tools: ['java'], label: 'Java', version: 'Temurin JRE 21.0.13.1+2', source: 'Eclipse Adoptium · 42–50 MB', path: 'runtime/java' },
  { id: 'apktool', tools: ['apktool'], label: 'Apktool', version: 'Apktool 3.0.3', source: 'iBotPeaches / Apktool · 16 MB', path: 'tools/apktool/apktool.jar' },
  { id: 'platform-tools', tools: ['adb'], label: 'Android Platform-Tools', version: 'Android SDK Platform-Tools 37.0.3', source: 'Google · 9–17 MB', path: 'tools/platform-tools' },
  { id: 'build-tools', tools: ['aapt', 'zipalign', 'apksigner'], label: 'Android Build-Tools', version: 'Android SDK Build-Tools 36.0.0', source: 'Google · 59–80 MB', path: 'tools/build-tools/36.0.0' },
]
const installing = ref(false)
const installError = ref('')
const message = ref('')
const dialog = ref()
const pending = ref(null)
const accepted = ref(false)
const busy = computed(() => env.checking.value || installing.value)
const error = computed(() => installError.value || env.error.value)
const groups = computed(() => packageList.map(p => {
  const use = t('environment.packages.' + p.id)
  if (env.awaitingCheck.value.has(p.id)) return { ...p, use, items: [], awaitingCheck: true }
  const items = env.checks.value.filter(c => p.tools.includes(c.name))
  return { ...p, use, items, installed: items.length > 0 && items.every(c => c.available) }
}))
async function refresh() {
  if (busy.value) return
  message.value = ''
  installError.value = ''
  await env.refresh()
}
function confirmInstall(group) {
  accepted.value = false
  pending.value = group
  dialog.value.showModal()
}
async function install() {
  const pkg = pending.value
  dialog.value.close()
  installError.value = ''
  message.value = t('environment.preparingDownload')
  installing.value = true
  emit('busy', true)
  const onLog = new Channel()
  onLog.onmessage = line => { message.value = line }
  try {
    await invoke('install_tool', { name: pkg.id, acceptedAndroidLicense: accepted.value, onLog })
    env.markInstalled(pkg.id)
    message.value = t('environment.installedNotice', { label: pkg.label })
  } catch (e) {
    installError.value = String(e)
    message.value = ''
  } finally {
    installing.value = false
    emit('busy', false)
  }
}
onMounted(() => {
  void env.ensureChecked()
})
onActivated(() => {
  if (env.needsRefresh.value && !installing.value) {
    message.value = ''
    installError.value = ''
    void env.refresh()
  }
})
</script>
<template>
  <header>
    <div><h1>{{ t('environment.title') }}</h1><p>{{ t('environment.subtitle') }}</p></div>
    <button class="secondary" :disabled="busy" @click="refresh"><Icon name="refresh" :size="15"/>{{ t('environment.recheck') }}</button>
  </header>
  <p v-if="error" class="notice error" role="alert">{{ error }}</p>
  <p v-else-if="busy || message" class="notice" role="status">{{ message || t('environment.checking') }}</p>
  <section v-for="group in groups" :key="group.id" class="component panel">
    <div class="row">
      <div><h2>{{ group.label }}</h2><p>{{ group.use }}</p></div>
      <span v-if="group.awaitingCheck" class="hint">{{ t('environment.awaitingCheck') }}</span>
      <span v-else-if="group.installed" class="ready"><Icon name="check" :size="16"/>{{ t('environment.ready') }}</span>
      <button v-else-if="group.items.length" :disabled="busy" class="secondary" @click="confirmInstall(group)"><Icon name="down" :size="15"/>{{ t('environment.installComponent') }}</button>
    </div>
    <div v-for="check in group.items" :key="check.name" class="check">
      <b :class="{ missing: !check.available }">{{ check.name }}</b>
      <div>
        <span>{{ check.detail }}</span>
        <div v-if="check.signerAlignment" class="signer-defaults">
          <span>{{ t('environment.signerResources') }}<b :class="{ ready: check.signerAlignment.resources }">{{ capabilityLabel(check.signerAlignment.resources, locale) }}</b></span>
          <span>{{ t('environment.signerNative16k') }}<b :class="{ ready: check.signerAlignment.native16k }">{{ capabilityLabel(check.signerAlignment.native16k, locale) }}</b></span>
        </div>
      </div>
    </div>
  </section>
  <dialog ref="dialog" aria-labelledby="download-title">
    <div v-if="pending">
      <h2 id="download-title">{{ t('environment.installTitle', { version: pending.version }) }}</h2>
      <p>{{ pending.source }}</p>
      <p>{{ t('environment.installPathBefore') }}<code>~/.apkdev/{{ pending.path }}</code>{{ t('environment.installPathAfter') }}</p>
      <template v-if="['platform-tools','build-tools'].includes(pending.id)">
        <button class="link" @click="invoke('show_location', { path: null })">{{ t('environment.readAndroidLicense') }} <Icon name="external" :size="15"/></button>
        <label class="consent"><input v-model="accepted" type="checkbox"/>{{ t('environment.acceptAndroidLicense') }}</label>
      </template>
      <div class="buttons">
        <button class="secondary" @click="dialog.close()">{{ t('common.cancel') }}</button>
        <button class="primary" :disabled="['platform-tools','build-tools'].includes(pending.id) && !accepted" @click="install">{{ t('environment.downloadAndInstall') }}</button>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
.signer-defaults { display: flex; gap: 6px 24px; flex-wrap: wrap; margin-top: 7px; font-family: var(--font-sans); }
.signer-defaults b { margin-left: 5px; font-weight: 600; }
</style>
