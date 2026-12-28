import { basename } from './actions.js'
import { formatBytes, formatSignedBytes } from './apkBrowse.js'

export function filterDiffEntries(entries, { status = 'all', category = 'all', query = '' } = {}) {
  const q = query.trim().toLowerCase()
  return entries.filter(item => {
    if (status !== 'all' && item.status !== status) return false
    if (category !== 'all' && item.category !== category) return false
    if (q && !item.path.toLowerCase().includes(q)) return false
    return true
  })
}

const CAT_LABELS_ZH = {
  dex: 'DEX',
  lib: '原生库 (.so)',
  res: '资源 (res)',
  assets: 'Assets',
  meta: '清单与签名',
  other: '其他',
}

const CAT_LABELS_EN = {
  dex: 'DEX',
  lib: 'Native Libs (.so)',
  res: 'Resources',
  assets: 'Assets',
  meta: 'Manifest & Meta',
  other: 'Other',
}

export function buildDiffMarkdown(diff, locale = 'zh-CN', aiTurns = []) {
  const en = locale === 'en'
  const cats = en ? CAT_LABELS_EN : CAT_LABELS_ZH
  const baseName = basename(diff.basePath)
  const targetName = basename(diff.targetPath)
  const lines = []

  lines.push(en ? `# APK Diff Report` : `# APK 差异对比报告`)
  lines.push('')
  lines.push(en ? `- **Base APK**: \`${baseName}\` (${formatBytes(diff.baseFileSize)})` : `- **旧版 APK**：\`${baseName}\`（${formatBytes(diff.baseFileSize)}）`)
  lines.push(en ? `- **Target APK**: \`${targetName}\` (${formatBytes(diff.targetFileSize)})` : `- **新版 APK**：\`${targetName}\`（${formatBytes(diff.targetFileSize)}）`)
  lines.push(en ? `- **Archive Size Delta**: **${formatSignedBytes(diff.fileSizeDelta)}**` : `- **安装包体积变化**：**${formatSignedBytes(diff.fileSizeDelta)}**`)
  lines.push(en
    ? `- **File Changes**: +${diff.addedCount} added, -${diff.removedCount} removed, ~${diff.modifiedCount} modified (${diff.unchangedCount} unchanged)`
    : `- **文件变更**：新增 +${diff.addedCount}，删除 -${diff.removedCount}，修改 ~${diff.modifiedCount}（未变 ${diff.unchangedCount}）`)
  lines.push('')

  if (diff.metadata?.aaptAvailable) {
    const b = diff.metadata.base
    const t = diff.metadata.target
    lines.push(en ? `## Metadata & Permissions` : `## 元数据与权限变化`)
    lines.push('')
    lines.push(en ? `| Field | Base | Target |` : `| 字段 | 旧版 | 新版 |`)
    lines.push(`| --- | --- | --- |`)
    const pairs = [
      [en ? 'Package' : '包名', b.packageName, t.packageName],
      [en ? 'Version Name' : '版本名称', b.versionName, t.versionName],
      [en ? 'Version Code' : '版本号', b.versionCode, t.versionCode],
      [en ? 'Min SDK' : '最低 SDK', b.minSdk, t.minSdk],
      [en ? 'Target SDK' : '目标 SDK', b.targetSdk, t.targetSdk],
      [en ? 'ABIs' : '支持架构', (b.abis || []).join(', '), (t.abis || []).join(', ')],
    ]
    for (const [label, bv, tv] of pairs) {
      if (bv || tv) lines.push(`| ${label} | ${bv || '-'} | ${tv || '-'} |`)
    }
    lines.push('')
    if (diff.metadata.permissionsAdded?.length) {
      lines.push(en ? `**Added Permissions (${diff.metadata.permissionsAdded.length})**` : `**新增权限（${diff.metadata.permissionsAdded.length}）**`)
      for (const p of diff.metadata.permissionsAdded) lines.push(`- \`+ ${p}\``)
      lines.push('')
    }
    if (diff.metadata.permissionsRemoved?.length) {
      lines.push(en ? `**Removed Permissions (${diff.metadata.permissionsRemoved.length})**` : `**移除权限（${diff.metadata.permissionsRemoved.length}）**`)
      for (const p of diff.metadata.permissionsRemoved) lines.push(`- \`- ${p}\``)
      lines.push('')
    }
  }

  if (diff.signature?.apksignerAvailable) {
    lines.push(en ? `## Signature & Certificate` : `## 签名与证书`)
    lines.push('')
    lines.push(
      diff.signature.certChanged
        ? (en ? `> **Warning**: Signing certificate or status changed between APKs.` : `> **注意**：两个 APK 的签名证书或签名状态不一致，可能无法直接覆盖安装。`)
        : (en ? `Signing certificate matches.` : `签名证书一致。`),
    )
    lines.push('')
    lines.push(en
      ? `- **Base**: ${diff.signature.base.status} (${(diff.signature.base.schemes || []).join(', ') || '-'}) ${(diff.signature.base.certSha256 || []).join(', ')}`
      : `- **旧版**：${diff.signature.base.status}（${(diff.signature.base.schemes || []).join('、') || '-'}） ${(diff.signature.base.certSha256 || []).join('、')}`)
    lines.push(en
      ? `- **Target**: ${diff.signature.target.status} (${(diff.signature.target.schemes || []).join(', ') || '-'}) ${(diff.signature.target.certSha256 || []).join(', ')}`
      : `- **新版**：${diff.signature.target.status}（${(diff.signature.target.schemes || []).join('、') || '-'}） ${(diff.signature.target.certSha256 || []).join('、')}`)
    lines.push('')
  }

  lines.push(en ? `## Size Breakdown by Category` : `## 分类体积变化（压缩后）`)
  lines.push('')
  lines.push(en ? `| Category | Base | Target | Delta |` : `| 分类 | 旧版 | 新版 | 变化 |`)
  lines.push(`| --- | ---: | ---: | ---: |`)
  for (const cat of diff.categories || []) {
    if (!cat.baseCount && !cat.targetCount) continue
    lines.push(`| ${cats[cat.id] || cat.id} | ${formatBytes(cat.baseCompressed)} | ${formatBytes(cat.targetCompressed)} | ${formatSignedBytes(cat.compressedDelta)} |`)
  }
  lines.push('')

  const topEntries = (diff.entries || []).slice(0, 100)
  lines.push(en ? `## File Changes (Top ${topEntries.length} of ${diff.entries.length})` : `## 文件变更明细（按影响排序，共 ${diff.entries.length} 项）`)
  lines.push('')
  if (topEntries.length) {
    lines.push(en ? `| Status | Path | Base | Target | Delta |` : `| 状态 | 路径 | 旧版 | 新版 | 变化 |`)
    lines.push(`| --- | --- | ---: | ---: | ---: |`)
    for (const item of topEntries) {
      lines.push(`| ${item.status} | \`${item.path}\` | ${formatBytes(item.baseCompressed)} | ${formatBytes(item.targetCompressed)} | ${formatSignedBytes(item.compressedDelta)} |`)
    }
    if (diff.entries.length > topEntries.length) {
      lines.push('')
      lines.push(en
        ? `_... and ${diff.entries.length - topEntries.length} more changed files._`
        : `_…… 其余 ${diff.entries.length - topEntries.length} 项变更已省略。_`)
    }
  } else {
    lines.push(en ? `No file differences detected.` : `未检测到包内文件差异。`)
  }

  if (Array.isArray(aiTurns) && aiTurns.length > 0) {
    lines.push('')
    lines.push(en ? `## AI Risk & Attribution Review` : `## AI 变更风险解读`)
    lines.push('')
    for (const turn of aiTurns) {
      if (!turn?.answer?.trim()) continue
      if (turn.question?.trim()) {
        lines.push(`### ${turn.question.trim()}`)
        lines.push('')
      }
      lines.push(turn.answer.trim())
      lines.push('')
    }
  }

  return lines.join('\n') + '\n'
}

