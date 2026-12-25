import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  selectedDevice,
  timestamp,
  saveChoice,
  savedModels,
  saveModels,
  configuredModels,
  normalizeEndpoint,
  endpointAccount,
  isLocalRow,
  resolveModelRow,
  estimateTokens,
} from '../src/models.js'
import { packageFromBadging } from '../src/resultFields.js'

test('selects one online device, but never guesses between multiple devices', () => {
  const offline = { serial: 'old', status: 'offline' }
  const a = { serial: 'a', status: 'device' }
  const b = { serial: 'b', status: 'device' }
  assert.equal(selectedDevice([offline], 'old'), '')
  assert.equal(selectedDevice([offline, a], ''), 'a')
  assert.equal(selectedDevice([a,b], ''), '')
  assert.equal(selectedDevice([a,b], 'b'), 'b')
  assert.equal(selectedDevice([a,b], 'old'), '')
})

test('log timestamps use local calendar fields, with zeros and no Windows path separators', () => {
  assert.equal(timestamp(new Date(2026, 0, 8, 9, 5, 3)), '20260108_090503')
})

test('capture uses the exact Android package even when the application label is absent', () => {
  assert.equal(packageFromBadging(["package: name='com.example.game' versionCode='1'"]), 'com.example.game')
  assert.equal(packageFromBadging(["application-label:'Not a package'"]), '')
})

test('only service id and model go to web storage', t => {
  const old = Object.getOwnPropertyDescriptor(globalThis,'localStorage')
  let saved
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{setItem:(_,value)=>{saved=value}}})
  t.after(()=>{if(old)Object.defineProperty(globalThis,'localStorage',old);else delete globalThis.localStorage})
  saveChoice('deepseek','deepseek-flash')
  assert.deepEqual(JSON.parse(saved),{id:'deepseek',model:'deepseek-flash'})
})

test('old model preference is preserved and only valid, unique configured models are listed', () => {
  const providers = [{ id:'deepseek', models:['deepseek-flash','deepseek-v4-pro'] }]
  const pro = {id:'deepseek', model:'deepseek-v4-pro'}
  const flash = {id:'deepseek', model:'deepseek-flash'}
  const read = data => savedModels(providers, { getItem:()=>JSON.stringify(data) })
  assert.deepEqual(read(pro),[pro])
  const both = read({...pro, others:[null, flash, pro, {id:'unknown', model:'deepseek-flash'}, {id:'deepseek',model:'retired'}]})
  assert.deepEqual(both,[pro,flash])
  assert.deepEqual(configuredModels(providers, both, ['deepseek']),both)
  assert.deepEqual(configuredModels(providers, both, []),[])
  assert.deepEqual(configuredModels(providers, [], ['deepseek']),[flash])
  assert.deepEqual(savedModels(providers, {getItem:()=>'{'}),[])
})

test('default model and other model names persist without storing keys, and the last deletion clears the preference', t => {
  const old = Object.getOwnPropertyDescriptor(globalThis,'localStorage')
  const storage = new Map()
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{
    setItem:(key,value)=>storage.set(key,value),
    removeItem:key=>storage.delete(key),
  }})
  t.after(()=>{if(old)Object.defineProperty(globalThis,'localStorage',old);else delete globalThis.localStorage})
  const flash = {id:'deepseek',model:'deepseek-flash'}
  const pro = {id:'deepseek',model:'deepseek-v4-pro'}
  saveModels([{...flash,key:'sensitive'}, {...pro,apiKey:'sensitive'}])
  assert.deepEqual(JSON.parse(storage.get('apkdev.analysis.v1')), {...flash,others:[pro]})
  saveModels([pro,flash])
  assert.deepEqual(JSON.parse(storage.get('apkdev.analysis.v1')), {...pro,others:[flash]})
  saveModels([])
  assert.equal(storage.size,0)
})

test('custom OpenAI-compatible endpoints normalize URLs, isolate accounts per origin, and allow local models without keys', () => {
  const remote = normalizeEndpoint('https://api.example.com/v1/')
  assert.equal(remote.endpoint, 'https://api.example.com/v1/chat/completions')
  assert.equal(remote.origin, 'https://api.example.com')
  assert.equal(remote.isLocal, false)

  assert.equal(normalizeEndpoint('http://api.example.com/v1'), null)
  assert.equal(normalizeEndpoint('https://user:pass@api.example.com/v1'), null)

  const local = normalizeEndpoint('http://127.0.0.1:11434')
  assert.equal(local.endpoint, 'http://127.0.0.1:11434/v1/chat/completions')
  assert.equal(local.isLocal, true)

  const providers = [
    { id: 'ollama', label: 'Ollama', models: ['qwen2.5-coder:7b'], endpoint: 'http://127.0.0.1:11434/v1/chat/completions', customEndpoint: true, allowCustomModel: true },
    { id: 'custom', label: 'Custom', models: [], endpoint: '', customEndpoint: true, allowCustomModel: true },
  ]
  const rowA = { id: 'custom', model: 'm1', endpoint: 'https://a.example.com/v1/chat/completions' }
  const rowB = { id: 'custom', model: 'm1', endpoint: 'https://b.example.com/v1/chat/completions' }
  const rowLocal = { id: 'ollama', model: 'qwen2.5-coder:7b', endpoint: 'http://127.0.0.1:11434/v1/chat/completions' }

  assert.notEqual(endpointAccount(rowA, providers[1]), endpointAccount(rowB, providers[1]))
  assert.equal(isLocalRow(rowLocal, providers[0]), true)

  const active = configuredModels(providers, [rowA, rowB, rowLocal], ['endpoint:https://a.example.com'])
  assert.deepEqual(active, [rowA, rowLocal])

  const resolvedLocal = resolveModelRow(rowLocal, providers)
  assert.equal(resolvedLocal.isLocal, true)
  assert.equal(resolvedLocal.label, 'Ollama (Local)')
  assert.equal(resolvedLocal.provider.endpoint, 'http://127.0.0.1:11434/v1/chat/completions')

  assert.equal(estimateTokens(''), 0)
  assert.equal(estimateTokens('abcd1234'), 2)
  assert.equal(estimateTokens('排查闪退'), 4)
})
