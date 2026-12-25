import test from 'node:test'
import assert from 'node:assert/strict'
import { verificationAdvice, signingDescription, capabilityLabel } from '../src/alignment.js'

function advice(alignment, signature, canAutoAlign) {
  return verificationAdvice({ alignment: { status: alignment }, signature: { status: signature }, canAutoAlign })
}

test('verification recommends at most one action based on both checks and signer defaults', () => {
  const cases = [
    ['misaligned', 'unsigned', true, 'sign', '前往签名'],
    ['misaligned', 'unsigned', false, 'align', '前往对齐'],
    ['misaligned', 'passed', true, 'sign', '前往重新签名'],
    ['misaligned', 'passed', false, 'align', '前往对齐'],
    ['passed', 'unsigned', true, 'sign', '前往签名'],
    ['passed', 'unsigned', false, 'sign', '前往签名'],
    ['passed', 'passed', true, undefined, undefined],
    ['passed', 'passed', false, undefined, undefined],
  ]
  for (const [alignment, signature, auto, primary, label] of cases) {
    const result = advice(alignment, signature, auto)
    assert.equal(result.primary, primary)
    assert.equal(result.label, label)
    assert.ok(!('alternative' in result))
    if (alignment === 'misaligned' && signature === 'passed') assert.match(result.text, /原签名证书/)
  }
})

test('unknown capability falls back to alignment, invalid or incomplete checks have no shortcut', () => {
  for (const signature of ['unsigned', 'passed']) {
    for (const auto of [undefined, null]) assert.equal(advice('misaligned', signature, auto).primary, 'align')
  }
  for (const alignment of ['misaligned', 'passed']) {
    assert.equal(advice(alignment, 'invalid', true).primary, undefined)
    for (const signature of ['error', 'unavailable']) assert.equal(advice(alignment, signature, false), null)
  }
  assert.equal(advice('unavailable', 'unsigned', true), null)
  assert.equal(advice('error', 'error', false), null)
})

test('signature page needs confirmed defaults for both alignment sizes', () => {
  assert.match(signingDescription({ resources: true, native16k: true }), /4 字节.*16 KB/)
  for (const info of [{ resources: true, native16k: false }, { native16k: true }, {}, undefined]) {
    assert.match(signingDescription(info), /建议先对齐/)
  }
  assert.match(signingDescription(null), /未检测到可用/)
  assert.equal(capabilityLabel(null), '未确认')
  assert.equal(capabilityLabel(false), '未默认启用')
  assert.equal(capabilityLabel(true), '支持')
})

test('verification highlights 16 KB ELF misalignment even when ZIP alignment and signature pass', () => {
  const zh = verificationAdvice({
    alignment: { status: 'passed' },
    nativeElf: { status: 'misaligned' },
    signature: { status: 'passed' },
    canAutoAlign: false,
  })
  assert.equal(zh.primary, undefined)
  assert.match(zh.text, /16 KB/)
  assert.match(zh.text, /NDK/)

  const en = verificationAdvice(
    {
      alignment: { status: 'passed' },
      nativeElf: { status: 'misaligned' },
      signature: { status: 'passed' },
      canAutoAlign: false,
    },
    'en',
  )
  assert.match(en.text, /16 KB/)
  assert.match(en.text, /NDK/)
})
