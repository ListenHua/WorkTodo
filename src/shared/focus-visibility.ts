const navigationKeys = new Set([
  'Tab',
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'Enter',
  ' ',
])

// Escape dismisses UI without changing how the user entered it. In particular,
// returning focus after a mouse-opened popup must not turn on keyboard outlines.
export function installFocusVisibility(doc: Document = document): () => void {
  const root = doc.documentElement
  const previousMode = root.getAttribute('data-focus-mode')
  root.setAttribute('data-focus-mode', 'pointer')

  const pointerdown = () => root.setAttribute('data-focus-mode', 'pointer')
  const keydown = (event: KeyboardEvent) => {
    if (event.isComposing || !navigationKeys.has(event.key)) return
    const editing =
      event.target instanceof Element &&
      !!event.target.closest('input, textarea, [contenteditable]:not([contenteditable="false"])')
    // Moving the caret or typing in a mouse-opened form doesn't change how focus
    // should return to its trigger. Tab still starts keyboard navigation there.
    if (event.key !== 'Tab' && (editing || event.altKey || event.ctrlKey || event.metaKey)) return
    root.setAttribute('data-focus-mode', 'keyboard')
  }

  doc.addEventListener('pointerdown', pointerdown, true)
  doc.addEventListener('keydown', keydown, true)
  return () => {
    doc.removeEventListener('pointerdown', pointerdown, true)
    doc.removeEventListener('keydown', keydown, true)
    if (previousMode === null) root.removeAttribute('data-focus-mode')
    else root.setAttribute('data-focus-mode', previousMode)
  }
}
