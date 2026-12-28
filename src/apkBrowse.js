export function formatBytes(bytes) {
  const value = Number(bytes) || 0
  const abs = Math.abs(value)
  const sign = value < 0 ? '-' : ''
  if (abs < 1024) return `${sign}${abs} B`
  if (abs < 1024 * 1024) return `${sign}${(abs / 1024).toFixed(abs >= 100 * 1024 ? 0 : 1)} KB`
  if (abs < 1024 * 1024 * 1024) return `${sign}${(abs / (1024 * 1024)).toFixed(2)} MB`
  return `${sign}${(abs / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

export function formatSignedBytes(delta) {
  const value = Number(delta) || 0
  if (value === 0) return '0 B'
  return value > 0 ? `+${formatBytes(value)}` : formatBytes(value)
}

export function compressionRatio(size, compressedSize) {
  if (!size || size <= 0) return '0%'
  const saved = ((size - compressedSize) / size) * 100
  if (Math.abs(saved) < 0.5) return '0%'
  return saved > 0 ? `-${Math.round(saved)}%` : `+${Math.round(-saved)}%`
}

export function filterEntries(entries, { query = '', category = 'all', compression = 'all' } = {}) {
  const q = query.trim().toLowerCase()
  return entries.filter(item => {
    if (category !== 'all' && item.category !== category) return false
    if (compression !== 'all' && item.method !== compression) return false
    if (q && !item.path.toLowerCase().includes(q)) return false
    return true
  })
}

export function sortEntries(entries, sortBy = 'compressed') {
  const list = [...entries]
  if (sortBy === 'size') {
    list.sort((a, b) => b.size - a.size || a.path.localeCompare(b.path))
  } else if (sortBy === 'name') {
    list.sort((a, b) => a.path.localeCompare(b.path))
  } else {
    list.sort((a, b) => b.compressedSize - a.compressedSize || a.path.localeCompare(b.path))
  }
  return list
}

export function buildDirectoryView(entries, currentDir = '', sortBy = 'compressed') {
  const prefix = currentDir ? (currentDir.endsWith('/') ? currentDir : currentDir + '/') : ''
  const folderMap = new Map()
  const files = []

  for (const item of entries) {
    if (prefix && !item.path.startsWith(prefix)) continue
    const rest = prefix ? item.path.slice(prefix.length) : item.path
    const slash = rest.indexOf('/')
    if (slash < 0) {
      files.push({ ...item, name: rest })
    } else {
      const folderName = rest.slice(0, slash)
      const folderPath = prefix + folderName + '/'
      let bucket = folderMap.get(folderPath)
      if (!bucket) {
        bucket = { name: folderName, path: folderPath, count: 0, size: 0, compressedSize: 0 }
        folderMap.set(folderPath, bucket)
      }
      bucket.count += 1
      bucket.size += item.size
      bucket.compressedSize += item.compressedSize
    }
  }

  const folders = [...folderMap.values()]
  if (sortBy === 'size') {
    folders.sort((a, b) => b.size - a.size || a.name.localeCompare(b.name))
  } else if (sortBy === 'name') {
    folders.sort((a, b) => a.name.localeCompare(b.name))
  } else {
    folders.sort((a, b) => b.compressedSize - a.compressedSize || a.name.localeCompare(b.name))
  }

  const sortedFiles = sortEntries(files, sortBy)
  const segments = prefix.split('/').filter(Boolean)
  const breadcrumbs = segments.map((name, i) => ({
    name,
    path: segments.slice(0, i + 1).join('/') + '/',
  }))

  return { prefix, breadcrumbs, folders, files: sortedFiles }
}

const PREVIEW_TEXT_EXTS = new Set([
  'json', 'txt', 'ini', 'cfg', 'conf', 'properties', 'yml', 'yaml', 'toml',
  'csv', 'tsv', 'md', 'mf', 'sf', 'pro', 'pem', 'crt', 'cer', 'pub',
  'lua', 'js', 'mjs', 'cjs', 'ts', 'css', 'html', 'htm', 'svg', 'xml',
  'plist', 'glsl', 'vert', 'frag', 'shader', 'env', 'version', 'license',
])

const PREVIEW_IMAGE_EXTS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif'])

const NON_PREVIEW_EXTS = new Set([
  'so', 'dex', 'arsc', 'apk', 'jar', 'zip', 'gz', '7z', 'rar', 'rsa', 'dsa', 'ec',
  'ogg', 'mp3', 'wav', 'aac', 'm4a', 'mp4', 'webm', 'mov', 'avi',
  'ttf', 'otf', 'woff', 'woff2', 'bin', 'dat', 'db', 'sqlite', 'sqlite3', 'pak', 'bank', 'ab', 'unity3d',
])

export function isPreviewablePath(path) {
  const lower = String(path || '').toLowerCase()
  const name = lower.split('/').pop() || ''
  if (!name || name === 'resources.arsc') return false
  const dot = name.lastIndexOf('.')
  if (dot < 0) {
    return lower.startsWith('assets/') || lower.startsWith('meta-inf/')
  }
  const ext = name.slice(dot + 1)
  if (PREVIEW_IMAGE_EXTS.has(ext)) return true
  if (PREVIEW_TEXT_EXTS.has(ext)) return true
  if (NON_PREVIEW_EXTS.has(ext)) return false
  return false
}

export function formatJsonPreview(text) {
  if (typeof text !== 'string') return null
  const trimmed = text.trim()
  if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return null
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2)
  } catch {
    return null
  }
}

export function findTextMatches(text, query, maxMatches = 500) {
  const source = typeof text === 'string' ? text : ''
  const needle = typeof query === 'string' ? query.trim().toLowerCase() : ''
  if (!source || !needle) return { matches: [], capped: false }

  const lower = source.toLowerCase()
  const matches = []
  let pos = 0
  let capped = false

  while (pos <= lower.length - needle.length) {
    const idx = lower.indexOf(needle, pos)
    if (idx < 0) break
    if (matches.length >= maxMatches) {
      capped = true
      break
    }
    matches.push({ start: idx, end: idx + needle.length })
    pos = idx + Math.max(1, needle.length)
  }

  return { matches, capped }
}

export function splitHighlightedSegments(text, matches, activeIndex = -1) {
  const source = typeof text === 'string' ? text : ''
  if (!source) return []
  if (!Array.isArray(matches) || matches.length === 0) {
    return [{ text: source, matchIndex: -1, active: false }]
  }

  const segments = []
  let cursor = 0
  for (let i = 0; i < matches.length; i++) {
    const { start, end } = matches[i]
    if (start > cursor) {
      segments.push({ text: source.slice(cursor, start), matchIndex: -1, active: false })
    }
    segments.push({
      text: source.slice(start, end),
      matchIndex: i,
      active: i === activeIndex,
    })
    cursor = end
  }
  if (cursor < source.length) {
    segments.push({ text: source.slice(cursor), matchIndex: -1, active: false })
  }
  return segments
}

export function decodedXmlFileName(entryPath) {
  const base = String(entryPath || '').split('/').pop() || 'manifest.xml'
  if (/\.xml$/i.test(base)) {
    return base.replace(/\.xml$/i, '.decoded.xml')
  }
  return `${base}.decoded.xml`
}
