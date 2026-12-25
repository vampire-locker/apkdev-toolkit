import { test } from 'node:test'
import assert from 'node:assert/strict'
import { apkInfo, signingInfo } from '../src/resultFields.js'

test('APK info keeps versions separate and provides individual permissions', () => {
  const metadata = apkInfo({ bytes: 1048576, badging: [
    "package: name='com.test.game' versionCode='00321' versionName='1.0 beta' compileSdkVersion='35'",
    "sdkVersion:'23'", "targetSdkVersion:'34'", "application-label:'Joe\\'s 游戏'",
    "native-code: 'armeabi-v7a' 'arm64-v8a'",
    "launchable-activity: name='com.test.Main' label='Game' icon=''",
    "uses-permission: name='android.permission.INTERNET'",
    "uses-permission: name='android.permission.INTERNET'",
    "uses-permission-sdk-23: name='android.permission.CAMERA' maxSdkVersion='31'",
  ] }, 'C:\\游戏 包.apk')
  const fields = Object.fromEntries(metadata.rows)
  assert.equal(fields['应用名称'], "Joe's 游戏")
  assert.equal(fields['包名'], 'com.test.game')
  assert.equal(fields['版本号'], '00321')
  assert.equal(fields['版本名称'], '1.0 beta')
  assert.equal(fields['最低 SDK'], '23')
  assert.equal(fields['目标 SDK'], '34')
  assert.equal(fields['编译 SDK'], '35')
  assert.equal(fields['启动 Activity'], 'com.test.Main')
  assert.equal(fields['支持的 ABI'], 'armeabi-v7a, arm64-v8a')
  assert.equal(fields['文件路径'], 'C:\\游戏 包.apk')
  assert.deepEqual(metadata.permissions, ['android.permission.INTERNET', 'android.permission.CAMERA'])
})

test('uses available label and omits absent fields', () => {
  const { rows } = apkInfo({bytes: 10, badging: [
    "application: label='' icon=''", "application-label-zh-CN:'中文名称'",
  ]}, '/app.apk')
  assert.deepEqual(rows, [['应用名称', '中文名称'], ['文件大小', '10 B'], ['文件路径', '/app.apk']])
})

test('signature scheme, certificate and public key digests are kept distinct for each signer', () => {
  const { rows, passed } = signingInfo({output:'/signed.apk',alias:'release',signature:{status:'passed', details:[
    'Verified using v1 scheme (JAR signing): false',
    'Verified using v2 scheme (APK Signature Scheme v2): true',
    'Verified using v3.1 scheme (APK Signature Scheme v3.1): true',
    'Signer #1 certificate DN: CN=Test: demo, OU=QA',
    'Signer #1 certificate SHA-256 digest: abcdef',
    'Signer #1 public key SHA-256 digest: 123456',
    'Signer #2 certificate SHA-256 digest: fedcba',
    'Signer #2 key algorithm: RSA',
  ]}})
  assert.equal(passed,true)
  const values=Object.fromEntries(rows)
  assert.equal(values['签名方案'],'v2, v3.1')
  assert.equal(values['#1 证书 DN'],'CN=Test: demo, OU=QA')
  assert.equal(values['#1 证书 SHA-256'],'abcdef')
  assert.equal(values['#1 公钥 SHA-256'],'123456')
  assert.equal(values['#2 证书 SHA-256'],'fedcba')
  assert.equal(values['#2 密钥算法'],'RSA')
})

test('failed checks do not present unverified certificate data as trusted', () => {
  const info=signingInfo({output:'game.apk',alias:'local',signature:{status:'invalid',message:'签名无效',details:['Signer #1 certificate DN: CN=unexpected']}})
  assert.equal(info.passed,false)
  assert.equal(info.warning,'签名无效')
  assert.deepEqual(info.rows,[['输出文件','game.apk'],['密钥别名','local']])
})
