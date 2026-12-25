import { ref, computed } from 'vue'
import { Channel, invoke } from '@tauri-apps/api/core'

// Only committed replies become history. A cancelled replacement leaves its
// predecessor intact, while both successful attempts count toward usage.
export function useChat(send, stop, saved = {}) {
  const turns = ref(saved.turns || [])
  const pending = ref(null)
  const failed = ref(null)
  const stopping = ref(false)
  const counts = ref(saved.counts || { total: 0, unknown: false })
  const latest = computed(() => turns.value.at(-1)?.usage)
  const error = ref('')
  const report = ref(saved.report || '')
  const warning = ref('')

  async function ask(question, regenerate = false) {
    if (pending.value || !question.trim()) return
    failed.value = null
    error.value = ''
    pending.value = { question: question.trim(), answer: '', regenerate }
    const current = pending.value
    try {
      const result = await send(current.question, regenerate, delta => {
        if (pending.value !== current || stopping.value) return
        if (typeof delta === 'string') current.answer += delta
        else if (delta?.question) current.question = delta.question
      })
      if (result.usage) counts.value.total += result.usage.input + result.usage.output
      else counts.value.unknown = true
      if (regenerate) turns.value.pop()
      turns.value.push({ question: result.question ?? current.question, answer: result.answer, usage: result.usage })
      report.value = result.report || ''
      warning.value = result.warning || ''
    } catch (e) {
      failed.value = current
      error.value = String(e)
    } finally {
      pending.value = null
      stopping.value = false
    }
  }

  async function cancel() {
    if (!pending.value || stopping.value) return
    stopping.value = true
    try { await stop() }
    catch (e) { stopping.value = false; error.value = String(e) }
  }

  return { turns, pending, failed, error, report, warning, counts, latest, stopping, ask, cancel }
}

export function logChat(id, saved) {
  return useChat((question, regenerate, onText) => {
    const onDelta = new Channel()
    onDelta.onmessage = onText
    return invoke('analyze_log', { id, question, regenerate, onDelta })
  }, () => invoke('stop_generation'), saved)
}
