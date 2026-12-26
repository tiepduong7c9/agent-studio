# M1 bake-off: chat markdown renderer

Question (PLAN.md §4.4, §5 D2): render the chat thread's markdown with
gpui-component's `TextView` (option A) or with our own renderer — the
`studio_core::markdown` block model drawn by `ui::SelectableText` with a
selection model of our own (option B)?

**Result: B, our own renderer, for the chat thread.** gpui-component stays a
dependency for the things it is good at (D2 stands): the multi-line composer
(M2), the code editor and diff view (Phase 4), lists/trees, dialogs.

## Setup

Both sides draw the same content in the same window size (900×800) on the
same machine (MacBook, Apple Silicon, release build):

- a 5 000-item thread built from the same six markdown samples (paragraphs
  with inline styles and links, nested/ordered/task lists, a table, a fenced
  code block, a quote);
- a long reply (≈ 3.9 KB of markdown) streamed into the last item in 274
  chunks, one every 16 ms, with a frame drawn explicitly after every chunk and
  timed (`window.draw` = render + layout + prepaint + paint);
- the same scripted interaction (`ui::probe`): synthetic mouse events drag from
  item 1000 to item 1002, `cmd-c`, scroll 300 items away, `cmd-c`, scroll back,
  `cmd-c` (the system clipboard is saved and restored).

| | Own renderer (B) | gpui-component 1.1.0 `TextView` (A) |
|---|---|---|
| Command | `cargo run --release -p agent-studio-gpui -- --bench` | `cargo run --release -p bakeoff` |
| Load 5 000 items | model 5.0 ms + rows/markdown 3.9 ms (all items parsed up front) | 0.6 ms (nothing parsed until a row is shown) |
| Per streamed chunk (model + markdown) | p50 0.20 ms, p95 0.37 ms, max 0.51 ms (UI thread; tail re-parse) | p50 0.01 ms (parse runs on its background parser) |
| Frame CPU while streaming | p50 1.73 ms, p95 2.95 ms, max 6.16 ms | p50 0.74 ms, p95 1.18 ms, max 2.19 ms |
| 60 fps budget (16.7 ms) | met with > 5× headroom | met |
| Drag-select across 3 messages, copy | ✅ `Question 500: …⏎⏎a⇥b⏎1⇥2⏎3⇥4⏎⏎Questi` | ✅ `estion 500: …⏎⏎a b⏎1 2⏎3 4⏎⏎⏎Question` |
| Copy while the selected rows are scrolled out of view | ✅ same text | ❌ empty — the selection is dropped |
| Copy after scrolling back | ✅ same text | ❌ empty — not restored |
| Selection painted again after scrolling back | ✅ | ❌ |
| Code block with Copy button | ✅ (ours) | via `.code_block_actions` (replaces the language label) |
| File-path links (CHAT-011/012) from our `file-refs` rules | ✅ the block model carries `Link::File` | only by rewriting the markdown text into links before handing it over |
| Feed a pre-parsed block model | ✅ (it is the input) | ❌ text only (markdown-rs inside) |
| Raw HTML shown as text (CHAT-008) | ✅ | needs `.markdown_raw_html(false)` (renders HTML by default) |
| Extra dependency weight | none (pulldown-cmark, already used) | gpui-component + gpui-base + markdown-rs, lsp-types, notify, rust-i18n, … (bakeoff binary 23 MB vs app 13 MB) |

(⏎ = newline, ⇥ = tab: we copy table cells tab-separated so they paste into a
spreadsheet; `TextView` uses spaces.)

## Why B

1. **Selection must survive virtualisation.** A chat thread is a virtual list:
   rows leave the element tree as soon as they scroll out. gpui-component keeps
   one window-wide selection whose endpoints are *elements*; when the row that
   holds the anchor or the cursor is unmounted, the whole selection is cleared
   and is not restored (by design — see its `stale_participants` /
   `endpoint_departed` handling and the test
   `removing_either_range_endpoint_discards_the_shared_selection`). The probe
   confirms it: copy returns nothing once the rows scroll away. Selecting a long
   answer that is taller than the window — the normal case — needs the
   selection to live in model coordinates `(row, fragment, offset)`, which is
   what `studio_core::selection` does.
2. **The block model has to stay ours.** File links (CHAT-011/012), chat media
   rules (MEDIA-*), code-block actions, Mermaid/HTML placeholders and later
   bookmarks all hang off `studio_core::markdown::Block`, which is pure and
   fixture-tested (G4). `TextView` only takes markdown text; we would have to
   re-encode our decisions into markdown and parse twice.
3. **Performance is not a reason to switch.** gpui-component is faster per
   frame mainly because it parses on a background thread and has no per-row
   selection hit-testing, but our numbers are far inside the budget: < 3 ms per
   frame at p95 and 0.2 ms per streamed chunk with a 5 000-item thread (only
   the tail block is re-parsed — `reparse_tail` — and only the spliced rows are
   re-measured). Moving our parse off-thread is possible later if a single
   reply ever gets huge.
4. **Remount cost.** `TextView` keeps its parsed document in element state, so
   every row that scrolls back into view is re-parsed (twice for < 4 KB:
   synchronously and on the background parser). Our rows keep their blocks in
   the view model.

What A did better and is worth copying later: off-thread parsing for very large
messages, streaming fade-in, and its markdown coverage (footnotes, math) — none
of which are Phase 1 requirements.

## Reproduce

```bash
cargo run --release -p agent-studio-gpui -- --bench   # own renderer: prints [bench] and [probe own renderer]
cargo run --release -p bakeoff                         # gpui-component: prints [bakeoff] and [probe gpui-component]
```

Both open a window for a few seconds and quit on their own. The `bakeoff`
crate exists only for this comparison; it can be deleted once gpui-component
is used for real (M2 composer).
