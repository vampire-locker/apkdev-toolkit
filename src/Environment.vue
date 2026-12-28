<script setup>
import { computed, onActivated, onMounted, ref } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import Icon from './Icon.vue'
import ProjectDoctor from './ProjectDoctor.vue'
import { capabilityLabel } from './alignment'
import { useEnvironment } from './environment'
import { useT } from './i18n'

const emit = defineEmits(['navigate'])
const { t, locale } = useT()
const env = useEnvironment()
const activeTab = ref('tools')

const packageList = [
  {
    id: 'java',
    tools: ['java'],
    label: 'Java',
    version: 'Temurin JRE 21.0.13.1+2',
    source: 'Eclipse Adoptium · 42–50 MB',
    path: 'runtime/java',
    sizeMb: 48,
    importFilters: [{ name: 'Archive', extensions: ['tar.gz', 'tgz', 'gz', 'zip'] }],
  },
  {
    id: 'apktool',
    tools: ['apktool'],
    label: 'Apktool',
    version: 'Apktool 3.0.3',
    source: 'iBotPeaches / Apktool · 16 MB',
    path: 'tools/apktool/apktool.jar',
    sizeMb: 16,
    importFilters: [{ name: 'Apktool JAR', extensions: ['jar'] }],
  },
  {
    id: 'platform-tools',
    tools: ['adb'],
    label: 'Android Platform-Tools',
    version: 'Android SDK Platform-Tools 37.0.3',
    source: 'Google · 9–17 MB',
    path: 'tools/platform-tools',
    sizeMb: 17,
    importFilters: [{ name: 'ZIP Archive', extensions: ['zip'] }],
  },
  {
    id: 'build-tools',
    tools: ['aapt', 'zipalign', 'apksigner'],
    label: 'Android Build-Tools',
    version: 'Android SDK Build-Tools 36.0.0',
    source: 'Google · 59–80 MB',
    path: 'tools/build-tools/36.0.0',
    sizeMb: 79,
    importFilters: [{ name: 'ZIP Archive', extensions: ['zip'] }],
  },
]

const dialog = ref()
const pendingList = ref([])
const accepted = ref(false)
const androidLicenseAcceptedOnce = ref(false)

function openDialog(el) {
  const node = el && typeof el.showModal === 'function' ? el : el?.value
  if (node && !node.open) node.showModal()
}
function closeDialog(el) {
  const node = el && typeof el.close === 'function' ? el : el?.value
  if (node?.open) node.close()
}

const groups = computed(() =>
  packageList.map(p => {
    const use = t('environment.packages.' + p.id)
    const items = env.checks.value.filter(c => p.tools.includes(c.name))
    const installed = items.length > 0 && items.every(c => c.available)
    const active = env.activeInstall.value?.id === p.id ? env.activeInstall.value : null
    const queued = env.isQueued(p.id)
    const installError = env.installErrors.value[p.id] || null
    return { ...p, use, items, installed, active, queued, installError }
  }),
)

const missingGroups = computed(() =>
  groups.value.filter(g => g.items.length > 0 && !g.installed && !g.active && !g.queued),
)

const failedGroups = computed(() =>
  groups.value.filter(g => !g.installed && !!g.installError && !g.active && !g.queued),
)

const needsLicenseInDialog = computed(() =>
  pendingList.value.some(p => ['platform-tools', 'build-tools'].includes(p.id)),
)

const totalPendingMb = computed(() =>
  pendingList.value.reduce((sum, p) => sum + (p.sizeMb || 0), 0),
)

const batchProgressText = computed(() => {
  if (!env.installing.value) return ''
  const total = Math.max(env.batchTotal.value, 1)
  const current = Math.min(env.batchCompleted.value + 1, total)
  const activePkg = packageList.find(p => p.id === env.activeInstall.value?.id)
  if (total > 1) {
    return t('environment.batchProgress', {
      current,
      total,
      label: activePkg?.label || '',
    })
  }
  return t('environment.singleProgress', { label: activePkg?.label || '' })
})

const batchSummaryNotice = computed(() => {
  const summary = env.batchSummary.value
  if (!summary) return null
  const labelFor = id => packageList.find(p => p.id === id)?.label || id
  if (summary.failed.length > 0 && summary.installed.length > 0) {
    return {
      tone: 'warn',
      text: t('environment.summaryPartial', {
        installed: summary.installed.length,
        failed: summary.failed.length,
        failedNames: summary.failed.map(labelFor).join(locale.value === 'en' ? ', ' : '、'),
      }),
    }
  }
  if (summary.installed.length > 0 && summary.failed.length === 0) {
    return {
      tone: 'success',
      text: t('environment.summaryDone', {
        names: summary.installed.map(labelFor).join(locale.value === 'en' ? ', ' : '、'),
      }),
    }
  }
  return null
})

