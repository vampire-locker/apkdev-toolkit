export async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    // Some desktop WebViews do not expose the asynchronous Clipboard API.
    const field = document.createElement('textarea')
    field.value = text
    field.readOnly = true
    field.style.cssText = 'position:fixed;top:0;left:-9999px'
    const previous = document.activeElement
    document.body.append(field)
    try {
      field.select()
      if (!document.execCommand('copy')) throw new Error('复制失败')
    } finally {
      field.remove()
      previous?.focus({ preventScroll: true })
    }
  }
}
