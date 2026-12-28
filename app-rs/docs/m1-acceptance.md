# M1 — ACCEPTANCE.md results

Checked on 2026-12-26, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon), the `--bench` probe, and `cargo test`. Not yet checked on
Linux and not yet against a real Claude session (the sandbox adapter only
echoes; it does not think, and the app has no model picker yet).

| ID | Result | How checked / notes |
|---|---|---|
| CHAT-007 User bubbles | ✅ step 1 · ⏳ step 2 | The prompt is shown as literal text in a bubble (the demo's markdown prompt keeps its `**`, `|`, fences). Image thumbnails + lightbox are M4: attached images show as "🖼 n image(s) attached". |
| CHAT-008 GFM markdown | ✅ (no images/highlighting, as scoped) | Demo reply + unit test `gfm_sample`: H2, nested + ordered list, task list with checked item, table with borders and alignment, ~~strike~~, quote, `inline code`, bare URL as link; `<b>hi</b>` shown as text (`raw_html_is_text`). Markdown images render as linked alt text until M4. |
| CHAT-009 Code block Copy | ✅ | Monospace block with language label and Copy; Copy writes the exact code and shows "✓ Copied" for 1.2 s. (In M1's list by the brief, not by the done list.) |
| CHAT-010 Web links | ✅ step 1 · ⏳ step 2 | Click opens the URL with the system browser (`cx.open_url`), the app stays on the chat. The right-click menu (Open in System Browser / New Window / Copy Link) comes with context menus (M5). |
| CHAT-011 File paths | ✅ (route stub) | `src/main.rs:3`, `README.md` (inline code) and a unique basename become links (`file_links` test + demo); `src/nope.ts` stays text. Click logs `[open-file] <rel>` — editor tabs are Phase 4. Tab/Enter focus on links not yet. |
| CHAT-012 Gitignored / new files | ✅ (local) | File-shaped paths outside the index are checked on disk (`is_file`); `and/or`, `1/2`, `v2.0` never link (`file-refs.json`). Re-probe after the file appears happens on the next re-parse of that reply. |
| CHAT-013 Thinking blocks | ✅ (rendering; not seen live) | Collapsible block, expanded by default; "Thinking…" while it is the live last item, "Thought for Ns" (min 1 s) with timings, "Thinking" from history; empty thoughts can't expand. Seen in the bench thread; the sandbox adapter sends no thoughts. No pulse animation yet. |
| CHAT-015 Interrupted | ✅ | Demo "slow" + Stop: "⏹ Interrupted by user" row; running tools settle to cancelled (fixture + `streaming_deltas_touch_only_the_tail`). |
| CHAT-016 Error rows | ✅ | Demo "error": warning-styled row with the message; running tools settle to cancelled (fixture). |
| CHAT-017 Model / effort notices | ✅ (rendering; not triggered live) | Quiet row with ◆ (model) / ◔ (effort) glyph; covered by the `build-thread.json` notice case. No model/effort picker until M5 to trigger it from the UI. |
| CHAT-019 Auto-scroll | ✅ | GPUI list tail-follow: follows while streaming (bench), scrolling up stops it and shows the round ↓ button above the composer, clicking it jumps and follows again; sending a prompt or attaching re-sticks. GPUI re-engages at the exact bottom rather than within 80 px. |
| CHAT-021 Popover (Copy) | ✅ Copy part | Selecting shows a popover above the selection (below it within 40 px of the top) with Copy; scrolling or Esc hides it; Cmd/Ctrl+C copies too. Copy is plain text (no rich-text clipboard in GPUI yet). Mention comes with the M2 composer. Probe: selection across 3 messages copies the same text before, while and after the rows are scrolled out of view. |

Also done (not in the done list): CHAT-006 empty-thread placeholder, CHAT-014
"Working…" row, Cmd/Ctrl+A select-all in the thread, double/triple click.