export function buildDiffAiContext(diff, locale = 'zh-CN') {
  const en = locale === 'en'
  const cats = en ? CAT_LABELS_EN : CAT_LABELS_ZH
  const baseName = basename(diff.basePath || 'base.apk')
  const targetName = basename(diff.targetPath || 'target.apk')
  const lines = []

  lines.push(en ? `# APK Diff Summary` : `# APK 差异摘要`)
  lines.push(en
    ? `- Base: \`${baseName}\` (${formatBytes(diff.baseFileSize)})`
    : `- 旧版：\`${baseName}\`（${formatBytes(diff.baseFileSize)}）`)
  lines.push(en
    ? `- Target: \`${targetName}\` (${formatBytes(diff.targetFileSize)})`
    : `- 新版：\`${targetName}\`（${formatBytes(diff.targetFileSize)}）`)
  lines.push(en
    ? `- Archive Size Delta: ${formatSignedBytes(diff.fileSizeDelta)}`
    : `- 安装包体积变化：${formatSignedBytes(diff.fileSizeDelta)}`)
  if (typeof diff.uncompressedDelta === 'number') {
    lines.push(en
      ? `- Uncompressed Size Delta: ${formatSignedBytes(diff.uncompressedDelta)}`
      : `- 解压后体积变化：${formatSignedBytes(diff.uncompressedDelta)}`)
  }
  lines.push(en
    ? `- File Changes: +${diff.addedCount} added, -${diff.removedCount} removed, ~${diff.modifiedCount} modified (${diff.unchangedCount} unchanged)`
    : `- 文件变更：+${diff.addedCount} 新增 / -${diff.removedCount} 删除 / ~${diff.modifiedCount} 修改（未变 ${diff.unchangedCount}）`)
  lines.push('')

  if (diff.metadata) {
    const b = diff.metadata.base || {}
    const t = diff.metadata.target || {}
    lines.push(en ? `## Metadata & Permissions` : `## 元数据与权限`)
    if (diff.metadata.aaptAvailable) {
      for (const [label, bv, tv] of [
        [en ? 'Package' : '包名', b.packageName, t.packageName],
        [en ? 'Version' : '版本', `${b.versionName || '-'} (${b.versionCode || '-'})`, `${t.versionName || '-'} (${t.versionCode || '-'})`],
        ['Min/Target SDK', `${b.minSdk || '-'} / ${b.targetSdk || '-'}`, `${t.minSdk || '-'} / ${t.targetSdk || '-'}`],
      ]) {
        lines.push(`- ${label}: ${bv} -> ${tv}`)
      }
    }
    const baseAbis = (b.abis || []).join(', ') || '-'
    const targetAbis = (t.abis || []).join(', ') || '-'
    lines.push(`- ABIs: ${baseAbis} -> ${targetAbis}`)
    if (diff.metadata.abisAdded?.length) {
      lines.push(en ? `- ABIs Added: ${diff.metadata.abisAdded.join(', ')}` : `- 新增 ABI：${diff.metadata.abisAdded.join(', ')}`)
    }
    if (diff.metadata.abisRemoved?.length) {
      lines.push(en ? `- ABIs Removed: ${diff.metadata.abisRemoved.join(', ')}` : `- 移除 ABI：${diff.metadata.abisRemoved.join(', ')}`)
    }
    if (diff.metadata.permissionsAdded?.length) {
      lines.push(en ? `- Permissions Added (${diff.metadata.permissionsAdded.length}):` : `- 新增权限（${diff.metadata.permissionsAdded.length}）：`)
      for (const p of diff.metadata.permissionsAdded) lines.push(`  - + ${p}`)
    }
    if (diff.metadata.permissionsRemoved?.length) {
      lines.push(en ? `- Permissions Removed (${diff.metadata.permissionsRemoved.length}):` : `- 移除权限（${diff.metadata.permissionsRemoved.length}）：`)
      for (const p of diff.metadata.permissionsRemoved) lines.push(`  - - ${p}`)
    }
    lines.push('')
  }

  if (diff.signature?.apksignerAvailable) {
    lines.push(en ? `## Signature` : `## 签名状态`)
    lines.push(en
      ? `- Certificate Changed: ${diff.signature.certChanged ? 'YES (HIGH RISK)' : 'No'}`
      : `- 证书是否变化：${diff.signature.certChanged ? '是（高风险，影响覆盖安装）' : '否（一致）'}`)
    lines.push(`- Base: ${diff.signature.base?.status || '-'} (${(diff.signature.base?.schemes || []).join(', ') || '-'})`)
    lines.push(`- Target: ${diff.signature.target?.status || '-'} (${(diff.signature.target?.schemes || []).join(', ') || '-'})`)
    lines.push('')
  }

  if (diff.baseElf || diff.targetElf) {
    lines.push(en ? `## 16 KB ELF Page Alignment` : `## 16 KB 原生库 ELF 对齐`)
    const baseBad = new Set(diff.baseElf?.misalignedPaths || [])
    const targetBad = new Set(diff.targetElf?.misalignedPaths || [])
    lines.push(en
      ? `- Base: ${diff.baseElf?.status || '-'} (64-bit libs: ${diff.baseElf?.summary?.libs64 ?? 0}, misaligned: ${diff.baseElf?.summary?.misaligned64 ?? 0})`
      : `- 旧版：${diff.baseElf?.status || '-'}（64 位 .so：${diff.baseElf?.summary?.libs64 ?? 0}，未对齐：${diff.baseElf?.summary?.misaligned64 ?? 0}）`)
    lines.push(en
      ? `- Target: ${diff.targetElf?.status || '-'} (64-bit libs: ${diff.targetElf?.summary?.libs64 ?? 0}, misaligned: ${diff.targetElf?.summary?.misaligned64 ?? 0})`
      : `- 新版：${diff.targetElf?.status || '-'}（64 位 .so：${diff.targetElf?.summary?.libs64 ?? 0}，未对齐：${diff.targetElf?.summary?.misaligned64 ?? 0}）`)
    const newlyBad = [...targetBad].filter(p => !baseBad.has(p)).slice(0, 20)
    const fixed = [...baseBad].filter(p => !targetBad.has(p)).slice(0, 20)
    if (newlyBad.length) {
      lines.push(en ? `- Newly Misaligned (.so):` : `- 新增未对齐 (.so)：`)
      for (const p of newlyBad) lines.push(`  - ${p}`)
    }
    if (fixed.length) {
      lines.push(en ? `- Fixed (.so):` : `- 已修复对齐 (.so)：`)
      for (const p of fixed) lines.push(`  - ${p}`)
    }
    lines.push('')
  }

  lines.push(en ? `## Category Size Delta (Compressed)` : `## 分类体积变化（压缩后）`)
  for (const cat of diff.categories || []) {
    if (!cat.baseCount && !cat.targetCount) continue
    lines.push(`- ${cats[cat.id] || cat.id}: ${formatBytes(cat.baseCompressed)} -> ${formatBytes(cat.targetCompressed)} (${formatSignedBytes(cat.compressedDelta)})`)
  }
  lines.push('')

  const libChanges = (diff.entries || []).filter(e => e.category === 'lib' && e.status !== 'modified').slice(0, 40)
  if (libChanges.length) {
    lines.push(en ? `## Native Libraries Added / Removed` : `## 新增 / 移除的原生库 (.so)`)
    for (const item of libChanges) {
      lines.push(`- [${item.status}] ${item.path} (${formatSignedBytes(item.compressedDelta)})`)
    }
    lines.push('')
  }

  const topEntries = (diff.entries || []).slice(0, 60)
  lines.push(en ? `## Top Changed Files (${topEntries.length} of ${(diff.entries || []).length})` : `## 体积影响最大的变更文件（前 ${topEntries.length} / 共 ${(diff.entries || []).length} 项）`)
  for (const item of topEntries) {
    lines.push(`- [${item.status}] ${item.path}: ${formatBytes(item.baseCompressed)} -> ${formatBytes(item.targetCompressed)} (${formatSignedBytes(item.compressedDelta)})`)
  }
  return lines.join('\n') + '\n'
}
