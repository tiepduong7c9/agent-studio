# Electron data for the Rust app

How the Rust app gets the Electron app's per-machine data (decision D10 in
[PLAN.md §5](PLAN.md#5-risks-and-open-decisions); plan §2.4 and §4.9).

The Electron renderer keeps characters, pins, tags and the rest in
**localStorage** (Chromium's LevelDB under `<userData>/Local Storage/leveldb`).
The Rust app reads them from one of two sources, preferring the first:

1. **`<userData>/electron-export.json`** — written by the Electron app itself
   (`src/renderer/src/electron-export.ts`, `electron-export-sync.ts`, IPC
   `app:writeElectronExport` in `src/main/ipc.ts`).
2. **The LevelDB itself**, when there is no valid export (an Electron build
   from before the export). Read from a **temp copy** with `rusty-leveldb`.

`<userData>` is `~/Library/Application Support/agent-studio` on macOS and
`$XDG_CONFIG_HOME/agent-studio` (default `~/.config/agent-studio`) on Linux.

Neither source is ever written, renamed or locked by the Rust app.

## `electron-export.json`, version 1

```json
{
  "format": "agent-studio.electron-export",
  "version": 1,
  "exportedAt": "2026-12-28T00:00:00.000Z",
  "appVersion": "0.6.6",
  "localStorage": {
    "studio.colorTheme": "dark-modern",
    "agent-studio.view-prefs": "{\"state\":{…},\"version\":2}",
    "agent-studio.tags": "{\"state\":{…},\"version\":1}",
    "agent-studio.characters": "{\"state\":{…},\"version\":3}",
    "agent-studio.captures": "{\"state\":{…},\"version\":0}",
    "agent-studio.recent-commands": "{\"state\":{\"recent\":[…]},\"version\":0}",
    "agent-studio.bookmarks": "{\"state\":{\"bySession\":{…}},\"version\":1}"
  }
}
```

| Field | Meaning |
|---|---|
| `format` | Always `agent-studio.electron-export`. Anything else is not read. |
| `version` | `1`. A reader accepts any version ≥ 1 and reads the keys it knows; a later version may add keys or fields but never changes the meaning of these. |
| `exportedAt` | ISO time the snapshot was taken. |
| `appVersion` | The exporting Electron app's version (`''` if unknown). |
| `localStorage` | Each key's **raw string exactly as the zustand store wrote it** (`null` = unset). Keeping the raw strings means the Rust app runs the same store migrations as the TypeScript (view-prefs v1→v2, characters → v3 with the FNV-1a animal mapping) and needs no second format. |

The keys are the persisted ones listed in PREF-005. They hold no secrets (no
passwords, tokens or keys). Not exported: composer drafts and everything else
PREF-005 lists as not persisted; saved SSH hosts (`<userData>/remote-hosts.json`,
read directly in Phase 3; passwords are not migrated); the skills library
(`<userData>/skills/`, shared in place).

**When it is written:** once when the renderer starts, then 1 s after the last
change to any persisted store (view prefs, tags, characters, captures,
bookmarks, recent commands) or the theme — and only if a value actually
changed. The main process writes `electron-export.json.<pid>.tmp` and renames
it over the file, so a reader never sees half a file.

Shared fixture: `docs/rewrite/fixtures/electron-export.json`
(`buildElectronExport`, generated from the TypeScript with `npm run fixtures`);
the Rust reader (`studio_core::electron_data`) parses every exported case.

## Fallback: Chromium's localStorage LevelDB

Copied to a private temp folder first (all files except `LOCK` and the info
logs), opened there with `rusty-leveldb` (opening runs recovery and may write a
new log — only in the copy), iterated, and the copy deleted. Entries
(Chromium `local_storage_*`, `StorageFormat {UTF16 = 0, Latin1 = 1}`):

| Entry | Key bytes | Value bytes |
|---|---|---|
| a localStorage item | `_` + origin + `\0` + format byte + key | format byte + value |
| schema version | `VERSION` | `1` |
| per-origin metadata | `META:<origin>`, `METAACCESS:<origin>` | protobuf (ignored) |

Format byte `0x01` = Latin-1 (one byte per char), `0x00` = UTF-16LE. The
packaged app's origin is `file://`; other origins (e.g. a dev server's
`http://localhost:5173`) are ignored. Only the seven keys above are kept.

Fixture: `app-rs/crates/host/tests/fixtures/electron-leveldb/`, made by
`make-electron-profile.cjs` in a throwaway profile under `/tmp` (the first
export fixture's values written from a `file://` page, plus an overwrite, a
removed key, a Latin-1 and a UTF-16 key). A host test also builds a database
with snappy-compressed tables to cover long-lived profiles.

## Import into the Rust app

`studio_core::electron_data::merge` folds a read into the Rust app's own files
in `~/Library/Application Support/agent-studio-rs` (Linux:
`~/.config/agent-studio-rs`), which keep the same JSON shapes:

| Electron key | Rust file | Rule |
|---|---|---|
| `agent-studio.characters` | `agent-studio.characters.json` | Characters matched by id: Electron's version replaces the Rust one, new ones are appended; characters made in the Rust app stay. Assignments: Electron's for its sessions, the Rust app's for the rest. |
| `agent-studio.view-prefs` | `agent-studio.view-prefs.json` | Pins (`pinnedSessions`, `pinnedMeta`) and unread flags (`unreadSessions`), edited in the Rust app since P2-M4, are unioned: Electron's join the Rust app's (an unpin in Electron doesn't reach the Rust app, an unpin in the Rust app comes back while Electron still has the pin). Keys the Rust app doesn't edit yet (tag per session, …) come from Electron; last-viewed times take the later one; roster visibility and width only if the Rust app had no prefs yet. |
| `agent-studio.bookmarks` | `agent-studio.bookmarks.json` | Per session: the Rust app's plus Electron's bookmarks on other items. |
| `agent-studio.recent-commands` | `recent-commands.json` | The Rust app's first, then Electron's others, at most 12. |
| `agent-studio.tags`, `agent-studio.captures`, `studio.colorTheme` | `agent-studio.tags.json`, `agent-studio.captures.json`, `studio.colorTheme.json` | Electron's raw value, kept until the milestones that use them (tags and captures P2-M7, theme P2-M6). |

**When:** at startup, then whenever the source changes (the Rust app checks the
export file's / LevelDB folder's size and modification time every 30 s, and
re-reads only when they changed; nothing happens when the values' fingerprint
is the one already imported), and on demand from the gear menu ("Re-import from
Agent Studio (Electron)", which re-applies even an unchanged source).
`agent-studio-rs/electron-import.json` remembers the last import (source, path,
fingerprint, time, Electron version, what changed). The Characters dialog and
About say where the data came from ("Imported from Agent Studio (Electron) 0.6.6
· electron-export.json · 5m ago").

In `--sandbox` mode the Electron folder is `<sandbox>/electron-userdata` (or
`AGENT_STUDIO_ELECTRON_DATA`), never the real one.
