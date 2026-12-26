# M2 — ACCEPTANCE.md results

Checked on 2026-12-26, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon). Three layers:

1. **Logic** — `studio_core::composer` / `studio_core::resume` against the
   shared fixtures `composer.json` (78 cases, new) and `resume-command.json`
   (24 cases): `cargo test -p studio_core`.
2. **Engine** — `engine_client` contract test
   `composer_calls_commands_conversations_skills` (advertised commands, `/new`,
   `listConversations`, `/resume`, `listSkills` filtered to the project).
3. **Window** — `AGENT_STUDIO_PROBE=composer` drives the real window with
   keystrokes through GPUI's normal key dispatch (bindings → gpui-component
   actions → our capture handlers → the input handler), against the sandbox
   engine: **46 checks, all pass** (list below).

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=composer ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
```

![Composer: a Mention quote, two typed lines, "@" with the engine's skills (project first, personal tagged), a pasted image](m2-composer.png)

![Selection popover with Copy and Mention](m2-popover.png)

Not checked: Linux, a real Claude session, a real IME (see below), pasting
from the real system clipboard (the probe stages the image through the same
code path the paste handler calls).

| ID | Result | How checked / notes |
|---|---|---|
| COMP-001 Multiline input | ✅ | Probe: Shift+Enter inserts a newline; Enter sends `line a\nline b` and empties the box; blank text isn't sent. Grows 1 → 9 rows (~200 px), then scrolls (gpui-component auto-grow). Trimmed on send. Focus moves to the box on session switch. Placeholder "Reply to Claude…". |
| COMP-002 Send / Stop button | ✅ | Round ↑ button, greyed when blank and no images; turns into ■ Stop while `working`. (Probe uses Enter/Esc; the button calls the same `send` / Cancel.) |
| COMP-003 Esc stops a turn | ✅ | Probe: "slow" + Esc → idle ("Interrupted by user"). Esc with a suggestion list open closes the list instead (fixture `keyAction`). |
| COMP-004 Pasted images | ✅ (paste path untested with the real clipboard) | `on_paste`: clipboard image entries become attachments (base64, MIME from the format, default `image/png`), thumbnails with × above the text; text pastes fall through to the field. Probe: image-only prompt sent (thread shows 1 image on it), thumbnails clear. Screenshot shows a thumbnail. Drag-and-drop isn't wired (as in Electron). |
| COMP-005 Per-session drafts | ✅ | Probe: "draft A" in one session, "draft B" in another, switching restores each. In memory only (gone after restart), cleared on send, pruned when the session disappears (`Drafts::prune` on every session list). |
| COMP-006 Prompt history | ✅ | Probe: Up → "two", Up → older, Down×2 → empty draft; "partial" restored after Up/Down; Up on line 2 of a multi-line draft only moves the caret. Up at the oldest entry is swallowed (fixture). See *Differences* for `[Agent Studio]` notices. |
| COMP-007 @skill autosuggest | ✅ | Probe: "use @" lists 3 skills from the engine (`listSkills(cwd)` filtered like `skills:forProject`), project skill first, personal ones tagged "personal"; "rel" + Tab → `@release-notes `; Esc closes, text stays. Fetched once per "@" typing run. |
| COMP-008 Clears "follow up" | ⏳ | The follow-up/unread flag doesn't exist in the Rust app yet (Phase 2, view prefs). |
| COMP-009 Context meter | ✅ (rendering) | "N% context" from `acp_usage` / snapshot `usage`, warning colour ≥ 75 %, danger ≥ 90 %. The fake adapter only reports usage on the `usage` prompt; not checked against a real session. |
| CMD-001 Slash autosuggest | ✅ | Probe: "/" lists `/new`, `/clear`, `/resume` and the agent's `/compact`, `/review`; "/co" → `/compact`; Up from the first row wraps to the last; Esc closes; typing a space closes (fixture `cmdQuery`). Max 8, recent first then alphabetical (ICU-like collation, fixture-checked). Blur closes the list (implemented on the input's `Blur` event; not probed). |
| CMD-002 Recent commands | ✅ | Probe: after sending `/compact`, "/" lists it first with a ◷ mark. Persisted (max 12) in `recent-commands.json` — in the sandbox root, else `~/Library/Application Support/agent-studio-rs/` (macOS) / `$XDG_CONFIG_HOME/agent-studio-rs/`. Not imported from Electron's local storage (prefs import is Phase 0 §2.4). |
| CMD-003 Apply vs complete | ✅ | Probe: Tab on `/compact` → `/compact `; Enter on `/review` (takes input) → `/review `, nothing sent; Enter on an argument-less command runs it (`/new` path, fixture `applyCommand`). |
| CMD-004 /new and /clear | ✅ | Probe: `/new` → `newConversation` → `acp_reset` → empty thread, composer empty. |
| CMD-005 /resume picker | ✅ | Probe: "/resume " opens "Resume a conversation" with "Loading conversations…" then rows (title or "Untitled conversation", "current" tag, "3h ago · 12 prompts · 1.4 MB"); typing filters; ↑/↓ wrap; Esc closes and clears the draft. No loading overlay after resuming yet (M5). Highlighted row isn't scrolled into view in lists longer than the popup. |
| CMD-006 /resume with an id | ✅ | Probe: `/resume <first 8 chars>` + Enter switches back to that conversation (thread replays). Full UUIDs not in the list are tried as-is (fixture `isSessionId`). |
| CMD-007 Agent commands | ✅ | Probe: `/compact` goes to the agent as prompt text. |
| CHAT-021 Mention | ✅ | Probe: the popover's **@ Mention** quotes the trimmed selection as `> …` + blank line into the empty composer, caret at the end; a second Mention is separated by a blank line; Cmd/Ctrl+Z undoes it. Screenshot `m2-popover.png` shows Copy + Mention. Copy is still plain text (M1 note). |
| PERM-004 Waiting hint | ✅ (rendering) | "Claude is waiting for your permission above." above the box while `waiting`. |

Also verified by the probe (gpui-component behaviour the brief asked about):
Alt/Ctrl+Backspace deletes a word, Cmd/Ctrl+Z undoes it, Cmd/Ctrl+Shift+Z
redoes, Alt/Ctrl+Left moves by word.

## IME

gpui-component's input implements GPUI's `EntityInputHandler` with marked
text (`ime_marked_range`), so composition goes through the platform IME like
any GPUI text field. Our key handlers step aside while `is_composing()` (so
Enter confirms a composition instead of sending, arrows move in the candidate
window). Not tested with a real IME (Vietnamese Telex / Japanese) — the probe
can only simulate committed characters. To check by hand: type with an IME in
the composer, press Enter mid-composition (should commit, not send), then
Enter again (sends).

## gpui-component findings

- **It holds up for the composer.** `TextareaState` (multi-line kind of the
  shared `InputBaseState`) gives undo/redo with coalescing, word motion and
  deletion, multi-cursor, IME marked text, clipboard with an `on_paste` hook
  for images, auto-grow (`auto_grow(1, 9)`), placeholder and soft wrap.
  The M1 problem (selection lost when virtual-list rows unmount) doesn't apply:
  the composer is one always-mounted element.
- **Key handling without forking:** GPUI dispatches the bound action first
  (Enter / MoveUp / MoveDown / Escape / IndentInline in the `Input` context);
  a wrapper div registers *capture-phase* listeners for those same actions,
  asks `studio_core::composer::key_action`, and only stops propagation when
  the composer consumes the key — otherwise the field's own behaviour runs.
  No key bindings of our own, no patched gpui-component.
- Programmatic edits: `set_value` clears undo history (used on session switch);
  `replace_all` records an undo step (used for history recall, Mention,
  completions), followed by `set_selected_range(len..len)` to put the caret at
  the end. Offsets are UTF-8 bytes, which matches `core`.
- Its `Change` event can't tell typing from our own edits, so the composer
  remembers the text it set and treats a matching `Change` as programmatic
  (the Electron app's `onChange` likewise only fires for typing).
- The window root is now gpui-component's `Root` (needed for its overlays such
  as the input context menu), with its theme mapped to the app palette
  (`apply_theme` in `main.rs`).
- Cost: the release binary grows from 13.2 MB (M1) to 27.5 MB — gpui-component
  links its whole widget set, bundled icon assets and highlighter even though
  only the input is used; its only optional features (`syntect`, `speech`,
  `decimal`, `inspector`) are already off. Fine for now; worth a look before
  packaging (strip, LTO, or upstream feature gates).

## Differences from the Electron app (decisions to confirm)

- **`[Agent Studio]` notices in prompt history.** FEATURES.md/ACCEPTANCE.md
  (CHAT-022) say Up-arrow history doesn't recall them, but `AcpThread.tsx`'s
  `promptHistory` only skips texts starting with `<`, so today it does. The
  port follows the code (the fixture pins it: case "user items only…").
  Recommend excluding them (one-line change in `prompt_history`, both apps).
  **Resolved in M3:** agreed with the user; `prompt_history` now skips them
  and the fixture was regenerated.
- The Electron app keeps recent commands in local storage; the Rust app keeps
  its own file until the prefs import exists.