function formatMb(bytes) {
  return (bytes / 1_000_000).toFixed(1)
}

function formatSpeed(bps) {
  if (!bps || bps < 1024) return ''
  if (bps >= 1_000_000) return `${(bps / 1_000_000).toFixed(1)} MB/s`
  return `${Math.round(bps / 1000)} KB/s`
}

function progressPercent(active) {
  if (!active || !active.total || active.total <= 0) return 0
  return Math.min(100, Math.round((active.downloaded / active.total) * 100))
}

function isDeterminate(active) {
  return (
    active &&
    ['downloading', 'retrying'].includes(active.stage) &&
    active.total > 0 &&
    active.downloaded > 0
  )
}

function stageBadge(active) {
  if (!active) return ''
  if (active.stage === 'verifying') return t('environment.badgeVerifying')
  if (active.stage === 'extracting') return t('environment.badgeExtracting')
  if (active.stage === 'importing') return t('environment.badgeImporting')
  if (active.stage === 'checking') return t('environment.badgeChecking')
  return ''
}

function stageLabel(active) {
  if (!active) return ''
  if (active.stage === 'retrying') {
    return t('environment.stageRetrying', {
      attempt: active.attempt,
      max: active.maxAttempts,
    })
  }
  if (active.stage === 'downloading') {
    const pct = progressPercent(active)
    if (active.attempt > 1) {
      return t('environment.stageDownloadingRetry', {
        attempt: active.attempt,
        max: active.maxAttempts,
        percent: pct,
      })
    }
    return active.total > 0 && active.downloaded > 0
      ? t('environment.stageDownloadingPct', { percent: pct })
      : t('environment.stageConnecting')
  }
  if (active.stage === 'verifying') return t('environment.stageVerifying')
  if (active.stage === 'extracting') return t('environment.stageExtracting')
  if (active.stage === 'importing') return t('environment.stageImporting')
  if (active.stage === 'checking') return t('environment.stageChecking')
  return t('environment.preparingDownload')
}

async function refresh() {
  if (env.checking.value) return
  env.clearBatchSummary()
  await env.refresh()
}

function confirmInstall(targets) {
  const list = Array.isArray(targets) ? targets : [targets]
  if (!list.length) return
  pendingList.value = list
  accepted.value = androidLicenseAcceptedOnce.value
  openDialog(dialog)
}

function startInstall() {
  const list = pendingList.value
  if (!list.length) return
  if (needsLicenseInDialog.value) {
    if (!accepted.value) return
    androidLicenseAcceptedOnce.value = true
  }
  closeDialog(dialog)
  env.enqueue(
    list.map(p => p.id),
    { acceptedAndroidLicense: needsLicenseInDialog.value ? accepted.value : androidLicenseAcceptedOnce.value },
  )
}

function retryComponent(group) {
  const requiresLicense = ['platform-tools', 'build-tools'].includes(group.id)
  if (requiresLicense && !androidLicenseAcceptedOnce.value) {
    confirmInstall(group)
    return
  }
  env.enqueue([group.id], { acceptedAndroidLicense: androidLicenseAcceptedOnce.value })
}

function retryFailed() {
  if (!failedGroups.value.length) return
  const needsLicense = failedGroups.value.some(g => ['platform-tools', 'build-tools'].includes(g.id))
  if (needsLicense && !androidLicenseAcceptedOnce.value) {
    confirmInstall(failedGroups.value)
    return
  }
  env.enqueue(
    failedGroups.value.map(g => g.id),
    { acceptedAndroidLicense: androidLicenseAcceptedOnce.value },
  )
}

async function openDownloadPage(id) {
  try {
    await invoke('open_component_download', { name: id })
  } catch {
    // Ignore browser opener failure.
  }
}

async function importLocalFile(group) {
  if (!isTauri()) return
  closeDialog(dialog)
  try {
    const selected = await open({
      multiple: false,
      directory: false,
      title: t('environment.importFileTitle', { label: group.label }),
      filters: group.importFilters,
    })
    if (!selected || Array.isArray(selected)) return
    await env.importLocal(group.id, selected)
  } catch {
    // User canceled file picker or picker error.
  }
}

function openProxySettings() {
  emit('navigate', 'settings', 'appearance')
}

