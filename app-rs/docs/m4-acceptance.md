# M4 — ACCEPTANCE.md results

Checked on 2026-12-27, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon). Three layers:

1. **Logic** — `studio_core::media` against the shared fixture
   `chat-media.json` (**53 cases**, 25 new: more `classifyImageSrc` edge cases,
   `chatImageView` = what `ChatImage` shows incl. every placeholder text, and
   `lightboxStep`; the inline logic of `ChatMedia.tsx` is transcribed in
   `tests/unit/chat-image.mjs`, so `npm test` runs the same cases against the
   TypeScript). Markdown image blocks, agent roots, `data:` decoding, the cache's
   eviction order, decoding (PNG, SVG, a 5000 px image scaled to 4096) and
   `host::media` (confinement and the 404 texts) are unit tests.
2. **Engine** — the fake adapter gained `demo-images`: it writes
   `docs/shot.png` and `docs/diagram.svg` into the session folder, returns a
   screenshot image block from a tool call, and replies with markdown images
   that load (file PNG, SVG, `data:`, https) and one per placeholder reason. The
   demo seeds an "M4 images" session (a pasted image + that turn).
3. **Window** — `AGENT_STUDIO_PROBE=media` drives the real window: **15
   checks, all pass** (10 images found, file/SVG/`data:` and tool/pasted images
   decode off-thread, the four placeholder texts are exactly Electron's, the
   https image loads, lightbox opens at image 2 of 6 with the tool caption, → →
   ← ← ← ← wrap, Esc closes, the composer got none of those keys, the cache holds
   the decoded bytes under budget). The cards probe now **32 checks** (3 new for
   the cleared text field) and the composer probe **47** still pass.

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=media ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=cards ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
# screenshots (AGENT_STUDIO_SCREENSHOT_SCROLL=<px up from the end>, _LIGHTBOX=<gallery index>)
AGENT_STUDIO_SESSION="M4 images" AGENT_STUDIO_SCREENSHOT_SCROLL=1810 AGENT_STUDIO_SCREENSHOT=docs/m4-images.png \
  AGENT_STUDIO_SCREENSHOT_DELAY_MS=16000 ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M4 images" AGENT_STUDIO_SCREENSHOT=docs/m4-placeholders.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=16000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M4 images" AGENT_STUDIO_SCREENSHOT_LIGHTBOX=2 AGENT_STUDIO_SCREENSHOT=docs/m4-lightbox.png \
  AGENT_STUDIO_SCREENSHOT_DELAY_MS=16000 ./target/debug/agent-studio-gpui --sandbox --demo
