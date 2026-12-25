import test from 'node:test'
import assert from 'node:assert/strict'
import { useChat } from '../src/chat.js'
import { blocks, inline } from '../src/markdown.js'

test('streaming ignores late chunks and duplicate submissions, only successful attempts are counted', async () => {
  const requests = []
  const chat = useChat((question, regenerate, delta) => new Promise((resolve,reject) => {
    requests.push({question, regenerate, delta, resolve, reject})
  }), () => requests.at(-1).reject('已停止生成。'))
  const answer = text => ({ answer:text, usage:{ input:100, output:10, cached:23 }, report:'game-analysis.md' })
  const first = chat.ask('  why? ')
  requests[0].delta('partial')
  assert.equal(chat.pending.value.answer,'partial')
  assert.equal(requests[0].question,'why?')
  await chat.ask('duplicate')
  assert.equal(requests.length,1)
  requests[0].resolve(answer('first'))
  await first
  const next = chat.ask('follow-up')
  requests[0].delta('late')
  assert.equal(chat.pending.value.answer,'')
  requests[1].delta('incomplete')
  await chat.cancel()
  await next
  assert.equal(chat.failed.value.answer,'incomplete')
  assert.equal(chat.turns.value.length,1)
  assert.equal(chat.report.value,'game-analysis.md')
  const retry = chat.ask('follow-up')
  requests.at(-1).resolve(answer('second'))
  await retry
  const replace = chat.ask('follow-up',true)
  assert.equal(requests.at(-1).regenerate,true)
  requests.at(-1).reject('offline')
  await replace
  assert.equal(chat.turns.value[1].answer,'second')
  const again = chat.ask('follow-up',true)
  requests.at(-1).resolve(answer('replacement'))
  await again
  assert.deepEqual(chat.turns.value.map(t=>t.answer),['first','replacement'])
  assert.equal(chat.latest.value.cached,23)
  assert.equal(chat.counts.value.total,330)
  assert.equal(chat.error.value,'')
})

test('missing usage is not presented as a measured zero', async () => {
  const chat = useChat(async () => ({answer:'done', usage:null, warning:'write failed'}))
  await chat.ask('one')
  assert.equal(chat.counts.value.unknown,true)
  assert.equal(chat.latest.value,null)
  assert.equal(chat.warning.value,'write failed')
})

test('Markdown treats markup and links as text and preserves code during streaming', () => {
  const text = '# 原因\n\n**异常** <img src=x>\n- a\n- b\n\n|A|B|\n|--|--|\n|1|2|\n\n~~~js\n  if (a < b)\nfoo()'
  const parts = blocks(text)
  assert.deepEqual(parts.map(p=>p.tag), ['h3','p','ul','table','pre'])
  assert.deepEqual(inline(parts[1].text),[{tag:'strong',text:'异常'},{tag:'span',text:' <img src=x>'}])
  assert.equal(parts[4].text,'  if (a < b)\nfoo()')
  assert.deepEqual(blocks(text+'\n~~~'),parts)
  assert.equal(inline('[open](javascript:alert(1))')[0].tag,'span')
})

test('opening history is local, restores usage, and uses the redacted question returned by the backend', async () => {
  let calls = 0
  const chat = useChat(async (question, regenerate, emit) => {
    calls++
    emit({ question: 'uid=[用户_2]' })
    assert.equal(chat.pending.value.question,'uid=[用户_2]')
    emit('回答')
    return { question: 'uid=[用户_2]', answer: '回答', usage:{ input:52, output:8, cached:40 } }
  }, () => {}, {
    turns:[{question:'旧问题',answer:'旧回答',usage:{input:30,output:20,cached:10}}],
    counts:{total:120,unknown:false},report:'saved.md'
  })
  assert.equal(calls,0)
  assert.equal(chat.report.value,'saved.md')
  assert.equal(chat.latest.value.cached,10)
  await chat.ask('uid=Bob')
  assert.equal(calls,1)
  assert.equal(chat.counts.value.total,180)
  assert.deepEqual(chat.turns.value.map(turn=>turn.question),['旧问题','uid=[用户_2]'])
})
