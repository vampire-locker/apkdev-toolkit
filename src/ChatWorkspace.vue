<script setup>
import { computed, nextTick, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { copyText } from './clipboard'
import { useT } from './i18n'
import Icon from './Icon.vue'
import MarkdownText from './MarkdownText.vue'

const props = defineProps({ session: Object, chat: Object, backLabel: String, title: String, exportChat: Function })
const emit = defineEmits(['back', 'new', 'clear', 'busy'])
const { t } = useT()
const { turns, pending, failed, error, report, warning, counts, latest, stopping, ask, cancel } = props.chat
const prompt = ref('')
const thread = ref()
const editor = ref()
const details = ref()
const confirmClear = ref()
const exporting = ref(false)
const notice = ref('')
const busy = computed(() => !!pending.value || exporting.value)
const attempt = computed(() => pending.value || failed.value)
const tokens = computed(() => latest.value ? latest.value.input + latest.value.output : null)
const nearLimit = computed(() => tokens.value >= props.session.provider.context_tokens * .9)
const fmt = value => value == null ? t('chat.notReturned') : value.toLocaleString()
const quickFollowups = computed(() => [
  { id: 'fix', label: t('chat.quickFixLabel'), prompt: t('chat.quickFixPrompt') },
  { id: 'timeline', label: t('chat.quickTimelineLabel'), prompt: t('chat.quickTimelinePrompt') },
  { id: 'evidence', label: t('chat.quickEvidenceLabel'), prompt: t('chat.quickEvidencePrompt') },
])
let timer
watch(busy, value => emit('busy', value), { flush: 'sync' })

function openDialog(target) {
  const el = target && typeof target.showModal === 'function' ? target : target?.value
  if (!el || el.open) return
  el.showModal()
  nextTick(() => el.focus({ preventScroll: true }))
}

function bottom() {
  nextTick(() => { if (thread.value) thread.value.scrollTop = thread.value.scrollHeight })
}
watch(() => pending.value?.answer, () => {
  const el = thread.value
  if (el && el.scrollHeight - el.clientHeight - el.scrollTop < 72) bottom()
})
async function submit(question, regenerate = false) {
  if (busy.value || !question.trim()) return
  if (!regenerate && prompt.value.trim() === question.trim()) prompt.value = ''
  const turn = ask(question, regenerate)
  bottom()
  await turn
  await nextTick()
  if (!prompt.value && failed.value && !regenerate) prompt.value = failed.value.question
  editor.value?.focus({ preventScroll: true })
}
function keydown(event) {
  if (event.key !== 'Enter' || event.shiftKey || event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  submit(prompt.value)
}
function notify(message) {
  notice.value = message
  clearTimeout(timer)
  timer = setTimeout(() => { notice.value = '' }, 3500)
}
async function copy(text) {
  try { await copyText(text); notify(t('common.copied')) }
  catch { notify(t('chat.copyFailed')) }
}
async function exportFile() {
  exporting.value = true
  try {
    const path = await props.exportChat()
    if (path) notify(t('chat.exportedTo', { path }))
  } catch (e) { notify(String(e)) }
  finally { exporting.value = false }
}
async function showReport() {
  try { await invoke('show_location', { path: report.value }) }
  catch (e) { notify(String(e)) }
}
onMounted(() => props.session.question ? submit(props.session.question) : bottom())
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <section class="chat-workspace">
    <header class="chat-topbar">
      <button class="secondary compact-btn back" :disabled="busy" @click="emit('back')">
        <Icon name="arrow" :size="14"/>{{ backLabel }}
      </button>
      <div class="actions">
        <slot name="history"/>
        <button class="link" :disabled="busy" @click="emit('new')"><Icon name="spark" :size="14"/>{{ t('chat.newChat') }}</button>
        <button class="link" :disabled="busy" @click="openDialog(confirmClear)"><Icon name="trash" :size="14"/>{{ t('chat.clearChat') }}</button>
        <button class="secondary compact-btn" :disabled="busy || !turns.length" @click="exportFile"><Icon name="down" :size="14"/>{{ t('chat.exportChat') }}</button>
      </div>
    </header>
    <section class="panel conversation">
      <div class="row summary">
        <div class="subject">
          <h1>{{ title }}</h1>
          <div class="meta-pills">
            <span class="meta-pill model"><Icon name="spark" :size="12"/>{{ session.provider.label }} · {{ session.model }}</span>
            <span v-if="session.provider?.isLocal" class="meta-pill ok">{{ t('chat.localBadge') }}</span>
            <span class="meta-pill" :class="session.enabled ? 'ok' : 'danger'">{{ session.enabled ? t('chat.redactedBadge') : t('chat.unredactedBadge') }}</span>
          </div>
        </div>
        <slot name="context"/>
      </div>
      <div class="thread" ref="thread" tabindex="0" :aria-label="t('chat.threadAria')">
        <article v-for="(turn, index) in turns" :key="index" class="turn">
          <div class="question">{{ turn.question }}</div>
          <div class="assistant-head">
            <span class="assistant-avatar"><Icon name="spark" :size="14"/></span>
            <strong>{{ session.provider.label }}</strong>
            <span class="assistant-model">{{ session.model }}</span>
          </div>
          <div class="assistant-body">
            <MarkdownText :text="turn.answer" @copy="copy"/>
            <div class="tools">
              <div class="tools-left">
                <button class="tool-btn" @click="copy(turn.answer)"><Icon name="copy" :size="13"/>{{ t('chat.copyAnswer') }}</button>
                <button v-if="index === turns.length - 1 && !pending" class="tool-btn" :disabled="busy" @click="submit(turn.question, true)"><Icon name="refresh" :size="13"/>{{ t('chat.regenerate') }}</button>
              </div>
              <span v-if="turn.usage" class="usage-tag">{{ fmt(turn.usage.input + turn.usage.output) }} Token</span>
            </div>
          </div>
        </article>
        <article v-if="attempt" class="turn">
          <div v-if="!attempt.regenerate" class="question">{{ attempt.question }}</div>
          <div class="assistant-head">
            <span class="assistant-avatar"><Icon name="spark" :size="14"/></span>
            <strong>{{ attempt.regenerate ? t('chat.regenerate') : session.provider.label }}</strong>
            <span class="assistant-model">{{ session.model }}</span>
          </div>
          <div class="assistant-body">
            <MarkdownText v-if="attempt.answer" :text="attempt.answer" @copy="copy"/>
            <span v-if="pending" role="status" class="generating-pill"><Icon name="refresh" class="spin" :size="13"/>{{ stopping ? t('chat.stopping') : t('chat.generating') }}</span>
          </div>
        </article>
        <div v-if="error" class="notice" :class="{ error: !error.includes('已停止') && !error.includes('Stopped') }" role="alert">
          {{ error }} <template v-if="failed">{{ t('chat.notAddedNotice') }}<button class="link" :disabled="busy" @click="submit(failed.question, failed.regenerate)">{{ t('common.retry') }}</button></template>
        </div>
      </div>
      <div class="composer">
        <slot name="alert"/>
        <p v-if="warning" class="notice error">{{ warning }}</p>
        <p v-if="nearLimit" class="notice">{{ t('chat.nearLimitNotice') }}</p>
        <div v-if="turns.length && !pending && !busy" class="quick-followups" role="group" :aria-label="t('chat.quickFollowupsLabel')">
          <button
            v-for="item in quickFollowups"
            :key="item.id"
            type="button"
            class="followup-chip"
            @click="submit(item.prompt)"
          >
            {{ item.label }}
          </button>
        </div>
        <div class="row stats">
          <button class="link stats-btn" @click="openDialog(details)" :title="t('chat.tokenStatsTitle')">
            <Icon name="signal" :size="14"/>{{ tokens == null && pending ? t('chat.calculating') : t('chat.thisTurn', { tokens: fmt(tokens) }) }} · {{ t('chat.totalUsage', { prefix: counts.unknown ? '≥ ' : '', total: fmt(counts.total) }) }} <Icon name="help" :size="13"/>
          </button>
          <button v-if="report" class="link stats-btn" :title="report" @click="showReport"><Icon name="folder" :size="14"/>{{ t('chat.reportDir') }}</button>
        </div>
        <div class="compose-box">
          <textarea ref="editor" v-model="prompt" rows="2" maxlength="4000" :placeholder="t('chat.followupPlaceholder')" :aria-label="t('chat.followupAria')" @keydown="keydown"></textarea>
          <div class="row compose-footer">
            <span class="hint">{{ t('chat.enterHint') }}</span>
            <button v-if="pending" class="secondary stop" :disabled="stopping" @click="cancel"><Icon name="stop" :size="14"/>{{ t('chat.stopGenerating') }}</button>
            <button v-else class="primary" :disabled="busy || !prompt.trim()" @click="submit(prompt)"><Icon name="arrow" :size="15"/>{{ t('chat.send') }}</button>
          </div>
        </div>
        <p class="privacy"><slot name="privacy"/></p>
      </div>
    </section>
    <div v-if="notice" class="toast" role="status">{{ notice }}</div>
    <dialog ref="details" tabindex="-1" :aria-label="t('chat.usageTitle')">
      <h2>{{ t('chat.usageTitle') }}</h2>
      <p>{{ t('chat.usageContext', { tokens: fmt(tokens), limit: fmt(session.provider.context_tokens) }) }}</p>
      <progress v-if="tokens != null" :max="session.provider.context_tokens" :value="tokens"/>
      <p>{{ t('chat.usageBreakdown', { input: fmt(latest?.input), output: fmt(latest?.output) }) }}<br>{{ t('chat.usageCached', { cached: fmt(latest?.cached) }) }}</p>
      <p>{{ t('chat.usageFooter', { prefix: counts.unknown ? t('chat.atLeast') : '', total: fmt(counts.total) }) }}</p>
      <div class="buttons"><button class="secondary" @click="details.close()">{{ t('common.close') }}</button></div>
    </dialog>
    <dialog ref="confirmClear" tabindex="-1">
      <h2>{{ t('chat.clearDialogTitle') }}</h2>
      <p>{{ t('chat.clearDialogDesc') }}</p>
      <div class="buttons"><button class="secondary" @click="confirmClear.close()">{{ t('common.cancel') }}</button><button class="primary" @click="confirmClear.close(); emit('clear')">{{ t('chat.confirmClear') }}</button></div>
    </dialog>
  </section>
</template>

<style scoped>
.chat-workspace { display:flex; flex-direction:column; height:calc(100vh - 62px); min-height:500px; gap:12px; }
.chat-topbar { display:flex; align-items:center; justify-content:space-between; gap:12px; flex-wrap:wrap; margin-bottom:0; }
.compact-btn { height:32px; padding:0 12px; font-size:13px; }
.back svg { transform:rotate(180deg); }
.actions { display:flex; align-items:center; gap:14px; flex-wrap:wrap; }
.conversation { display:flex; flex-direction:column; flex:1; min-height:0; overflow:hidden; }
.summary { border-bottom:1px solid var(--line); padding:14px 22px; gap:14px; flex-wrap:wrap; align-items:center; }
.subject { display:flex; flex-direction:column; gap:6px; min-width:0; }
h1 { font-size:17px; margin:0; }
.meta-pills { display:flex; align-items:center; gap:6px; flex-wrap:wrap; }
.meta-pill {
  display:inline-flex;
  align-items:center;
  gap:4px;
  padding:2px 8px;
  border-radius:999px;
  font-size:11.5px;
  font-weight:500;
  line-height:1.5;
}
.meta-pill.model { background:var(--surface-subtle); color:var(--ink-secondary); border:1px solid var(--line); }
.meta-pill.ok { background:var(--success-bg); color:var(--success); }
.meta-pill.danger { background:var(--incident-bg); color:var(--incident-ink); }
.thread { flex:1; min-height:0; overflow:auto; padding:20px 24px; }
.turn + .turn { margin-top:22px; padding-top:22px; border-top:1px solid var(--line-soft); }
.question {
  max-width:82%;
  margin:0 0 18px auto;
  width:fit-content;
  padding:10px 15px;
  color:var(--bubble-ink);
  background:var(--bubble-bg);
  border:1px solid var(--line);
  border-radius:14px 14px 4px 14px;
  white-space:pre-wrap;
  overflow-wrap:anywhere;
  line-height:1.65;
}
.assistant-head { display:flex; align-items:center; gap:8px; margin-bottom:10px; }
.assistant-avatar {
  display:inline-flex;
  align-items:center;
  justify-content:center;
  width:24px;
  height:24px;
  border-radius:7px;
  background:var(--model-symbol-bg);
  color:var(--model-symbol-ink);
  border:1px solid var(--line);
  flex:none;
}
.assistant-head strong { font-size:13px; color:var(--ink-strong); font-weight:600; }
.assistant-model { font-size:12px; color:var(--muted); font-family:var(--font-mono); }
.assistant-body { padding-left:32px; }
.tools { display:flex; align-items:center; justify-content:space-between; gap:12px; flex-wrap:wrap; margin-top:12px; }
.tools-left { display:flex; align-items:center; gap:6px; }
.tool-btn {
  display:inline-flex;
  align-items:center;
  gap:5px;
  height:26px;
  padding:0 9px;
  border-radius:7px;
  border:1px solid transparent;
  background:transparent;
  color:var(--muted);
  font-size:12px;
  font-weight:500;
  box-shadow:none;
  cursor:pointer;
}
.tool-btn:hover:not(:disabled) { background:var(--soft); color:var(--ink-strong); }
.usage-tag { font-size:11.5px; color:var(--muted-2); font-variant-numeric:tabular-nums; }
.generating-pill {
  display:inline-flex;
  align-items:center;
  gap:6px;
  margin-top:10px;
  padding:4px 10px;
  border-radius:999px;
  background:var(--surface-subtle);
  border:1px solid var(--line);
  font-size:12px;
  color:var(--ink-secondary);
}
.composer { padding:10px 18px 12px; border-top:1px solid var(--line); background:var(--surface-soft); }
.quick-followups { display:flex; align-items:center; gap:7px; flex-wrap:wrap; margin-bottom:9px; }
.followup-chip {
  height:27px;
  padding:0 11px;
  border-radius:999px;
  border:1px solid var(--btn-border);
  background:var(--surface);
  color:var(--ink-secondary);
  font-size:12px;
  font-weight:500;
  box-shadow:none;
  cursor:pointer;
  transition:background-color .14s ease, border-color .14s ease, color .14s ease;
}
.followup-chip:hover { background:var(--btn-hover-bg); border-color:var(--btn-hover-border); color:var(--ink-strong); }
.stats { margin-bottom:6px; }
.stats-btn { font-size:12px; color:var(--muted); font-variant-numeric:tabular-nums; }
.compose-box { padding:10px 12px; border:1px solid var(--compose-border); background:var(--input-bg); border-radius:12px; transition:border-color .14s ease, box-shadow .14s ease; }
.compose-box:focus-within { border-color:var(--compose-focus); box-shadow:0 0 0 3px var(--focus-shadow); }
.compose-footer { margin-top:6px; align-items:center; }
.compose-box button { height:32px; padding:0 14px; font-size:13px; }
.stop { color:var(--error-ink); }
textarea { width:100%; font:inherit; color:inherit; background:transparent; line-height:1.55; resize:none; border:none; outline:none; padding:0; }
.privacy { font-size:11.5px; color:var(--muted-2); margin-top:7px; }
.toast { position:fixed; z-index:2; top:20px; left:50%; transform:translateX(-50%); border-radius:10px; padding:10px 20px; background:var(--toast-bg); color:var(--toast-ink); overflow-wrap:anywhere; }
progress { width:100%; accent-color:var(--accent); }
@media(max-height:735px) {
  .chat-workspace { height:calc(100vh - 44px); }
  .summary { padding:10px 16px; }
  .thread { padding:15px 18px; }
}
@media(max-width:600px) {
  .assistant-body { padding-left:0; }
}
</style>