```

![A pasted image in the user bubble, a tool's screenshot under its collapsed card, a project PNG from markdown](m4-images.png)

![Placeholders: "Only https images can load", "Outside the project folder", "Home-relative paths are not supported", "Couldn't load the image (404 ENOENT …)", under the https image](m4-placeholders.png)

![Lightbox: 3 / 6, caption and path, Open file and Reveal, prev/next arrows](m4-lightbox.png)

Not checked: Linux, a real Claude session, an agent session (MEDIA-003 runs
`listAgents` but the sandbox has no agents; `agent_roots` is unit-tested), a
mouse click on the backdrop and the arrow buttons (probes send keys only),
hover tooltips (offscreen screenshots don't show them), IME.

| ID | Result | How checked / notes |
|---|---|---|
| MEDIA-001 Inline images | ✅ (SSH in Phase 3) | Markdown images become their own block (Electron's `<img>` is `display:block`); sources classified by `classify_image_src` (fixture, 28 cases): `data:image/*`, `https:`, files absolute / `file:///` / relative to the session folder, percent-decoded, `?#` stripped, confined to the session folder or an agent folder. Files are read through a `host::media::MediaProvider` (the stand-in for `studio-media://stream` + the workspace provider), so the Phase 3 SSH provider plugs in without touching the view. Max 360 px high / row width, aspect kept. Probe + `m4-images.png`. Step 4 (SSH project) waits for Phase 3. |
| MEDIA-002 Placeholder with reason | ✅ | Image-off icon, alt on its own line, "<reason>: <src>" with the source as tooltip; the classifier's reasons, "No project folder is open", "Couldn't load the image (<status> <body>)" — a failed local read gives the same text the protocol answers in Electron (`404 ENOENT: no such file or directory, stat '<path>'`, `404 Path is outside the project folder`); a web image or undecodable file says just "Couldn't load the image"; `data:` URIs are never echoed. Fixture `chatImageView` + probe (all four texts of step 1) + `m4-placeholders.png`. |
| MEDIA-003 Agent home + allowed folders | ◐ | On selecting an agent session the app asks `listAgents` and adds the agent's home and allowed folders not under the session folder (`agent_roots`, port of `agentRootCovered`) as extra roots, each with its own provider; the most specific root wins (fixture). Not run against a real agent. "Open file" from the lightbox: see MEDIA-006. |
| MEDIA-004 Tool images | ✅ | `tool_image_urls` (fixture): image blocks under the tool card header, visible while the card is collapsed, max 240 px high, alt "<title> — image n"; they join the gallery. Probe + screenshot. |
| MEDIA-005 Lightbox gallery | ✅ | Click any shown image → full-window viewer with every image that can show in chat order (pasted, tool, markdown; blocked and failed ones are placeholders and left out, as in Electron's DOM), "i / n" (only for 2+), caption (alt / title / path) and path, ←/→ and on-screen arrows with wrap-around, Esc / × / backdrop closes. The viewer has its own focus and key context, so the composer never sees the keys (probe). No zoom — Electron has none either. |
| MEDIA-006 Open file / Reveal | ◐ | File images show both buttons; **Reveal** opens the OS file manager for local files (`App::reveal_path`; absent for data/https, and will be absent for SSH providers). **Open file** closes the viewer and logs `[open-file] <path>` until editor tabs exist (Phase 4), like file links. |
| COMP-004 Pasted images (consistency) | ✅ | Unchanged composer thumbnails (M2); the sent prompt's images now show as thumbnails in the user bubble (220 × 220 max, 8 px corners like the composer's) and open the lightbox. |
| PERM-005 cleared text field (M3 bug) | ✅ fixed | Electron's text input sets the value on every change, so a field typed into and cleared is sent as `""` (never typed: absent), keys in first-edit order. The Rust form now records each `InputEvent::Change` the same way instead of reading non-empty fields at submit. Fixture `formValues` (+2 cases) and the cards probe types "ab", deletes it, and the agent receives `{"action":"accept","content":{"question_1_other":""}}`. |
| CHAT-009 (decided) | ✅ | Highlighting in chat code blocks is now the intended behaviour (ACCEPTANCE/FEATURES CHAT-009, PLAN D7). Big blocks (> 200 lines with no streaming resume point, e.g. a finished reply loaded from history) are highlighted on a worker thread: plain text first, colours on the next frame. |

## Loading, decoding, memory

- `crate::images::ImageStore` (a GPUI entity per thread view): the first time
  an image is drawn its job runs on the background executor — decode a
  `data:` URI, download https, or read the file through its root's provider
  (25 MB cap, Electron's `MAX_IMAGE_FILE_SIZE`) — then decodes. Rows showing it
  re-measure when it lands (`ImageLoaded`). Only rows the virtual list draws
  request images, so a long thread loads lazily, like Electron's
  `loading="lazy"`.
- Decoding uses the `image` crate gpui already links (same version and
  formats) for raster images — EXIF orientation applied, scaled down to
  **4096 px** on the long side; animated GIF/WebP go through gpui's decoder
  (frames kept, animated by `img()`); SVG through gpui's resvg renderer at its
  smooth 2× scale. GPUI's own asset cache isn't used (it never forgets).
- Cache: decoded BGRA bytes are counted; above **256 MB** the least recently
  drawn images that haven't been drawn for 2 s are dropped and removed from
  the GPU atlas (`App::drop_image`); they reload if scrolled back to. Failed
  loads are remembered until the session's folders change.

## Crates

No new third-party crate. `image` 0.25 (MIT/Apache-2.0) becomes a direct
dependency of the app with formats gpui already enables — same compiled crate.
New workspace crate `host` (MIT, std only; PLAN §2.1). https images use the
system `curl` (`--proto =https --proto-redir =https`, 20 s, 25 MB); a Rust TLS
client (ureq + rustls) would add roughly 1.5–2.5 MB and a C-compiled crypto
crate (ring or aws-lc), so it's left as a decision — Phase 3's russh brings a
crypto crate anyway.

Binary: release `agent-studio-gpui` **28,725,712 → 29,996,160 bytes (+1.27 MB, +4.4 %)**. No new crate is compiled; the growth is code now reachable: our direct use of the `image` decoders (gpui only reached some of them through its asset loader), `resize`/orientation and the new app/host/core code and 3 icons (not broken down further).
(M3 baseline built from `dbb87fe` with the same toolchain).

## Differences from the Electron app (to confirm)

- Files over 25 MB show "Couldn't load the image (File is too large to display
  (x MB))" — Electron streams any size into the `<img>`.
- Decoded images are capped at 4096 px; the lightbox shows that, not the
  original pixels (no zoom in either app).
- https through `curl` instead of Chromium: no cookies/cache shared with a
  browser; `http:` redirects are refused.
- Images in table cells and headings stay a linked "🖼 alt" text; a list item
  that starts with an image loses its bullet (the image becomes its own block).
- While loading, a small box with a spinner holds the place (Electron shows
  nothing until the browser has the size).
- The "project root" is the session folder (as for file links since M1);
  Electron uses the workspace opened for the session, which is the same folder
  for local sessions.

## Follow-ups

- "Open file" → the editor's image viewer (Phase 4); SSH provider (Phase 3).
- If the user wants no `curl` dependency: ureq + rustls (needs approval).