onMounted(() => {
  void env.ensureChecked()
})
onActivated(() => {
  if (env.needsRefresh.value && !env.installing.value) {
    void env.refresh()
  }
})
</script>

<template>
  <header>
    <div>
      <h1>{{ t('environment.title') }}</h1>
      <p>{{ activeTab === 'tools' ? t('environment.subtitle') : t('projectDoctor.subtitle') }}</p>
    </div>
    <div v-if="activeTab === 'tools'" class="header-actions">
      <button
        v-if="missingGroups.length > 1"
        class="primary"
        @click="confirmInstall(missingGroups)"
      >
        <Icon name="down" :size="15" />
        {{ t('environment.installAllMissing', { count: missingGroups.length }) }}
      </button>
      <button class="secondary" :disabled="env.checking.value" @click="refresh">
        <Icon name="refresh" :size="15" />
        {{ env.checking.value ? t('environment.checkingShort') : t('environment.recheck') }}
      </button>
    </div>
  </header>

  <div class="env-tabs" role="tablist" :aria-label="t('environment.tabsLabel')">
    <button
      type="button"
      role="tab"
      :aria-selected="activeTab === 'tools'"
      :class="{ active: activeTab === 'tools' }"
      @click="activeTab = 'tools'"
    >
      <Icon name="tools" :size="15" />{{ t('environment.tabTools') }}
    </button>
    <button
      type="button"
      role="tab"
      :aria-selected="activeTab === 'project'"
      :class="{ active: activeTab === 'project' }"
      @click="activeTab = 'project'"
    >
      <Icon name="verify" :size="15" />{{ t('environment.tabProject') }}
    </button>
  </div>

  <ProjectDoctor v-if="activeTab === 'project'" />

  <template v-else>

  <p v-if="env.error.value" class="notice error" role="alert">{{ env.error.value }}</p>

  <div v-if="env.installing.value" class="notice env-banner" role="status">
    <div class="env-banner-copy">
      <span class="env-banner-dot" aria-hidden="true"></span>
      <span>{{ batchProgressText }}</span>
      <span class="env-banner-hint">{{ t('environment.backgroundHint') }}</span>
    </div>
    <button class="link small" @click="env.cancelInstall({ clearQueue: true })">
      {{ env.queue.value.length > 0 ? t('environment.cancelAll') : t('common.cancel') }}
    </button>
  </div>

  <div
    v-else-if="batchSummaryNotice"
    class="notice env-banner"
    :class="batchSummaryNotice.tone"
    role="status"
  >
    <span>{{ batchSummaryNotice.text }}</span>
    <div class="env-banner-actions">
      <button v-if="failedGroups.length > 0" class="link small" @click="retryFailed">
        {{ t('environment.retryFailed') }}
      </button>
      <button
        class="icon-dismiss"
        :aria-label="t('common.close')"
        @click="env.clearBatchSummary()"
      >
        <Icon name="close" :size="14" />
      </button>
    </div>
  </div>

  <p v-else-if="env.checking.value && !env.checks.value.length" class="notice" role="status">
    {{ t('environment.checking') }}
  </p>

  <section v-for="group in groups" :key="group.id" class="component panel">
    <div class="row">
      <div>
        <h2>{{ group.label }}</h2>
        <p>{{ group.use }}</p>
      </div>
      <div class="card-actions">
        <span v-if="group.installed && !group.active" class="ready">
          <Icon name="check" :size="16" />{{ t('environment.ready') }}
        </span>
        <template v-else-if="group.active">
          <button
            v-if="['downloading', 'retrying'].includes(group.active.stage)"
            class="secondary compact"
            @click="env.cancelInstall()"
          >
            {{ t('common.cancel') }}
          </button>
          <span v-else class="stage-pill">{{ stageBadge(group.active) }}</span>
        </template>
        <template v-else-if="group.queued">
          <span class="queue-pill">{{ t('environment.queued') }}</span>
          <button class="link compact" @click="env.removeFromQueue(group.id)">
            {{ t('environment.removeFromQueue') }}
          </button>
        </template>
        <button
          v-else-if="group.items.length"
          class="secondary"
          @click="confirmInstall(group)"
        >
          <Icon name="down" :size="15" />
          {{ env.installing.value ? t('environment.addToQueue') : t('environment.installComponent') }}
        </button>
      </div>
    </div>

    <div v-if="group.active" class="install-progress" role="status">
      <div class="progress-head">
        <span class="progress-stage">{{ stageLabel(group.active) }}</span>
        <span v-if="group.active.total > 0 && ['downloading', 'retrying'].includes(group.active.stage)" class="progress-stats">
          {{ formatMb(group.active.downloaded) }} / {{ formatMb(group.active.total) }} MB
          <template v-if="formatSpeed(group.active.speedBps)"> · {{ formatSpeed(group.active.speedBps) }}</template>
        </span>
      </div>
      <div class="progress-track" :class="{ indeterminate: !isDeterminate(group.active) }">
        <div
          class="progress-fill"
          :style="isDeterminate(group.active) ? { width: progressPercent(group.active) + '%' } : undefined"
        ></div>
      </div>
    </div>

    <div v-else-if="group.installError" class="install-error" role="alert">
      <p class="install-error-summary">{{ group.installError.summary }}</p>
      <div class="install-error-actions">
        <button class="secondary compact" @click="retryComponent(group)">
          <Icon name="refresh" :size="14" />{{ t('environment.retry') }}
        </button>
        <button
          v-if="['network', 'proxy'].includes(group.installError.kind)"
          class="secondary compact"
          @click="openProxySettings"
        >
          <Icon name="link" :size="14" />{{ t('environment.openProxySettings') }}
        </button>
        <button class="secondary compact" @click="importLocalFile(group)">
          <Icon name="folder" :size="14" />{{ t('environment.importLocal') }}
        </button>
        <button class="link compact" @click="openDownloadPage(group.id)">
          {{ t('environment.openOfficialDownload') }} <Icon name="external" :size="13" />
        </button>
      </div>
      <details v-if="group.installError.detail" class="install-error-detail">
        <summary>{{ t('environment.technicalDetail') }}</summary>
        <code>{{ group.installError.detail }}</code>
      </details>
    </div>

    <div v-for="check in group.items" :key="check.name" class="check">
      <b :class="{ missing: !check.available }">{{ check.name }}</b>
      <div>
        <span>{{ check.detail }}</span>
        <div v-if="check.signerAlignment" class="signer-defaults">
          <span>
            {{ t('environment.signerResources') }}
            <b :class="{ ready: check.signerAlignment.resources }">{{ capabilityLabel(check.signerAlignment.resources, locale) }}</b>
          </span>
          <span>
            {{ t('environment.signerNative16k') }}
            <b :class="{ ready: check.signerAlignment.native16k }">{{ capabilityLabel(check.signerAlignment.native16k, locale) }}</b>
          </span>
        </div>
      </div>
    </div>
  </section>
  </template>

  <dialog ref="dialog" class="install-dialog" aria-labelledby="download-title">
    <div v-if="pendingList.length">
      <h2 id="download-title">
        {{
          pendingList.length === 1
            ? t('environment.installTitle', { version: pendingList[0].version })
            : t('environment.batchInstallTitle', { count: pendingList.length })
        }}
      </h2>

      <p v-if="pendingList.length === 1" class="dialog-sub">{{ pendingList[0].source }}</p>
      <ul v-else class="batch-list">
        <li v-for="pkg in pendingList" :key="pkg.id">
          <strong>{{ pkg.version }}</strong>
          <span>{{ pkg.source }}</span>
        </li>
      </ul>

      <p class="dialog-path">
        <template v-if="pendingList.length === 1">
          {{ t('environment.installPathBefore') }}<code>~/.apkdev/{{ pendingList[0].path }}</code>{{ t('environment.installPathAfter') }}
        </template>
        <template v-else>
          {{ t('environment.batchInstallDesc', { size: totalPendingMb }) }}<code>~/.apkdev/</code>{{ t('environment.installPathAfter') }}
        </template>
      </p>

      <p class="dialog-proxy-note">{{ t('environment.proxyAutoHint') }}</p>

      <template v-if="needsLicenseInDialog">
        <button class="link dialog-license-link" @click="invoke('show_location', { path: null })">
          {{ t('environment.readAndroidLicense') }} <Icon name="external" :size="15" />
        </button>
        <label class="consent">
          <input v-model="accepted" type="checkbox" />
          {{ t('environment.acceptAndroidLicense') }}
        </label>
      </template>

      <div class="dialog-foot">
        <button
          v-if="pendingList.length === 1"
          class="link compact"
          @click="importLocalFile(pendingList[0])"
        >
          {{ t('environment.alreadyHaveFileImport') }}
        </button>
        <span v-else></span>
        <div class="buttons">
          <button class="secondary" @click="closeDialog(dialog)">{{ t('common.cancel') }}</button>
          <button
            class="primary"
            :disabled="needsLicenseInDialog && !accepted"
            @click="startInstall"
          >
            {{ env.installing.value ? t('environment.addToQueue') : t('environment.downloadAndInstall') }}
          </button>
        </div>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
