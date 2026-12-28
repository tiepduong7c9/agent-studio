# M3 — ACCEPTANCE.md results

Checked on 2026-12-26, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon). Three layers:

1. **Logic** — `studio_core::cards` against the new shared fixture
   `tool-cards.json` (55 cases; the inline logic of `AcpThread.tsx`
   transcribed in `tests/unit/tool-cards.mjs`, run by `npm test` too),
   `studio_core::highlight` / `markdown` / `html` unit tests (incl.
   "streaming resume = full highlight for every prefix" and the
   `htmlDocument` cases of `chat-media.json`): `cargo test -p studio_core`.
2. **Engine** — the fake adapter (`tests/engine/fake-adapter.mjs`) gained
   `demo-tools`, `demo-plan` and `form` prompts; the demo seeds one session per
   card type ("M3 code & tables", "M3 tool cards", "M3 plan approval",
   "M3 question form").
3. **Window** — `AGENT_STUDIO_PROBE=cards` drives the real window against the
   sandbox engine: **29 checks, all pass** (form submit and skip reach the
   agent, plan permission answered, diff/output/plan text selectable, thinking
   timing live vs. history, highlight cache). The M2 composer probe still
   passes (47 checks).

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=cards ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=composer ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
```

![Highlighted code (Rust, TS, Python, bash), a table with alignment and strikethrough, a quoted nested task list](m3-code-table.png)

![Tool cards expanded: Read output with a dimmed system reminder, an Edit diff with its +2 badge, a failed command (red), a search](m3-tool-cards.png)

![Thinking block ("Thought for 1s"), the Plan card, collapsed tool cards with status icons and timeline dots](m3-plan-todo.png)

![Plan approval: the plan as selectable markdown inside the permission card, option buttons](m3-plan-approval.png)

![Question form: radio buttons with descriptions, checkboxes, a text field, Submit / Skip](m3-form.png)

Not checked: Linux, a real Claude session (real tool-call shapes come from the
fixture and the transcribed Electron logic), tooltips and hover states (not
visible in offscreen screenshots).

| ID | Result | How checked / notes |
|---|---|---|
| CHAT-008 GFM | ✅ | Headings, nested/ordered/task lists, tables with alignment, strikethrough, bare-URL autolinks, quotes (with nested lists), inline code, raw HTML as text (M1) — plus **footnotes** now (numbered by first reference, listed under a rule at the end, as remark-gfm). Unit tests + `m3-code-table.png`. Streaming keeps re-parsing only the tail (footnote texts are parsed whole). |
| CHAT-009 Code blocks + Copy | ✅ (improved) | Copy with "✓ Copied" for 1.2 s (M1). **Syntax highlighting** with syntect (an intended improvement; ACCEPTANCE step 1 says "no colour highlighting" for Electron). Probe: 4+ blocks highlighted, redraws served from the cache. `html`/`htm` fences: source + **Open in browser** (temp file → system browser; PLAN D1 fallback until Phase 5). Mermaid: source (no grammar; Phase 5). |
| CHAT-010 Web links | ◐ | Click opens the system browser (M1). Right-click menu → M5. |
| CHAT-011/012 File links | ✅ (M1) | Unchanged; now also inside permission plans. Clicking logs until the editor (Phase 4). |
| CHAT-013 Thinking | ✅ | Probe: a live turn's thought pulses (brain icon, accent colour) while working and then reads "Thought for 1s" (from arrival times the app now stamps on live events, like the Electron store); a thought loaded from history reads "Thinking". Expanded by default; header click collapses (M1 behaviour, not probed). Empty thoughts can't expand. |
| CHAT-014 Working indicator | ✅ | Sparkle + "Working…" only while `working` (it was also shown while `waiting` before M3); hidden while the live thought is the last item (fixture `workingRow`); probe: gone when idle. |
| CHAT-018 Timeline | ◐ | Gutter dots: tools green, failed/cancelled red, errors dim red, none for user bubbles, notices and interrupted rows; the live thought's dot pulses. Not yet: the connecting rail line and bookmark glyph (bookmarks are M5). |
| TOOL-001 Header | ✅ | Lucide icon per kind (file-text, pencil, trash, folder-tree, search, terminal, globe, brain-circuit, wrench), basename titles for read/edit/delete/move (fixture `displayTitle`), full title as tooltip, monospace, one line with ellipsis. Probe: collapsed card selects "Edit parser.rs". |
| TOOL-002 Status | ✅ | Check / × / spinning loader; running cards get a pulsing accent line at the bottom (Electron: a sliding shimmer); failed cards red border + tint (screenshot). Settling to cancelled on interrupt/error is the M1 model (fixture `build-thread.json`). Probe: failed command is `failed`. |
| TOOL-003 Expand/collapse | ✅ | Chevron right/down; no chevron and no click when there's no diff or text (fixture `hasContent`). Probe toggles cards. |
| TOOL-004 Inline diffs | ✅ | LCS line diff ported 1:1 (fixture `diffLines`, incl. tie-breaks), "+N −M" badge (zero sides hidden), path header, +/−/space gutters, green/red rows, scroll at 300 px. Probe: path + every line selectable. Difference: above 4 M LCS cells (≈ two 2 000-line texts) it falls back to "all removed, then all added" instead of allocating the table. |
| TOOL-005 Output | ✅ | Monospace block with Copy; a single fence is unwrapped with its language shown (fixture `toolOutput`, incl. the lazy-regex quirk); `<system-reminder>` parts dimmed + italic; fenced output in a known language is highlighted (improvement); scroll at 260 px. Probe: output selectable. Difference: the header row (language or "OUTPUT" + Copy) is always shown; Electron shows the language row only when there is one and floats Copy. |
| TOOL-006 Plan card | ✅ | One "Plan" card (list-todo icon), ✓ struck through / ○; updates replace entries in place. Probe: one card, 2 of 3 done after the demo's updates. |
| PERM-001 Permission card | ✅ | "Permission required" (shield icon, orange border while open), tool title, option buttons (allow kinds green), extra "Reject" when no reject option (fixture `permissionActions`). Probe: choosing an option reaches the agent. |
| PERM-002 Answered | ✅ | Local stamp → "Answered: <option name>" / "Cancelled" (fixture `permissionResolved`; probe). Re-attach shows the engine's recorded answer. |
| PERM-003 Plan approval | ◐ | The plan renders as selectable markdown (headings, lists, tables, code highlighting, file links) in the card, scrolling at 420 px. Probe: title + heading + table cells copy. **"Open in tab" is not there yet** (needs editor tabs, Phase 4); a Copy button copies the joined plan meanwhile. |
| PERM-005 Question forms | ✅ | Radios (`oneOf`), checkboxes (array `anyOf`), text fields (gpui-component Textarea) with titles, descriptions and " — description" from `_meta` or the title (fixtures `formFields`, `optionDescription`, `formValues`). Probe: Submit sends `{"action":"accept","content":{"question_0":"syntect","question_1":["macOS"],"question_1_other":"ship it"}}` and the card reads "Answered"; Skip sends `decline` and the turn goes on. Open forms read "Cancelled" after a turn ends (as the engine records). Difference: an emptied text field isn't sent (Electron sends `""` for a field typed into and cleared). |
| CHAT-022 (agreed fix) | ✅ | Prompt history skips `[Agent Studio] …` notices — Rust `prompt_history`, `tests/unit/composer.mjs`, `composer.json` regenerated; FEATURES/ACCEPTANCE say it's intended. The Electron fix is on its own branch. |

## Highlighting: crate choice

**syntect 5.3** (MIT) with `default-syntaxes` + `regex-fancy`, no themes:

- pure Rust (fancy-regex): no C compiler per grammar, so the Linux aarch64
  cross-build stays as it is; tree-sitter needs a C build of every grammar;
- one dependency covers the bundled Sublime syntax set (Rust, JS, Python,
  shell, JSON, YAML, Go, C/C++, Java, HTML, CSS, SQL, diff, Markdown, Ruby, …;
  the unit test checks 19 fence names); TypeScript/TSX use the JavaScript
  grammar (the bundled set has no TS) — keywords, strings, comments and
  numbers are right, type annotations stay plain. TOML and Dockerfile stay
  plain. (The `two-face` crate adds bat's extra syntaxes incl. TypeScript and
  TOML; not evaluated — size and the licences of its bundled syntaxes would
  need checking first.)
- scopes are mapped to 14 token classes in `studio_core::highlight`; colours
  live in `ui::theme`, so the Phase 2 theme port only touches `ui`.

Binary: release `agent-studio-gpui` **27,466,640 → 28,686,896 bytes
(+1.22 MB, +4.4 %)** — syntect + its syntax dump + 29 embedded icons
(M2 baseline built from `eb68f6e` with the same toolchain).

Timing (release, Apple Silicon, `bench_highlight`): 480 lines of Rust
≈ 27 ms (≈ 57 µs/line); while a block streams, each chunk resumes at the last
complete line: **p50 0.20 ms, p95 0.30 ms** per chunk. The first block of a
language compiles that grammar's regexes (~50 ms); the app warms up Rust,
TS/JS, Python, bash, JSON and diff on a background thread at start (~120 ms).
Results are cached per (language, text) in the view (256 entries).

## New/changed pieces

- `studio_core::cards` — tool meta/title/status, LCS diff + stat, tool output,
  card sections (`ToolCard`), thinking label + working row, plan entries,
  permission plan/actions/answer, form fields/values/answer.
- `studio_core::highlight` (feature `highlight`, default on; `engine_client`
  builds without it), `studio_core::html` (`htmlDocument` port).
- `studio_core::markdown` — GFM footnotes.
- `ThreadModel::resolve_elicitation`; turn end settles open forms too;
  `engine_client` `elicitation_response`; live events get `rxAt`.
- `ui::assets` (Lucide icons, ISC, as an `AssetSource` — also fixes blank
  gpui-component icons), `ui::code` (token colours, highlight cache),
  `SelectableText::highlighted`; selectable text in a clipped scroll box only
  hit-tests its visible part.
- `app/src/thread_view/cards.rs` — the cards; `ThreadView` keeps a `ToolCard`
  per tool row and the form state per open question.

## Differences from the Electron app (decisions to confirm)

- Syntax highlighting in chat code blocks and fenced tool output (PLAN asked
  for it; ACCEPTANCE CHAT-009 step 1 describes Electron's plain blocks).
- syntect instead of tree-sitter (PLAN §3/§4.4 updated).
- PERM-003 "Open in tab" → Copy until editor tabs exist (Phase 4).
- The diff cap, the always-visible output header, the pulsing line instead of
  the shimmer, emptied text fields not sent — see the table.

## Follow-ups

- Highlight big blocks off the UI thread (draw plain, colour when ready): a
  500-line block costs ~27 ms on first paint in release.
- Timeline rail line; link context menu (M5); images in tool cards and
  markdown (M4).
