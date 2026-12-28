import { useViewPrefsStore } from './view-prefs-store'
import { useTagsStore } from './tags-store'
import { useCharactersStore } from './characters-store'
import { useCaptureStore } from './capture-store'
import { useBookmarksStore } from './acp/bookmarks-store'
import { useCommandHistory } from './acp/command-history'
import { buildElectronExport, exportKey } from './electron-export'

// Writes <userData>/electron-export.json for the Rust app (electron-export.ts):
// once at startup, then 1 s after the last change to a persisted store. A
// write only happens when an exported value actually changed.

const DEBOUNCE_MS = 1000
let timer: ReturnType<typeof setTimeout> | null = null
let lastWritten = ''
let appVersion = ''
let started = false

function flush(): void {
  timer = null
  const snap = buildElectronExport((k) => localStorage.getItem(k), appVersion, Date.now())
  const key = exportKey(snap)
  if (key === lastWritten) return
  lastWritten = key
  void window.studio.writeElectronExport(JSON.stringify(snap, null, 2)).then((r) => {
    if (!r.ok) {
      lastWritten = ''
      console.warn('electron-export:', r.error)
    }
  })
}

/** Export soon (debounced). The theme calls this after it saves its choice;
 *  before startElectronExport (the theme applies at load) it does nothing. */
export function scheduleElectronExport(): void {
  if (!started) return
  if (timer) clearTimeout(timer)
  timer = setTimeout(flush, DEBOUNCE_MS)
}

/** Start exporting: now, and on every change to the persisted stores. */
export function startElectronExport(): void {
  started = true
  for (const store of [useViewPrefsStore, useTagsStore, useCharactersStore, useCaptureStore, useBookmarksStore, useCommandHistory]) {
    store.subscribe(scheduleElectronExport)
  }
  void window.studio.getVersion().then((r) => {
    if (r.ok) appVersion = r.data
    flush()
  })
}
