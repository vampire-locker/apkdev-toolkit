<script setup>
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { useT } from './i18n'

const props = defineProps({ source: String, lines: Array })
const emit = defineEmits(['change', 'state'])
const { t } = useT()
const keyword = ref('')
const tag = ref('')
const level = ref('')
const incidents = ref(false)
const page = ref(0)
const result = ref(null)
const error = ref('')
const busy = ref(false)
const active = computed(() => Boolean(keyword.value.trim() || tag.value.trim() || level.value || incidents.value))
let timer
let revision = 0
let dirty = false

function emitState() {
  emit('state', {
    active: active.value,
    keyword: keyword.value,
    tag: tag.value,
    level: level.value,
    incidents: incidents.value,
    total: result.value?.total ?? 0,
    loading: busy.value,
  })
}

function clear() {
  keyword.value = tag.value = level.value = ''
  incidents.value = false
  page.value = 0
}
async function run() {
  timer = null
  if (busy.value) { dirty = true; return }
  const current = revision
  if (!active.value) return
  busy.value = true
  emitState()
  try {
    const query = {
      path: props.source || null, live: props.source ? null : props.lines.join('\n'),
      keyword: keyword.value, tag: tag.value, level: level.value, incidents: incidents.value, page: page.value,
    }
    const response = await invoke('filter_log', { query })
    if (current !== revision) return
    if (page.value && page.value >= response.pages) {
      page.value = Math.max(0, response.pages - 1)
      return
    }
    error.value = ''
    result.value = response
    emit('change', response.rows, keyword.value.trim())
    emitState()
  } catch (e) {
    if (current === revision) error.value = String(e)
  } finally {
    busy.value = false
    emitState()
    if (dirty) { dirty = false; schedule(100) }
  }
}
function schedule(ms) {
  clearTimeout(timer)
  if (active.value) timer = setTimeout(run, ms)
}
function resetView() {
  revision++
  result.value = null
  error.value = ''
  emit('change', active.value ? [] : null, '')
  emitState()
  schedule(180)
}
watch([keyword, tag, level, incidents, () => props.source], () => {
  page.value = 0
  resetView()
})
watch(page, resetView)
watch(() => props.lines, () => {
  if (!active.value || props.source) return
  if (!props.lines.length) { clear(); return }
  if (busy.value) dirty = true
  else if (!timer) schedule(200)
}, { deep: true })
onBeforeUnmount(() => { revision++; clearTimeout(timer); dirty = false })
</script>

<template>
  <div class="filters">
    <div class="inputs">
      <input type="search" v-model="keyword" :placeholder="t('logFilter.searchPlaceholder')" :aria-label="t('logFilter.searchPlaceholder')" maxlength="200"/>
      <input v-model="tag" placeholder="Tag" :aria-label="t('logFilter.tagAria')" maxlength="100"/>
      <select v-model="level" :aria-label="t('logFilter.levelAria')">
        <option value="">{{ t('logFilter.allLevels') }}</option>
        <option v-for="item in ['Verbose','Debug','Info','Warn','Error','Fatal','Assert']" :key="item" :value="item[0]">{{ item }}</option>
      </select>
      <label><input type="checkbox" v-model="incidents"/>{{ t('logFilter.incidents') }}</label>
      <button class="link" :disabled="!active" @click="clear">{{ t('common.reset') }}</button>
    </div>
    <div v-if="active" class="row meta">
      <span v-if="error" role="alert">{{ error }}</span>
      <span v-else>{{ source ? t('logFilter.scopeFull') : t('logFilter.scopeWindow') }} · {{ result ? t('logFilter.matchedRows', { total: result.total.toLocaleString() }) : t('logFilter.searching') }} · {{ t('logFilter.scopeNote') }}</span>
      <div v-if="result?.pages > 1">
        <button class="link" :disabled="page === 0" @click="page--">{{ t('common.previousPage') }}</button>
        {{ page + 1 }} / {{ result.pages }}
        <button class="link" :disabled="page + 1 === result.pages" @click="page++">{{ t('common.nextPage') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.filters { border-bottom:1px solid var(--line); padding:9px 14px; }
.inputs { display:grid; grid-template-columns:minmax(92px,2fr) minmax(66px,1fr) auto auto auto; align-items:center; gap:10px; }
.inputs input:not([type=checkbox]),select { font:inherit; font-size:13px; color:inherit; background-color:var(--input-bg); height:32px; padding:0 9px; border:1px solid var(--input-border); border-radius:7px; }
.inputs select { padding:0 8px 0 9px; line-height:30px; }
label { display:flex; align-items:center; gap:4px; font-weight:400; white-space:nowrap; }
.meta { margin-top:6px; font-size:12px; color:var(--muted); flex-wrap:wrap; }
.meta > div { display:flex; align-items:center; gap:10px; }
.meta [role=alert] { color:var(--error-ink); }
.filters .link { font-size:12px; margin:0; }
</style>
