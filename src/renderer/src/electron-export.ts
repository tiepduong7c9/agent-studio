// The Electron app's per-machine view state, exported for the Rust app
// (docs/rewrite/ELECTRON-DATA.md, PLAN D10). The renderer keeps it in
// localStorage, which only Chromium can read easily; this writes the same raw
// strings to <userData>/electron-export.json so the Rust app can import
// characters, pins, tags and the rest without parsing Chromium's LevelDB.
//
// Pure part (tested by tests/unit, fixture electron-export.json); the wiring
// that writes it on change lives in electron-export-sync.ts.

export const EXPORT_FORMAT = 'agent-studio.electron-export'
export const EXPORT_VERSION = 1
export const EXPORT_FILE = 'electron-export.json'

/** The persisted localStorage keys (PREF-005). No secrets live in any of them. */
export const EXPORT_KEYS = [
  'studio.colorTheme',
  'agent-studio.view-prefs',
  'agent-studio.tags',
  'agent-studio.characters',
  'agent-studio.captures',
  'agent-studio.recent-commands',
  'agent-studio.bookmarks'
] as const

export interface ElectronExport {
  format: typeof EXPORT_FORMAT
  version: typeof EXPORT_VERSION
  /** ISO time of this snapshot. */
  exportedAt: string
  /** The exporting app's version ('' when unknown). */
  appVersion: string
  /** Each key's raw localStorage string, exactly as the store wrote it; null when unset. */
  localStorage: Record<string, string | null>
}

/** A snapshot of the exported keys from `getItem` (localStorage in the app). */
export function buildElectronExport(getItem: (key: string) => string | null, appVersion: string, now: number): ElectronExport {
  const values: Record<string, string | null> = {}
  for (const k of EXPORT_KEYS) values[k] = getItem(k)
  return {
    format: EXPORT_FORMAT,
    version: EXPORT_VERSION,
    exportedAt: new Date(now).toISOString(),
    appVersion,
    localStorage: values
  }
}

/** The part that changes when the data changes (to skip identical writes). */
export const exportKey = (e: ElectronExport): string => JSON.stringify(e.localStorage)
