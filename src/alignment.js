// Only offer a next step when both checks have a definitive result.
export function verificationAdvice({ alignment, signature, nativeElf, canAutoAlign }, locale = 'zh-CN') {
  const en = locale === 'en'
  if (signature.status === 'invalid') {
    return {
      text: en
        ? 'Check the APK source and signature details to confirm the file was not modified after signing.'
        : '请核对 APK 来源和签名详情，确认文件是否在签名后被修改。',
    }
  }
  const signed = signature.status === 'passed'
  if (!signed && signature.status !== 'unsigned') return null
  if (alignment.status === 'passed') {
    if (signed) {
      if (nativeElf?.status === 'misaligned') {
        return {
          text: en
            ? 'ZIP alignment and signature passed, but some 64-bit native .so libraries have ELF LOAD segments not aligned to 16 KB. Rebuild those .so libraries with 16 KB page-size NDK settings (zipalign alone cannot fix ELF segments).'
            : 'ZIP 对齐和签名已通过，但检测到 64 位原生库的 ELF 段未按 16 KB 对齐。需使用支持 16 KB 页面大小的 NDK 重新编译对应 .so（仅 zipalign 无法修复）。',
        }
      }
      if (nativeElf?.status === 'error') {
        return {
          text: en
            ? 'ZIP alignment and signature passed, but 16 KB ELF inspection could not finish for some native libraries. Expand the details above to see why.'
            : 'ZIP 对齐和签名已通过，但部分原生库的 16 KB ELF 检查未完成，请展开上方详情查看原因。',
        }
      }
      return { text: en ? 'ZIP alignment, 16 KB native ELF check, and APK signature all passed.' : 'APK 对齐和签名均已通过。' }
    }
    return {
      text: en
        ? 'Alignment already meets requirements. You can sign directly and re-verify afterward.'
        : '已满足对齐要求，可直接签名。签名后建议再次验证。',
      primary: 'sign',
      label: en ? 'Go to Sign' : '前往签名',
    }
  }
  if (alignment.status !== 'misaligned') return null
  if (canAutoAlign === true) {
    return signed
      ? {
          text: en
            ? 'Re-signing replaces the existing signature and auto-aligns entries. Use the original signing certificate if updating an installed app.'
            : '重新签名会替换现有签名并自动对齐资源。如需覆盖安装，请使用原签名证书。',
          primary: 'sign',
          label: en ? 'Go to Re-sign' : '前往重新签名',
        }
      : {
          text: en
            ? 'Your signer auto-aligns entries, so you can sign directly and re-verify afterward.'
            : '当前签名工具会自动对齐资源，可直接签名。签名后建议再次验证。',
          primary: 'sign',
          label: en ? 'Go to Sign' : '前往签名',
        }
  }
  return {
    text: signed
      ? (en
          ? 'Re-aligning may invalidate the existing signature. Re-sign with the original certificate afterward.'
          : '重新对齐可能使现有签名失效。对齐后请使用原签名证书重新签名。')
      : (en
          ? 'Auto-alignment could not be confirmed for all entry types. Align first, then sign.'
          : '未确认签名工具能自动完成全部对齐，建议先对齐，再签名。'),
    primary: 'align',
    label: en ? 'Go to Align' : '前往对齐',
  }
}

export function signingDescription(info, locale = 'zh-CN') {
  const en = locale === 'en'
  if (info === null) {
    return en
      ? 'No usable apksigner found. Check Java and Android Build-Tools in Environment.'
      : '未检测到可用的 apksigner，请在「运行环境」检查 Java 和 Android Build-Tools。'
  }
  if (info?.resources === true && info.native16k === true) {
    return en
      ? 'Auto-aligns uncompressed entries while signing (4-byte for resources, 16 KB for .so libraries).'
      : '签名时自动对齐未压缩资源，普通条目按 4 字节对齐，.so 按 16 KB 对齐。'
  }
  return en
    ? 'Full auto-alignment could not be confirmed. Already-aligned APKs can be signed directly; otherwise align first.'
    : '未确认签名工具能自动完成全部对齐。已对齐的 APK 可直接签名，未对齐时建议先对齐。'
}

export function capabilityLabel(enabled, locale = 'zh-CN') {
  const en = locale === 'en'
  if (enabled === true) return en ? 'Supported' : '支持'
  if (enabled === false) return en ? 'Not default' : '未默认启用'
  return en ? 'Unconfirmed' : '未确认'
}
