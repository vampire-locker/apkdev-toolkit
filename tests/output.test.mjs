import { test } from 'node:test'
import assert from 'node:assert/strict'
import { actions, outputFor } from '../src/actions.js'

const output = (id, input) => outputFor(actions.find(a => a.id === id), input)

test('align and sign replace previous APK states while retaining the project name', () => {
  const root = '/tmp/渠道-signed/demo-decoded'
  assert.equal(output('build', root), root + '-unsigned.apk')
  assert.equal(output('sign', root + '-unsigned.apk'), root + '-signed.apk')
  assert.equal(output('align', root + '-unsigned.apk'), root + '-aligned.apk')
  assert.equal(output('sign', root + '-aligned.apk'), root + '-signed.apk')
  assert.equal(output('sign', root + '-unsigned-aligned.APK'), root + '-signed.apk')
  assert.equal(output('align', root + '-signed.apk'), root + '-aligned.apk')
  assert.equal(output('sign', 'C:\\x-aligned\\my-signed-game-v1.0.APK'), 'C:\\x-aligned\\my-signed-game-v1.0-signed.apk')
})

test('the two merge workflows suggest the same folder and repeated operations avoid their input', () => {
  assert.equal(output('decode', '/work/game.apk'), '/work/game-decoded')
  assert.equal(output('decode', '/work/game-decoded-signed.apk'), '/work/game-decoded')
  assert.equal(output('merge', '/work/game-decoded/'), '/work/game-merged')
  assert.equal(output('decode-merge', '/work/game-signed.apk'), '/work/game-merged')
  assert.equal(output('merge', 'game-merged'), 'game-merged-2')
  assert.equal(output('sign', 'game-signed.apk'), 'game-signed-2.apk')
  assert.equal(output('sign', 'game-signed-2.apk'), 'game-signed-3.apk')
  assert.equal(output('merge', 'game-decoded-2'), 'game-merged-2')
  assert.equal(output('sign', 'game-aligned-2.apk'), 'game-signed-2.apk')
  assert.equal(output('align', 'game-aligned.apk'), 'game-aligned-2.apk')
  assert.equal(output('release', 'game-release'), 'game-release.apk')
  assert.equal(output('verify', 'game.apk'), '')
  assert.equal(output('sign', ''), '')
})