.header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  flex-wrap: nowrap;
}
.env-tabs {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px;
  border-radius: 10px;
  background: var(--seg-bg);
  align-self: flex-start;
}
.env-tabs button {
  padding: 6px 14px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--seg-ink);
  font-size: 13px;
  font-weight: 500;
}
.env-tabs button.active {
  background: var(--seg-active-bg);
  color: var(--seg-active-ink);
  box-shadow: var(--seg-active-shadow);
}
.card-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}
.compact {
  padding: 5px 11px;
  font-size: 12.5px;
  min-height: 30px;
}
.link.compact {
  padding: 2px 4px;
  min-height: auto;
}
.env-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.env-banner.success {
  background: var(--success-bg);
  border-color: color-mix(in srgb, var(--success) 24%, transparent);
  color: var(--success);
}
.env-banner.warn {
  background: var(--notice-bg);
  border-color: color-mix(in srgb, var(--warn-ink) 28%, transparent);
  color: var(--warn-ink);
}
.env-banner-copy {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.env-banner-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: #3b82f6;
  flex-shrink: 0;
  animation: env-pulse 1.3s ease-in-out infinite;
}
.env-banner-hint {
  color: var(--muted);
  font-size: 12.5px;
}
.env-banner-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.icon-dismiss {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: currentColor;
  opacity: 0.7;
  cursor: pointer;
}
.icon-dismiss:hover {
  opacity: 1;
  background: var(--hover, rgba(128, 128, 128, 0.12));
}
.stage-pill,
.queue-pill {
  display: inline-flex;
  align-items: center;
  padding: 3px 10px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 500;
  background: var(--surface-2, var(--notice-bg));
  color: var(--muted);
}
.stage-pill {
  color: var(--accent, var(--ink));
}
.install-progress {
  margin-top: 12px;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--surface-2, var(--notice-bg));
  border: 1px solid var(--line-soft);
}
.progress-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 8px;
  font-size: 12.5px;
}
.progress-stage {
  color: var(--ink);
  font-weight: 500;
}
.progress-stats {
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.progress-track {
  position: relative;
  height: 6px;
  border-radius: 999px;
  background: var(--line, rgba(128, 128, 128, 0.18));
  overflow: hidden;
}
.progress-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--primary-bg);
  transition: width 180ms ease-out;
}
.progress-track.indeterminate .progress-fill {
  position: absolute;
  width: 36%;
  animation: env-indeterminate 1.25s ease-in-out infinite;
}
.install-error {
  margin-top: 12px;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--error-bg);
  border: 1px solid var(--error-border);
  color: var(--error-ink);
}
.install-error-summary {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
}
.install-error-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 10px;
}
.install-error-actions .link {
  color: var(--error-ink);
}
.install-error-detail {
  margin-top: 8px;
  font-size: 12px;
}
.install-error-detail summary {
  cursor: pointer;
  opacity: 0.8;
  user-select: none;
}
.install-error-detail code {
  display: block;
  margin-top: 6px;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--inline-code-bg);
  color: var(--inline-code-ink);
  font-family: var(--font-mono);
  font-size: 11.5px;
  line-height: 1.5;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.install-dialog {
  width: min(500px, 92vw);
}
.batch-list {
  list-style: none;
  margin: 12px 0;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--surface-2, var(--notice-bg));
  border: 1px solid var(--line-soft);
  display: grid;
  gap: 8px;
}
.batch-list li {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  font-size: 13px;
}
.batch-list span {
  color: var(--muted);
  font-size: 12px;
}
.dialog-sub,
.dialog-path,
.dialog-proxy-note {
  margin: 8px 0 0;
  font-size: 13px;
  line-height: 1.6;
}
.dialog-proxy-note {
  color: var(--muted);
  font-size: 12.5px;
}
.dialog-license-link {
  margin-top: 12px;
  padding-left: 0;
}
.dialog-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 18px;
  flex-wrap: wrap;
}
.dialog-foot .buttons {
  margin-top: 0;
}
.signer-defaults {
  display: flex;
  gap: 6px 24px;
  flex-wrap: wrap;
  margin-top: 7px;
  font-family: var(--font-sans);
}
.signer-defaults b {
  margin-left: 5px;
  font-weight: 600;
}
@keyframes env-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.45; transform: scale(0.85); }
}
@keyframes env-indeterminate {
  0% { left: -36%; }
  100% { left: 100%; }
}
</style>
