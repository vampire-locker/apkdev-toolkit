<script setup>
import { computed, nextTick, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { modelName } from './models'
import { useT } from './i18n'
import Icon from './Icon.vue'

defineProps({ manageOnly: Boolean })
const emit = defineEmits(['resume', 'summary', 'deleted'])
const { t, locale } = useT()
const panel = ref()
const confirm = ref()
const renameInput = ref()
const items = ref([])
const search = ref('')
const stats = ref(null)
const error = ref('')
const busy = ref(false)
const action = ref('')
const selected = ref()
const title = ref('')

const summary = computed(() => {
  if (!stats.value) return ''
  const { sessions, logs, bytes } = stats.value
  const size = bytes < 1048576 ? (bytes / 1024).toFixed(1) + ' KiB' : (bytes / 1048576).toFixed(2) + ' MiB'
  return t('history.summary', { sessions, logs, size })
})

function dayKey(ts) {
  const d = new Date(ts)
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`
}

function dayHeading(ts) {
  const d = new Date(ts)
  const now = new Date()
  const key = dayKey(ts)
  const formatted = d.toLocaleDateString(locale.value)
  if (key === dayKey(now.getTime())) return `${t('history.today')} · ${formatted}`
  const yesterday = new Date(now)
  yesterday.setDate(now.getDate() - 1)
  if (key === dayKey(yesterday.getTime())) return `${t('history.yesterday')} · ${formatted}`
  return formatted
}

function timeLabel(ts) {
  return new Date(ts).toLocaleTimeString(locale.value, { hour: '2-digit', minute: '2-digit' })
}

const groups = computed(() => {
  const needle = search.value.trim().toLowerCase()
  const grouped = new Map()
  for (const item of items.value) {
    if (needle && ![item.title, item.filename, item.model].some(s => s.toLowerCase().includes(needle))) continue
    const key = dayKey(item.updated)
    if (!grouped.has(key)) grouped.set(key, { key, label: dayHeading(item.updated), entries: [] })
    grouped.get(key).entries.push(item)
  }
  return [...grouped.values()]
})

async function update(request) {
  busy.value = true
  error.value = ''
  try {
    const result = await invoke('manage_history', { request })
    if (['clear', 'delete'].includes(request.action)) emit('deleted')
    items.value = result.entries
    stats.value = { sessions: items.value.length, logs: result.logs, bytes: result.bytes }
    emit('summary', summary.value)
  } catch (e) { error.value = String(e) }
  finally { busy.value = false }
}

function open() {
  search.value = ''
  panel.value.showModal()
  nextTick(() => panel.value?.focus({ preventScroll: true }))
  update({ action: 'list' })
}

function edit(type, item) {
  action.value = type
  selected.value = item
  title.value = item?.title || ''
  confirm.value.showModal()
  nextTick(() => {
    if (type === 'rename') renameInput.value?.focus({ preventScroll: true })
    else confirm.value?.focus({ preventScroll: true })
  })
}

function apply() {
  confirm.value.close()
  update({ action: action.value, id: selected.value?.id, title: title.value.trim() })
}

function load(item) {
  panel.value.close()
  emit('resume', item.id)
}

defineExpose({ open })
</script>
<template>
  <dialog ref="panel" tabindex="-1" class="history-dialog" :aria-label="t('history.title')">
    <div class="hd-top">
      <div class="hd-head">
        <div class="hd-title-group">
          <h2>{{ t('history.title') }}</h2>
          <span role="status" class="hd-stats">{{ busy ? t('history.loading') : summary }}</span>
        </div>
        <button type="button" class="hd-close" :title="t('common.close')" :aria-label="t('common.close')" @click="panel.close()">
          <Icon name="close" :size="16"/>
        </button>
      </div>
      <div class="hd-search">
        <Icon name="search" :size="15" class="hd-search-icon"/>
        <input v-model="search" :aria-label="t('history.searchAria')" :placeholder="t('history.searchPlaceholder')"/>
        <button v-if="search" type="button" class="hd-search-clear" :aria-label="t('common.reset')" @click="search = ''">
          <Icon name="close" :size="13"/>
        </button>
      </div>
    </div>

    <div class="hd-body">
      <p v-if="error" class="notice error hd-alert" role="alert">{{ error }}</p>
      <div v-else-if="busy" class="hd-empty">
        <Icon name="refresh" class="spin" :size="18"/>
        <span>{{ t('history.loading') }}</span>
      </div>
      <div v-else-if="!groups.length" class="hd-empty">
        <Icon name="file" :size="20"/>
        <span>{{ search ? t('history.emptySearch') : t('history.emptyList') }}</span>
      </div>
      <div v-else class="hd-groups">
        <section v-for="group in groups" :key="group.key" class="hd-group">
          <div class="hd-day">
            <span>{{ group.label }}</span>
            <span class="hd-day-count">{{ group.entries.length }}</span>
          </div>
          <div class="hd-list">
            <div
              v-for="item in group.entries"
              :key="item.id"
              class="hd-item"
              :class="{ clickable: !manageOnly, 'manage-only': manageOnly }"
            >
              <component
                :is="manageOnly ? 'div' : 'button'"
                class="hd-main"
                :type="manageOnly ? undefined : 'button'"
                :title="item.title"
                @click="!manageOnly && load(item)"
              >
                <div class="hd-item-top">
                  <strong class="hd-item-title">{{ item.title }}</strong>
                  <time class="hd-item-time">{{ timeLabel(item.updated) }}</time>
                </div>
                <div class="hd-item-meta">
                  <span class="hd-file" :title="item.filename">
                    <Icon name="file" :size="12"/>{{ item.filename }}
                  </span>
                  <span class="hd-model-pill">{{ modelName(item.model) }}</span>
                </div>
              </component>
              <div class="hd-actions">
                <button
                  type="button"
                  class="hd-act-btn"
                  :title="t('common.rename')"
                  :aria-label="t('common.rename')"
                  @click.stop="edit('rename', item)"
                >
                  <Icon name="edit" :size="14"/>
                </button>
                <button
                  type="button"
                  class="hd-act-btn danger"
                  :title="t('common.delete')"
                  :aria-label="t('common.delete')"
                  @click.stop="edit('delete', item)"
                >
                  <Icon name="trash" :size="14"/>
                </button>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>

    <div class="hd-foot">
      <p class="hd-hint">{{ !manageOnly ? t('history.resumeHint') : summary }}</p>
      <button
        type="button"
        class="hd-clear-all"
        :disabled="busy || !items.length"
        @click="edit('clear')"
      >
        <Icon name="trash" :size="13"/>{{ t('history.clearAll') }}
      </button>
    </div>
  </dialog>

  <dialog ref="confirm" tabindex="-1" :aria-label="t('history.editDialogAria')">
    <form @submit.prevent="apply">
      <h2>{{ action === 'rename' ? t('history.renameTitle') : action === 'clear' ? t('history.clearTitle') : t('history.deleteTitle') }}</h2>
      <input ref="renameInput" v-if="action === 'rename'" v-model="title" :aria-label="t('history.sessionTitleAria')" maxlength="100" required/>
      <p v-else>{{ t('history.deleteDesc', { target: action === 'clear' ? t('history.targetAll') : t('history.targetOne') }) }}</p>
      <div class="buttons">
        <button class="secondary" type="button" @click="confirm.close()">{{ t('common.cancel') }}</button>
        <button class="primary" :class="{ 'danger-btn': action !== 'rename' }" :disabled="action === 'rename' && !title.trim()">
          {{ action === 'rename' ? t('history.saveTitle') : t('history.confirmDelete') }}
        </button>
      </div>
    </form>
  </dialog>
</template>
<style scoped>
.history-dialog {
  width: min(680px, 90vw);
  height: min(560px, 82vh);
  max-height: 82vh;
  padding: 0;
  overflow: hidden;
}
.history-dialog[open] {
  display: flex;
  flex-direction: column;
}
.hd-top {
  padding: 18px 20px 14px;
  border-bottom: 1px solid var(--line);
  background: var(--dialog-bg);
  flex: none;
}
.hd-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.hd-title-group {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
  flex-wrap: wrap;
}
.hd-title-group h2 {
  margin: 0;
  font-size: 16px;
}
.hd-stats {
  font-size: 12px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.hd-close {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  color: var(--muted);
  justify-content: center;
  flex: none;
}
.hd-close:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.hd-search {
  position: relative;
  display: flex;
  align-items: center;
  margin-top: 12px;
  background: var(--input-bg);
  border: 1px solid var(--input-border);
  border-radius: 9px;
  padding: 0 10px;
  height: 36px;
  gap: 8px;
  transition: border-color .14s ease, box-shadow .14s ease;
}
.hd-search:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--focus-shadow);
}
.hd-search-icon {
  color: var(--muted-2);
  flex: none;
}
.hd-search input {
  flex: 1;
  min-width: 0;
  height: 100%;
  border: none;
  background: transparent;
  padding: 0;
  font-size: 13px;
  box-shadow: none;
}
.hd-search input:focus {
  outline: none;
  box-shadow: none;
}
.hd-search-clear {
  width: 22px;
  height: 22px;
  border-radius: 999px;
  color: var(--muted);
  justify-content: center;
  flex: none;
}
.hd-search-clear:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.hd-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 14px 14px 16px;
}
.hd-alert {
  margin: 4px 6px;
}
.hd-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 44px 20px;
  text-align: center;
  color: var(--muted);
  font-size: 13px;
}
.hd-empty svg {
  opacity: .55;
}
.hd-groups {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.hd-day {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 10px 6px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--muted-2);
  font-variant-numeric: tabular-nums;
}
.hd-day-count {
  padding: 0 6px;
  border-radius: 999px;
  background: var(--soft);
  color: var(--muted);
  font-size: 11px;
  line-height: 1.5;
}
.hd-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.hd-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px;
  border-radius: 10px;
  border: 1px solid transparent;
  transition: background-color .14s ease, border-color .14s ease;
}
.hd-item.manage-only {
  padding-right: 6px;
}
.hd-item:hover {
  background: var(--surface-subtle);
  border-color: var(--line);
}
.hd-main {
  flex: 1;
  min-width: 0;
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  justify-content: flex-start;
  gap: 5px;
  padding: 9px 12px;
  text-align: left;
  border-radius: 8px;
}
.hd-item.clickable .hd-main {
  cursor: pointer;
}
.hd-item-top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  min-width: 0;
}
.hd-item-title {
  font-size: 13.5px;
  font-weight: 500;
  color: var(--ink-strong);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.hd-item-time {
  font-size: 11.5px;
  color: var(--muted-2);
  font-variant-numeric: tabular-nums;
  flex: none;
  transition: opacity .12s ease;
}
.hd-item.clickable:hover .hd-item-time,
.hd-item.clickable:focus-within .hd-item-time {
  opacity: 0;
}
.hd-item-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.hd-file {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  font-size: 12px;
  color: var(--muted);
  font-family: var(--font-mono);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.hd-file svg {
  flex: none;
  opacity: .7;
}
.hd-model-pill {
  flex: none;
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--soft);
  color: var(--ink-secondary);
  font-size: 11px;
  font-weight: 500;
  line-height: 1.5;
}
.hd-actions {
  position: absolute;
  right: 8px;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  align-items: center;
  gap: 2px;
  padding-left: 10px;
  background: linear-gradient(90deg, transparent, var(--surface-subtle) 22%);
  opacity: 0;
  pointer-events: none;
  transition: opacity .14s ease;
}
.hd-item.manage-only .hd-actions {
  position: static;
  transform: none;
  padding-left: 0;
  background: none;
  opacity: .65;
  pointer-events: auto;
}
.hd-item:hover .hd-actions,
.hd-item:focus-within .hd-actions {
  opacity: 1;
  pointer-events: auto;
}
.hd-act-btn {
  width: 28px;
  height: 28px;
  border-radius: 7px;
  color: var(--muted);
  justify-content: center;
}
.hd-act-btn:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.hd-act-btn.danger:hover {
  background: var(--error-bg);
  color: var(--error-ink);
}
.hd-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 11px 20px;
  border-top: 1px solid var(--line);
  background: var(--surface-soft);
  flex: none;
}
.hd-hint {
  margin: 0;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.5;
}
.hd-clear-all {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  border-radius: 7px;
  font-size: 12px;
  color: var(--muted);
  flex: none;
  white-space: nowrap;
}
.hd-clear-all:hover:not(:disabled) {
  background: var(--error-bg);
  color: var(--error-ink);
}
.hd-clear-all:disabled {
  opacity: .4;
  cursor: not-allowed;
}
form input {
  margin-top: 14px;
}
.danger-btn {
  background: var(--danger-bg);
  border-color: var(--danger-border);
  color: #ffffff;
}
.danger-btn:not(:disabled):hover {
  background: var(--danger-hover);
}
</style>
