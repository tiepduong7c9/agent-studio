# Agent Studio — manual acceptance checklist

One test per feature ID in [FEATURES.md](FEATURES.md). Written in UI terms so
the same steps run against the Electron app today and the Rust/GPUI app later.
Where the Rust app deliberately differs (e.g. a web-dependent feature replaced
by a native one), record the decision next to the ID instead of deleting it.

## Setup

- A machine with Claude Code signed in, and at least one local folder that is a
  git repository with a few commits and some uncommitted changes.
- For SSH tests: a Linux host reachable by key, with Node ≥ 18 and npm, and a
  folder (ideally a git repo) on it.
- "Mod" = Cmd on macOS, Ctrl elsewhere. "Ask the agent: …" means type that into a
  session's composer and send it.
- Before a release candidate run `npm test` too (engine contract + logic
  fixtures); the Rust port should run the same fixtures and contract tests.

## Dropped features

SESS-003, SESS-005, ROSTER-015, ROSTER-016 and PROJ-006 are dropped from the
rewrite (marked "DROPPED (not ported)" below). Since 2026-12-28 (PLAN D18) so
are STATUS-003, GIT-001…GIT-006, GIT-008…GIT-010 and TERM-001…TERM-008 (the
user rarely uses them), and since 2026-12-29 (PLAN D21) session tags TAG-001…TAG-004 and the
tag colour palette THEME-004 (the user doesn't use tags; TAG-005 / TAG-006, ticket patterns and
capture badges, stay). Skip them and record them as "Not-ported". In the Rust app, steps
elsewhere that tag a session or look for a tag (button, Tag ▸, gear "Tags", tag icon, search by
tag name) are skipped too.

## How to record a run

Copy the ID list into a sheet with columns: ID · Electron result · Rust result ·
notes. Mark each Pass / Fail / Changed-by-design / Not-ported.

# 1 — App shell, layout and global UI: acceptance tests

Unless stated otherwise, these tests assume the app has at least one local folder that Claude
Code has been used in, so that a session can be started. "Mod" means Cmd on macOS and Ctrl elsewhere.

## Window & title bar

### WIN-001 Main window
1. Launch the app.
   - **Expect:** One window, about 1400×900, with no native OS title bar or frame, titled "Agent Studio", showing the app icon in the taskbar/dock.
2. Try to drag the window edge smaller than 800×500.
   - **Expect:** The window stops shrinking at 800 wide / 500 tall.
3. Resize and move the window, quit, relaunch.
   - **Expect:** The window comes back at the default size (size and position are not remembered).

### WIN-002 Custom window controls
1. Look at the top-right corner in each title bar mode: no session, a session open, the board open.
   - **Expect:** Minimize, maximize and close buttons are always there, with a divider before them.
2. Click maximize, then click it again.
   - **Expect:** The window fills the screen, then returns to its previous size.
3. Click minimize.
   - **Expect:** The window minimizes.
4. Click close.
   - **Expect:** The window closes. On Linux/Windows the app quits; on macOS it stays in the dock (see WIN-015).

### WIN-003 Title bar drag region
1. Press on an empty part of the title bar and drag.
   - **Expect:** The window moves.
2. Press on the session pill, a title-bar button, or the board search box and drag.
   - **Expect:** The window does not move; the control responds normally to clicks/typing.

### WIN-004 Title bar: workspace mode
1. With no session tab open and no folder open, look at the title bar centre.
   - **Expect:** It reads "Agent Studio".
2. Open a local folder (e.g. via the palette's Browse folder… → close the new session tab afterwards so no session is active) and look again.
   - **Expect:** The centre shows the folder name, and hovering it shows the full path.
3. Repeat with a folder on an SSH host.
   - **Expect:** The label is "host · folder" with a remote icon in front.

### WIN-005 Title bar: session pill
1. Open a session's chat.
   - **Expect:** The title bar centre shows a pill: coloured dot, host (e.g. "local") › project folder › avatar, the session title, then a status on the right ("idle · 5m" or similar) and a chevron.
2. Send a prompt.
   - **Expect:** While Claude works, the status reads "running". When a permission prompt appears, it reads "needs you".
3. Hover the pill.
   - **Expect:** The tooltip shows the session name, its folder and "— switch session (Ctrl+E)".
4. Click the pill.
   - **Expect:** The session switcher opens.
5. Right-click the pill and choose Rename, type a new name, press Enter.
   - **Expect:** The title becomes an inline text box. After Enter the pill shows the new name. Pressing Escape instead keeps the old name.
6. Mark the session unread from its menu.
   - **Expect:** A small mail icon appears in the pill.

### WIN-006 Title bar: session actions
1. With a session open, look right of the pill.
   - **Expect:** In order: links, tag, pin, roster toggle, maximize, "…" (more actions), then the window controls. (Rust app: no tag button, D21.)
2. Click Pin.
   - **Expect:** The icon fills and its tooltip changes to "Unpin". Click again to unpin.
3. Click "…".
   - **Expect:** The same session menu as right-clicking the pill opens under the button.

### WIN-007 Roster toggle with needs-you badge
1. Click the roster toggle (panel-right icon) in the title bar.
   - **Expect:** The sessions roster on the right disappears and the button is no longer highlighted.
2. While the roster is hidden, get a *different* session into a needs-you state (e.g. waiting for permission).
   - **Expect:** A number badge appears on the toggle, and the tooltip says "Show the sessions roster — 1 needs you".
3. Quit and relaunch.
   - **Expect:** The roster is still hidden.

### WIN-008 Title bar: sessions board mode
1. Press Mod+Space.
   - **Expect:** The title bar shows "Agent Studio › Sessions" on the left, a search box in the centre, filters and a blue "+ New" button on the right, then the window controls.
2. Click "+ New".
   - **Expect:** The command palette opens directly on "New Session" with the list of folders.

### WIN-009 Side-panel toggle button
1. Click the left-most title bar button.
   - **Expect:** The docked side panel (Explorer etc.) hides and the icon changes to its "off" variant. Click again to bring it back.
2. Hide the panel, quit and relaunch.
   - **Expect:** The panel is visible again (not remembered).

### WIN-010 Running strip: lanes and visibility
1. Start two sessions. Prompt one so it works for a while, and make the other wait for permission.
   - **Expect:** Under the title bar, a strip shows "Needs you 1" with one card, a separator, then "Running 1" with one card. The strip is amber.
2. Approve the permission so that only the working session remains active.
   - **Expect:** The strip shows only "Running 1" and turns blue.
3. When nothing is running, open session A, then session B.
   - **Expect:** A grey "Recent" group on the right shows A (not B, which is on screen), up to 3 cards.
4. Open the board (Mod+Space).
   - **Expect:** The strip appears only if something needs you, and has no Recent group.
5. Start an agent task session that ends up needing attention.
   - **Expect:** It does not get a card in the strip's Needs you lane.

### WIN-011 Running strip: cards
1. Hover a needs-you card.
   - **Expect:** The tooltip shows name, title, "host › project — needs approval" (or exited / done).
2. Read the card.
   - **Expect:** It shows an avatar, the character name and a muted reason such as "Needs approval · <title>".
3. Click the card while the board is open.
   - **Expect:** The board closes and that session's chat opens.
4. Right-click a card and choose Rename.
   - **Expect:** The card turns into an inline text box. Enter saves.

### WIN-012 Running strip: overflow
1. Have several running sessions plus recent ones. Make the window narrow.
   - **Expect:** Recent cards shrink, then disappear one by one from the oldest, then the whole Recent group disappears. Running and needs-you cards stay.
2. With lanes overflowing, scroll the mouse wheel vertically over the strip.
   - **Expect:** The lanes scroll sideways.

### WIN-013 External links open outside the app
1. In a chat, click a plain http link in an assistant message.
   - **Expect:** The app stays put. The link opens in a new window of the system browser.
2. Click a link that opens a new window (`target=_blank`).
   - **Expect:** Same: it opens in the system browser; no new app window appears.

### WIN-014 Native link context menu
1. Right-click a hyperlink in a chat message.
   - **Expect:** A native menu shows "Open in System Browser", "Open in New Window" and "Copy Link". Rust app: the same items in a menu drawn by the app (not native) — intended behaviour (D9, decided 2026-12-27).
2. Choose Copy Link, then paste somewhere.
   - **Expect:** The URL is pasted.
3. Right-click plain text (not a link).
   - **Expect:** This native menu does not appear.

### WIN-015 App lifecycle
1. On Linux/Windows, close the window.
   - **Expect:** The app process exits.
2. On macOS, close the window.
   - **Expect:** The app stays in the dock. Clicking the dock icon opens a new window.
3. Launch the app a second time while it is running.
   - **Expect:** A second instance starts (there is no single-instance lock). Note this as current behaviour.

### WIN-016 App identity and data location
1. On macOS, open the app menu.
   - **Expect:** It shows "About Agent Studio", "Hide Agent Studio", "Quit Agent Studio".
2. On macOS, check `~/Library/Application Support/agent-studio`.
   - **Expect:** App data (including localStorage) lives there, not under "Agent Studio".
3. On GNOME/Wayland with the packaged app installed, look at the dock.
   - **Expect:** The Agent Studio icon is shown (not a generic one).

### WIN-017 Application menu
1. On macOS, open the menu bar while the app is focused.
   - **Expect:** The standard app menus are present: app menu, Edit, View, Window.
2. On Linux, look for a menu bar.
   - **Expect:** None is visible in the window.

### WIN-018 Open a folder at launch
1. Launch with `STUDIO_OPEN_PATH=/path/to/existing/folder`.
   - **Expect:** That folder is open as a workspace (e.g. it appears first in the palette's New Session list, and Explorer shows it when no session is active).
2. Launch with `STUDIO_OPEN_PATH=/does/not/exist`.
   - **Expect:** A red error banner explains that the folder couldn't be opened.

### WIN-019 Dev-only launch flags
1. In a dev build, launch with `STUDIO_SCREENSHOT=/tmp/shot.png`.
   - **Expect:** After about 4 seconds the app writes /tmp/shot.png and quits.
2. Add `STUDIO_CLICK='.activity-bar-item'`.
   - **Expect:** The screenshot shows the result of clicking that element.
3. Repeat step 1 with a packaged build.
   - **Expect:** Nothing happens; the app runs normally.

## Navigation & layout

### NAV-001 Overall window layout
1. Open a session with Explorer visible.
   - **Expect:** From top to bottom: title bar, running strip (if any), panels, status bar. Panels from left to right: activity bar, Explorer, editor tabs/chat, roster.
2. Open a terminal tab, then press Mod+Space to open the board, then close it.
   - **Expect:** The board covers the panels. After closing it, the terminal still shows its earlier output.
3. Open the board.
   - **Expect:** The roster is not shown while the board is open.

### NAV-002 Activity bar
1. Look at the far-left strip.
   - **Expect:** From top to bottom: board icon, separator, Explorer, Source Control, Skills, MCP Servers. A gap follows, then the theme (sun/moon) icon and the gear.
2. Get one session into a needs-you state.
   - **Expect:** A "1" badge appears on the board icon, and its tooltip mentions "1 needs you".
3. Maximize the editor.
   - **Expect:** The activity bar disappears.

### NAV-003 Activity view click behaviour
1. With Explorer showing, click the Explorer icon.
   - **Expect:** The side panel hides.
2. Click Source Control.
   - **Expect:** The panel shows with title "Source Control".
3. Open the board, then click Skills.
   - **Expect:** The board closes and the panel shows Skills.
4. Select Source Control, then quit and relaunch.
   - **Expect:** Explorer is selected again.

### NAV-004 Manage (gear) menu
1. Click the gear.
   - **Expect:** A menu opens to the right of it with: New Agent…, separator, Skills, Tags, Characters, Ticket Patterns, Remote Hosts, separator, About. (Rust app: no Tags, D21.)
2. Click each item in turn.
   - **Expect:** The matching dialog opens; About shows the version (UI-006).

### NAV-005 Side panel header and filter
1. In Explorer, look at the header.
   - **Expect:** Title "Explorer", with Search, Refresh and Collapse All buttons.
2. Switch to Source Control, then Skills, then MCP.
   - **Expect:** Source Control has Search and Collapse All. Skills has Search and Refresh. MCP has only Search.
3. Click Search in Explorer and type a name.
   - **Expect:** A filter row appears with placeholder "Filter files", and the tree narrows to matches. An × clears the text.
4. Press Escape.
   - **Expect:** The filter row closes and the filter is cleared.
5. Type a filter, then switch views.
   - **Expect:** The filter is gone in the new view.
6. With no folder or session, open Explorer.
   - **Expect:** "No project open".

### NAV-006 Side panel follows the active tab's workspace
1. Open two sessions in different folders. Switch between their chats.
   - **Expect:** Explorer shows the folder of the session on screen.
2. From session A, open a terminal tab.
   - **Expect:** Explorer still shows session A's folder.
3. Start a session in a folder that was never opened as a workspace.
   - **Expect:** Explorer shows that session's folder.

### NAV-007 Resizable panels
1. Drag the handle between Explorer and the editor.
   - **Expect:** The handle highlights and the cursor becomes ↔. The panel stops at about 170px minimum and 40% of the window width maximum.
2. Drag the handle left of the roster.
   - **Expect:** The roster resizes between 160px and a third of the window.
3. Quit and relaunch.
   - **Expect:** The roster keeps its width. Explorer returns to the default width (~340px).

### NAV-008 Maximize editor
1. With a session open, click Maximize in the title bar.
   - **Expect:** The activity bar, side panel and roster hide. The button now says "Restore panels".
2. Click it again.
   - **Expect:** The panels return.
3. Double-click an editor tab.
   - **Expect:** Maximize toggles.
4. While maximized, close all tabs.
   - **Expect:** The panels return automatically.

### NAV-009 Sessions board toggle
1. Press Mod+Space twice.
   - **Expect:** The board opens, then closes.
2. With the board open, pick a session in the session switcher (Mod+E).
   - **Expect:** The board closes and the chat opens.

### NAV-010 Quick Open
1. With a session open, press Mod+P.
   - **Expect:** A picker shows "Loading…" briefly, then a file list with placeholder "Search files by name".
2. Type part of a filename.
   - **Expect:** Matching files are listed with the matched letters highlighted, filename hits first, and each row shows the file's folder.
3. Use Down/Up then Enter.
   - **Expect:** The file opens in a normal (not italic/preview) tab and the picker closes.
4. Type nonsense.
   - **Expect:** "No matching files".
5. Press Mod+P again while open, or click outside.
   - **Expect:** It closes.

### NAV-011 Command palette
1. Press Mod+Shift+P.
   - **Expect:** A picker with placeholder "Type a command" lists New Session, Go to Session (only if any sessions exist) and Open Sessions Board.
2. Type "board" and press Enter.
   - **Expect:** The palette closes and the board opens.
3. Reopen it, choose Go to Session.
   - **Expect:** The session switcher opens.
4. Type "zzzz".
   - **Expect:** "No matches".

### NAV-012 Command palette: New Session target picker
1. Open the palette and choose New Session.
   - **Expect:** A "New Session" crumb appears. The list shows open folders first, then known projects, then folders of running sessions, each with a "Local"/host badge, then "Browse folder…" for Local and for each connected host.
2. Type part of a host name.
   - **Expect:** Projects on that host are listed even though the name isn't in their label.
3. Choose a project.
   - **Expect:** A new session starts there and its chat opens.
4. Reopen New Session, press Backspace on the empty query.
   - **Expect:** Back to the command list.
5. On the board, use a host column's New session action.
   - **Expect:** The crumb reads "New Session on <host>" and only that host's folders and its Browse row are listed. Press Escape, then reopen New Session from the command list: all hosts are shown again.
6. Choose "Browse folder…" (Local).
   - **Expect:** A native folder picker opens. Picking a folder starts a session in it.
7. Choose "Browse folder…" for a remote host.
   - **Expect:** A remote folder picker opens in place.

### NAV-013 Session switcher
1. Press Mod+E with several sessions.
   - **Expect:** A list of sessions, most recently active first, each with avatar, title, project and host.
2. Type part of a project folder name.
   - **Expect:** Sessions in that folder are listed.
3. For a session whose chat mentions a PR (e.g. #4002), type "4002".
   - **Expect:** That session is at the top with a "#4002" badge. "4102" does not match it.
4. Press Enter.
   - **Expect:** That session's chat opens.
5. With no sessions, press Mod+E.
   - **Expect:** "No open sessions".

### NAV-014 Global keyboard shortcuts
1. Put the caret in a code editor and in the chat composer, and in each press Mod+P, Mod+Shift+P, Mod+E and Mod+Space.
   - **Expect:** Each opens its picker or the board. The editor does not insert text or show suggestions.
2. Press Mod+Alt+P.
   - **Expect:** Nothing app-level happens.
3. Open a context menu and press Escape.
   - **Expect:** It closes.

### NAV-015 New untitled file
1. With a session open, press Mod+N twice.
   - **Expect:** Tabs "Untitled-1" and "Untitled-2" open with empty editors.
2. With no folder or session open, press Mod+N.
   - **Expect:** Red banner "Open a folder before creating a new file."

### NAV-016 Save / Save As
1. Edit a file and press Mod+S.
   - **Expect:** The dirty marker on its tab disappears and the file on disk is updated.
2. Open a file without editing it and press Mod+S.
   - **Expect:** Nothing is written; the file's modified time is unchanged.
3. In Untitled-1 type text, press Mod+S.
   - **Expect:** A "Save As" dialog asks for a path relative to the workspace.
4. Enter `notes/todo.md` and press Save.
   - **Expect:** The tab becomes "todo.md" and Explorer shows the new file without a manual refresh.

### NAV-017 Cross-component "open session" routes
1. In an agent chat, click "Open task" on a task-update card.
   - **Expect:** The task session's chat opens.
2. In an HTML preview, click a link to another project file.
   - **Expect:** That file opens in its own tab.

### NAV-018 "Seen" tracking
1. While viewing session B, let session A finish a turn.
   - **Expect:** A shows as "Done" (needs you).
2. Open session A's chat.
   - **Expect:** A's done marker disappears from the strip and roster.
3. With A's chat on screen, switch to another app, let A finish another turn, then come back to Agent Studio.
   - **Expect:** A's done marker clears when the window regains focus.

## Global UI

### UI-001 Error banner
1. Try to reconnect an unreachable SSH host (or another action that fails).
   - **Expect:** A red strip appears under the running strip with the error text and an ×.
2. Trigger a second, different error.
   - **Expect:** The banner text is replaced (only one banner).
3. Click ×.
   - **Expect:** The banner disappears.

### UI-002 Toasts
1. Trigger a toast (e.g. a git branch switch that fails, or a file tree operation error).
   - **Expect:** A card appears bottom-right above the status bar.
2. Wait 12 seconds.
   - **Expect:** It disappears by itself.
3. Trigger a toast with long output.
   - **Expect:** A "Details" button opens a dialog with the full text in a scrollable block and a Close button.
4. Trigger several toasts.
   - **Expect:** They stack vertically; each × dismisses only its own.

### UI-003 Context menu
1. Right-click a session in the roster near the bottom-right edge of the window.
   - **Expect:** The menu opens fully inside the window.
2. Hover a row with a › arrow.
   - **Expect:** A submenu opens to the right, or to the left if there's no room.
3. Look at a disabled item.
   - **Expect:** It is greyed out and clicking it does nothing.
4. Press Escape, or click outside.
   - **Expect:** The menu closes.

### UI-004 Prompt dialog
1. Rename a file `report.final.md` from Explorer.
   - **Expect:** A dialog opens with the input focused and "report.final" selected (not ".md").
2. Clear the input.
   - **Expect:** The submit button is disabled; Enter does nothing.
3. Type "  new.md  " and press Enter.
   - **Expect:** The file is renamed to "new.md" (trimmed).
4. Reopen and press Escape, or click outside.
   - **Expect:** The dialog closes without changes.

### UI-005 Confirm and error dialogs
1. Delete a file from Explorer (or another action that asks for confirmation).
   - **Expect:** A dialog with the message, optional detail, Cancel and a confirm button. The confirm button is focused and red for destructive actions.
2. Click outside the dialog.
   - **Expect:** It cancels.
3. Cause an operation error that uses the error dialog.
   - **Expect:** A dialog titled "Operation failed" with an error icon, the message and OK.

### UI-006 About dialog
1. Gear → About.
   - **Expect:** "Agent Studio", "Version x.y.z" matching the app's release version, the description line, the Vecteezy credit, and OK.

### UI-007 Root error boundary
1. (Dev) Force a render error at the app root.
   - **Expect:** Instead of a blank window: "Agent Studio hit an unexpected error.", the message, and "Try again" and "Reload" buttons.
2. Click Reload.
   - **Expect:** The window reloads to the normal UI.

### UI-008 Inline error boundary for editor tabs
1. (Dev) Make one tab's view throw while rendering.
   - **Expect:** Only that pane shows "This view failed to render." with the message and "Try again". The rest of the app keeps working.
2. Switch to another tab and back.
   - **Expect:** The other tab renders. The crashed one retries on return.

### UI-009 Stray file drop guard
1. Drag a file from the OS onto the chat area or the status bar and drop it.
   - **Expect:** Nothing happens; the app does not navigate away or open the file.
2. Drop a file onto a folder in Explorer.
   - **Expect:** It uploads/copies there as normal.

## Theming

### THEME-001 Colour theme picker
1. Click the sun/moon icon in the activity bar.
   - **Expect:** A menu beside it lists "Light Modern" and "Dark Modern", with a ✓ on the current one.
2. Choose Dark Modern with a code file open.
   - **Expect:** The whole UI, the code editor included, turns dark immediately, without a reload. Reopening the menu shows the ✓ on Dark Modern.

### THEME-002 Theme persistence and startup
1. On a fresh profile, launch.
   - **Expect:** Light Modern.
2. Choose Dark Modern, quit and relaunch.
   - **Expect:** The app starts dark with no light flash of the main UI.

### THEME-003 VS Code colour resolution
1. In each theme, compare lists, menus, inputs, buttons and the editor syntax colours (Source Control's git decorations: dropped with GIT-001, D18) against VS Code's own Light Modern / Dark Modern.
   - **Expect:** The colours match VS Code (selection backgrounds, muted description text, keywords/strings/comments).
2. Look at native form controls and scrollbars.
   - **Expect:** They follow the theme's light/dark scheme.

### THEME-004 Session tag colour palette — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-29, user doesn't use tags (PLAN D21). Not run against the Rust app; record it as "Not-ported".
1. Tag sessions with each of the nine tag colours. View them in Light Modern, then Dark Modern.
   - **Expect:** In light, each tag colour is a darker shade and clearly readable on the light sidebar. In dark, they are the brighter originals.

## Persistence & view prefs

### PREF-001 View-preferences store
1. Pin a session, mark another unread, tag a third, set Source Control to tree view, hide the roster and resize it. Quit and relaunch.
   - **Expect:** All of these are still in place.

### PREF-002 Pinned-session metadata cache
1. Pin a session on an SSH host. Quit, make the host unreachable, relaunch.
   - **Expect:** The pinned session still shows by name, dimmed, with a way to reconnect, rather than vanishing.
2. Unpin it while the host is offline.
   - **Expect:** It disappears.

### PREF-003 Last-viewed recency list
1. View sessions A, B, C, D in that order, then stay on D.
   - **Expect:** Recent shows C, B, A (newest first, max 3).
2. Quit and relaunch, then open D.
   - **Expect:** Recent still reflects the viewing order from before the restart.

### PREF-004 Safe pruning
1. Pin a session on an SSH host. Quit. Relaunch while the host is slow or unreachable.
   - **Expect:** The pin is not lost. Once the host reconnects, the session is still pinned.
2. Kill (delete) a pinned, tagged session while all hosts are connected.
   - **Expect:** Its chat tab closes. After a restart there is no trace of its pin or tag, and it is gone from Recent.

### PREF-005 What persists across restarts
1. Open several file tabs, a terminal, widen Explorer, select Skills, open the board, maximize, type a draft in the composer. Quit and relaunch.
   - **Expect:** None of these are restored: no tabs, default Explorer width, Explorer selected, board closed, not maximized, draft gone. Theme, pins, tags, characters, ticket patterns' captures and bookmarks are kept.

## Notifications & badge

### NOTIF-001 "Finished" OS notification
1. Send a long prompt, then switch to another app before it finishes.
   - **Expect:** When the turn ends, an OS notification titled with the session name says "Finished responding."
2. Repeat but keep Agent Studio focused (even viewing another session).
   - **Expect:** No OS notification.

### NOTIF-002 "Waiting" OS notification
1. Send a prompt that needs a permission. Switch to another app before the prompt appears.
   - **Expect:** A notification says "Waiting for your input."
2. Quit while a session is waiting, relaunch with another app focused.
   - **Expect:** No notification fires for that already-waiting session.

### NOTIF-003 Notification click
1. Minimize Agent Studio, and wait for a session notification.
2. Click the notification.
   - **Expect:** The window is restored and focused, that session's chat is open, and any other Agent Studio notifications disappear.

### NOTIF-004 Auto-dismiss on return
1. Get two notifications while in another app. Don't click them; alt-tab back to Agent Studio.
   - **Expect:** Both notifications disappear from the screen/notification area.

### NOTIF-005 Dock / launcher badge
1. Get two sessions into needs-you (one waiting, one finished unseen).
   - **Expect:** The dock icon shows "2".
2. View both sessions.
   - **Expect:** The badge clears.
3. Snooze a waiting prompt on the board.
   - **Expect:** The count drops by one.

## Status bar

### STATUS-001 Status bar layout and plan label
1. Signed in with a Claude subscription, look at the bottom-left.
   - **Expect:** "Claude Pro" / "Claude Max" (matching the plan) sits under the activity bar/side panel.
2. Resize the side panel.
   - **Expect:** The branch item stays aligned with the editor column's left edge.

### STATUS-002 Branch indicator
1. Open a session in a git repo.
   - **Expect:** The status bar shows a branch icon and the branch name.
2. Run `git checkout -b test` in a terminal.
   - **Expect:** Within about 5 seconds the status bar shows "test".
3. Click the branch.
   - **Expect:** The branch switcher opens.
4. Open a session in a non-git folder.
   - **Expect:** No branch item.

### STATUS-003 Graph and Terminal buttons — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click "Graph".
   - **Expect:** A "Git Graph" tab opens. Clicking again focuses the same tab.
2. Click "Terminal" twice.
   - **Expect:** Tabs "Terminal" and "Terminal 2" open in the workspace root.

### STATUS-004 Usage summary button
1. Look at the usage button.
   - **Expect:** "email · ● 5h N% · 7d M%". A long email is shortened with "…" but keeps "@domain".
2. With a login over 75% in any window.
   - **Expect:** The dot is amber; over 90% it is red.
3. Switch to a session running on a different Claude account.
   - **Expect:** The email and numbers change to that account's.
4. Offline / no data.
   - **Expect:** "Usage —" (or "Usage…" while loading).

### STATUS-005 Usage popover
1. Click the usage button.
   - **Expect:** A popover above it titled "Subscription usage" with the email. It has bars for Session (5h) and Weekly (7d) (plus Opus/Sonnet if present), each showing a percentage and "Resets in …".
2. Click elsewhere.
   - **Expect:** It closes.

### STATUS-006 Usage threshold toasts
1. Let a login's usage cross 50%.
   - **Expect:** An amber toast says "Claude usage … has reached 5x% of the <window> limit."
2. Cross 75%.
   - **Expect:** A red toast. No repeat toasts until usage drops below the band and climbs again.

### STATUS-007 Transfer indicator
1. Upload a large file into a remote folder via Explorer.
   - **Expect:** Bottom-right shows an upload cloud and "filename NN%", rising to 100% and then disappearing.
2. Start two transfers.
   - **Expect:** The latest one is shown with "(+1)".

## Pure logic worth unit-testing

| File | Function | What it does | Relative imports |
|---|---|---|---|
| `src/renderer/src/fuzzy.ts` | `fuzzyMatch(query, path)` | Case-insensitive best-alignment subsequence match with consecutive/start/boundary bonuses; slash-free queries try the basename first (+1000). Returns score + positions or null. | none |
| `src/renderer/src/recent-sessions.ts` | `stampViewed(lastViewed, sid, now)` | Sets sid's timestamp and keeps only the newest `LAST_VIEWED_KEEP` (30). | type-only (`shared/acp`) |
| `src/renderer/src/recent-sessions.ts` | `pickRecent(sessions, lastViewed, exclude, activity, limit=3)` | Viewed sessions newest-first, then never-viewed ones by activity, skipping excluded ids, capped at limit. | type-only |
| `src/renderer/src/workspace.ts` | `sessionInWorkspace(s, ws)` | Same host and cwd at/below the workspace root (trailing slashes ignored). | type-only |
| `src/renderer/src/workspace.ts` | `workspaceForSession(s, workspaces)` | The most specific (longest root) matching workspace, or null. | type-only |
| `src/renderer/src/workspace.ts` | `hostKeyForSession(s)`, `normRoot(p)`, `groupKey(host, cwd)` | `ssh:<host>`/`local`; strips trailing slashes (root stays `/`); `host\nroot` group key. | type-only |
| `src/renderer/src/needs-you.ts` | `laneOf(s, done, seenExited)` | Lane: waiting → needs; non-task done or unseen exit → needs; working → running; schedule → scheduled; else idle. | type-only |
| `src/renderer/src/needs-you.ts` | `laneFor`, `isSnoozed`, `needsYou`, `needsYouList`, `isAgentTask` | Attention-aware lane/needs-you helpers (snoozed waiting prompts excluded). Drive the strip, the badge and NOTIF-005. | type-only |
| `src/renderer/src/needs-you.ts` | `markViewed(a, sid, sessions)` | Clears done and marks an exited session seen. | type-only |
| `src/renderer/src/needs-you.ts` | `applySessions(a, prev, sessions, viewing, now)` | Folds a new session list into attention state: working→idle marks done unless watched; a new turn clears done; un-exit/un-wait clear seenExited/snooze; the watched session ends up seen. | type-only |
| `src/renderer/src/needs-you.ts` | `pruneAttention(a, live)` | Drops attention entries for dead sessions (returns the same object if unchanged). | type-only |
| `src/renderer/src/session-format.ts` | `relTime(ms)`, `sessionActivity(s)`, `projectLabel(cwd)`, `hostLabel(host)` | "now/5m/3h/2d" (uses `Date.now`, inject the clock in tests); `lastAttachedAt‖createdAt`; folder basename; hostname after `@` or "local". | `./workspace` |
| `src/renderer/src/acp/usage-store.ts` | `usageKey(host, accountId)`, `hostKey(host)` | `''`/`user@host`, plus `#accountId`. | none (module imports zustand) |
| `src/renderer/src/acp/usage-store.ts` | `usageTargetOf(session, fallbackHost)` | Session's host+account, or the fallback host's own login. | none (zustand in module) |
| `src/renderer/src/acp/usage-store.ts` | `shortEmail(email, max=24)` | Truncates with "…", keeping `@domain` when it fits. | none (zustand in module) |
| `src/renderer/src/acp/usage-store.ts` | `peakUtil(u)`, `peakWindowLabel(u)` | Max utilisation across 5h/7d/Opus/Sonnet windows; label of the peak window. | none (zustand in module) |
| `src/renderer/src/theme/tokens.ts` | `toMonacoRules(tokenColors)` | Maps a VS Code theme's TextMate tokenColors to Monaco Monarch token rules. | type-only (`./types`) |
| `src/renderer/src/theme/resolve.ts` | `resolveThemeVariables(manifest)` | Resolves every registered colour for a theme into `--vscode-*` vars (golden-file test candidate). | `./registry` (monaco registry, side-effect imports) |
| `src/renderer/src/components/highlight.tsx` | `highlightMatch(text, positions)` | Splits text into plain/highlighted runs (React nodes; port as runs). | none |

Not exported, but worth extracting for shared tests:
- `StatusBar.tsx`: `level(pct)` (≥90 danger, ≥75 warn), `fmtResets(iso)` ("Resets now / in Nm / Nh / Nd"), `fmtBytes(n)`, `planLabel(t)` ("Claude Pro").
- `TitleBar.tsx`: `sessionStatus(s, done)` (pill status precedence). `RunningBar.tsx`: `reasonOf(s, done)`.
- `App.tsx`: `clampWidth(w)` (170..40% window), `clampRosterWidth(w)` (160..⅓ window), and the Untitled-N numbering in `newFile`.
- `ErrorBoundary.tsx`: `keysChanged(a, b)`.
- `acp/usage-warnings.ts`: the band logic (thresholds [75, 50], warn once per band, re-arm below).
- `view-prefs-store.ts`: `pruneSessions` / `togglePin` / `hideSession` reducers and the v2 `migrate`.
# Sessions, roster, board, agents, accounts — acceptance tests

Preconditions unless stated: the app is running with the local engine connected, at
least one folder with Claude history on this machine, and (where noted) one SSH host
connected. "Session menu" = right-click on a roster row or board card.

### SESS-001 Start a new session from the New Session picker
1. Click "New session" in the title bar.
   - **Expect:** a picker lists open folders first, then discovered projects, then folders of live sessions, then "Browse folder…" (Local) and one per connected host; each item shows a host badge.
2. Pick a discovered project.
   - **Expect:** a new chat tab opens for a new session in that folder; the session appears on the board under its host column.
3. Open the board, open a remote column's "…" menu, choose "New session here".
   - **Expect:** the picker lists only that host's folders and its own "Browse folder…".

### SESS-002 Browse a folder to start a session
1. Open the New Session picker, choose "Browse folder…" (Local), pick a folder.
   - **Expect:** the folder is opened as a workspace and a chat for a new session in it opens.
2. Repeat but cancel the native dialog.
   - **Expect:** no session is created.
3. With a host connected, choose its "Browse folder…" and pick a remote folder.
   - **Expect:** a session starts on that host in that folder.

### SESS-003 New-session pane with first prompt (dormant) — DROPPED (not ported)
**SKIP — dropped, not ported.** Not run against the Rust app; in the Electron app it is unreachable from the UI. Record it as "Not-ported".
1. Look for any UI that opens a "New session in … with Agent" pane.
   - **Expect:** none is reachable in the current build (if a future build exposes it: typing text and pressing Enter creates a session, opens its chat, closes the pane and sends the text as first prompt; with no folder the field reads "Open a folder to start" and is disabled).

### SESS-004 Open a session's chat
1. With the board open, click a card.
   - **Expect:** the board closes and the session's chat tab is in front.
2. Click the same session in the roster again.
   - **Expect:** the existing tab is focused; no duplicate tab.
3. Start a session elsewhere, switch to another app until it finishes, click the OS notification.
   - **Expect:** the window comes forward with that session's chat open.

### SESS-005 Resume a past conversation from disk history — DROPPED (not ported)
**SKIP — dropped, not ported.** Not run against the Rust app; in the Electron app it is unreachable from the UI. Record it as "Not-ported".
1. (Only with the legacy sidebar enabled.) Click a history row in Recent.
   - **Expect:** a new live session named after the conversation opens with the old conversation loaded; the history row disappears (now backed by a live session).

### SESS-006 Session context menu
1. Right-click a plain local session card.
   - **Expect:** items in order: Pin, Mark as unread, Tag ▸, Character ▸, separator, Rename, Regenerate title, Restart session, Make Controller Session, separator, Delete Session. (Rust app: no Tag ▸, D21.)
2. Right-click an agent's front chat.
   - **Expect:** also "Agent settings…" and "Delete agent…" after Character.
3. Right-click an agent task session.
   - **Expect:** "Agent settings…" but no "Delete agent…".
4. Right-click a remote session.
   - **Expect:** no controller item.
5. Click a menu item on a board card.
   - **Expect:** the session does not open as a side effect.

### SESS-007 Rename a session inline
1. Session menu → Rename; type "  New name  "; press Enter.
   - **Expect:** the title becomes "New name" everywhere (card, roster, title pill).
2. Rename again, type something, press Escape.
   - **Expect:** title unchanged.
3. Rename, clear the field, click elsewhere.
   - **Expect:** title unchanged.
4. After a manual rename, send a prompt in that session.
   - **Expect:** the title is not replaced by a generated one.

### SESS-008 Regenerate a session title
1. Session menu → Regenerate title.
   - **Expect:** status shows "generating title…", the menu item is disabled meanwhile, then a new title appears.
2. Rust app only: Regenerate title on a session where the engine returns no title (e.g. an empty conversation).
   - **Expect:** a warning toast "Couldn't generate a title"; the title is unchanged (Electron shows nothing — the toast is intended, D9, decided 2026-12-27).

### SESS-009 Restart a session
1. Session menu → Restart session on an idle session.
   - **Expect:** status shows "restarting…", then the conversation reloads with its history intact.
2. Restart during a running turn.
   - **Expect:** the in-flight turn is dropped; the session becomes idle with the history reloaded.

### SESS-010 Controller session role
1. Session menu → Make Controller Session on local session A.
   - **Expect:** A shows a network badge (tooltip "Controller session: can see and drive other sessions") and reloads.
2. Make local session B controller.
   - **Expect:** B has the badge, A no longer does.
3. Session menu on B → Remove Controller Role.
   - **Expect:** no session has the badge.

### SESS-011 Delete (kill) a session
1. Session menu → Delete Session.
   - **Expect:** dialog "Delete this session?" with "This permanently ends the agent for “<name>”." and a red Delete button.
2. Click Cancel.
   - **Expect:** nothing changes.
3. Repeat and click Delete.
   - **Expect:** the session disappears from board/roster and its chat tab closes; any pin/tag on it is gone after restart.

### SESS-012 Live session list across hosts
1. Start the app with a local and a remote session existing.
   - **Expect:** both appear, each under its host column on the board.
2. Start a session from another client of the same engine.
   - **Expect:** it appears without a manual refresh.
3. Leave a session idle until the engine suspends it.
   - **Expect:** it shows "Suspended"; opening it resumes it.

### SESS-013 Prune local state for gone sessions
1. Pin and tag a session on a remote host. Quit the app, make the host unreachable, restart.
   - **Expect:** the pinned session still shows as an offline pin; its pin is kept.
2. Delete a pinned, tagged local session, restart the app.
   - **Expect:** no leftover pin tile or tag remains for it.

### SESS-014 OS notifications for background sessions
1. Send a prompt, switch to another app before it finishes.
   - **Expect:** a notification "<session name>" / "Finished responding.".
2. Trigger a permission prompt while the app is in the background.
   - **Expect:** a notification "Waiting for your input.".
3. Repeat step 1 with the app focused.
   - **Expect:** no notification.
4. Return to the window with notifications on screen.
   - **Expect:** they are dismissed.

### ROSTER-001 Roster panel: show/hide and width
1. Click the roster toggle in the title bar.
   - **Expect:** the roster hides; when another session needs you the toggle shows a count badge.
2. Show it, drag its sash far left and far right.
   - **Expect:** width stops at 160px minimum and one third of the window maximum.
3. Restart the app.
   - **Expect:** visibility and width are as left.
4. Open the board or maximize the editor.
   - **Expect:** the roster is not shown.

### ROSTER-002 "Open the board" shortcut
1. Click "Open the board" at the top of the roster.
   - **Expect:** the board opens.

### ROSTER-003 Needs you section
1. Have no session needing you.
   - **Expect:** "Nothing waiting on you." under the shortcut.
2. Make two sessions wait for approval.
   - **Expect:** "Needs you 2" lists both in session-list order; switching between them doesn't reorder them.
3. Snooze one with "Later" on the board.
   - **Expect:** it drops out of the roster's Needs you.

### ROSTER-004 Scheduled section
1. In a session run `/loop 10m <something>` and let it go idle.
   - **Expect:** it appears under "Scheduled" with status like "Looping · next in 10m"; hovering shows "Looping — next check in 10m…".

### ROSTER-005 Team section grouped by character
1. Assign character "Mia" to two sessions and "Bo" to one.
   - **Expect:** Team lists Mia's two sessions together and Bo's separately; the group with the most recent activity is first.
2. Create an agent and close its front chat.
   - **Expect:** it still appears in Team as a not-running row; the Team count includes it.
3. Click "+" on the Team header.
   - **Expect:** the New agent dialog opens.

### ROSTER-006 Agent tasks nested under their agent
1. Have an agent start a task session.
   - **Expect:** the task is indented under the agent with a smaller avatar, titled without the "<Agent> · " prefix.
2. Make the agent's front chat wait for approval.
   - **Expect:** the front chat moves to Needs you, and in Team a header "<Agent> · ↑ Needs you · listed above" heads its tasks; clicking it opens the front chat.

### ROSTER-007 Not-running agent row
1. Find an agent showing "Not running · click to start"; click it.
   - **Expect:** its front chat opens (a new one if needed) with the agent's face.
2. Right-click the row.
   - **Expect:** "Agent settings…" and "Delete agent…".

### ROSTER-008 Recent section
1. Have 15 idle sessions without characters.
   - **Expect:** "Recent" lists 12, newest activity first, with "Idle · <time>" (or "Suspended · <time>").

### ROSTER-009 Roster row status, dot and avatar motion
1. Watch a session through a turn while it's listed in the roster.
   - **Expect:** "Running" with a bobbing avatar and pulsing dot; when it finishes unwatched "Done · not viewed" with one hop.
2. A session waiting for approval.
   - **Expect:** "Needs your approval" with a wiggling avatar.
3. An exited session.
   - **Expect:** "Exited".

### ROSTER-010 Roster row naming and tooltip
1. Hover a row of a session with character "Mia" on a remote host.
   - **Expect:** tooltip "Mia — <full name>" then "<hostname> › <folder>".
2. Rename a session to "Fix #123".
   - **Expect:** "#123" renders in a monospace face.

### ROSTER-011 Needs-you rules (attention model)
1. Start a turn, switch to another session before it ends.
   - **Expect:** when it ends it appears in Needs you; opening it removes it.
2. Kill an engine-side session process so it exits.
   - **Expect:** it is in Needs you until opened.
3. Let an agent task finish.
   - **Expect:** it does not appear in Needs you or the badge counts.
4. Restart the app with a session marked done.
   - **Expect:** the done marker is gone.

### ROSTER-012 Viewing a session marks it seen
1. Keep a session's chat in front and the window focused while its turn ends.
   - **Expect:** it never enters Needs you.
2. Same, but open the board during the turn.
   - **Expect:** it enters Needs you when the turn ends.
3. Same, but with another app focused; then return to the window.
   - **Expect:** it is in Needs you until the window regains focus, then leaves.

### ROSTER-013 Recently-viewed ranking
1. Open session A, then B, then C (switching tabs).
   - **Expect:** the RunningBar's Recent cards show B then A (C is on screen), at most 3 cards.
2. Switch back to A.
   - **Expect:** Recent shows C first.

### ROSTER-014 Needs-you badges (activity bar and dock)
1. Make two sessions need you.
   - **Expect:** the activity bar's board icon shows "2"; the dock/launcher icon shows 2.
2. Snooze one on the board, view the other.
   - **Expect:** both badges clear.

### ROSTER-015 Legacy sessions sidebar (disabled) — DROPPED (not ported)
**SKIP — dropped, not ported.** Not run against the Rust app; in the Electron app it is unreachable from the UI. Record it as "Not-ported".
1. Check the left of the window.
   - **Expect:** no sessions sidebar is shown (feature switched off). If re-enabled: sections Needs you / Working / Pinned / Later / Recent each with a count, 4 rows (Recent 10) then "Show N more".

### ROSTER-016 Legacy sidebar search — DROPPED (not ported)
**SKIP — dropped, not ported.** Not run against the Rust app; in the Electron app it is unreachable from the UI. Record it as "Not-ported".
1. (Legacy sidebar enabled.) Click Search, type a tag name.
   - **Expect:** only sessions with that tag show, all sections expanded; Escape clears, a second Escape closes the box.

### BOARD-001 Open and close the sessions board
1. Press Ctrl/Cmd+Space with focus in an editor.
   - **Expect:** the board opens; the editor shows no suggestion popup.
2. Type in the board search, press Escape twice.
   - **Expect:** first Escape clears the search, second closes the board.
3. Reopen the board and click a session.
   - **Expect:** the board closes and the session's chat is shown.

### BOARD-002 Host columns
1. Connect two SSH hosts.
   - **Expect:** "This machine" column first, then the hosts sorted by hostname, each with count and a summary like "1 running · 2 idle".
2. Make one host unreachable.
   - **Expect:** its column reads "reconnecting…" then "offline" with a "Reconnect host" button.

### BOARD-003 Card ordering
1. In one column have one waiting, one running, one scheduled and two idle sessions.
   - **Expect:** order waiting, running, scheduled, then idle (newest first).
2. Snooze the waiting card.
   - **Expect:** it stays in the top lane but below any other waiting card.

### BOARD-004 Idle cards collapse
1. Have 1 running and 8 idle sessions on one host.
   - **Expect:** 4 idle cards shown plus "Show 4 more idle".
2. Click it, then "Show less".
   - **Expect:** all shown, then back to 4.
3. Type a search matching all.
   - **Expect:** all idle cards shown, no toggle.

### BOARD-005 Board card content
1. Pin, mark unread, tag and assign a character to a session in a git worktree that mentioned a GitHub PR link.
   - **Expect:** the card shows avatar, mail icon, pin icon, title, character chip, "#<pr>" badge, tag icon, folder name, worktree chip "(⑂ repo)", status/time. (Rust app: no tagging and no tag icon, D21.)
2. Leave the board open for a few minutes.
   - **Expect:** relative times update.

### BOARD-006 Card status texts
1. Observe cards in each state.
   - **Expect:** exited "Exited — needs a restart" (agent task: "Exited"), waiting "Waiting for your approval", snoozed "Waiting — snoozed", working "Running · turn in progress", unviewed finished "Done · not yet viewed", looping "Scheduled".

### BOARD-007 Review / Later on waiting cards
1. On a waiting card click "Later".
   - **Expect:** card shows "Waiting — snoozed", Review/Later disappear, needs counts drop by one.
2. Answer the prompt in the session, then trigger another prompt.
   - **Expect:** it needs you again.
3. On a waiting card click "Review".
   - **Expect:** the session's chat opens.

### BOARD-008 Board filters
1. Click "Active only".
   - **Expect:** idle cards hidden; tab shows the count of non-idle sessions.
2. Click "Needs me".
   - **Expect:** only needs-you cards; empty columns say "Nothing needs you here".
3. Close and reopen the board.
   - **Expect:** the same filter is selected.

### BOARD-009 Board search
1. Search a PR number captured in a session ("123").
   - **Expect:** that session's card is shown.
2. Search a tag name ("blocked"; Rust app: skip, D21), a folder path fragment, a hostname.
   - **Expect:** matching sessions shown; others hidden; columns without matches say "No matches".

### BOARD-010 Column host actions
1. Click "+ New session on <host>" at a column's bottom.
   - **Expect:** the New Session picker opens scoped to that host.
2. Open a remote column's "…" menu.
   - **Expect:** "New session here", "Disconnect"; for an offline host "Reconnect" and "Forget host".
3. Click "Connect host…".
   - **Expect:** the SSH connect dialog opens.

### BOARD-011 Pinned strip
1. Pin more sessions than fit across the window.
   - **Expect:** a "Pinned N" strip with tiles and a "+K more" tile.
2. Click "Show all pinned", then "Show less".
   - **Expect:** tiles wrap to show all, then collapse.
3. Filter "Needs me" with no pinned session needing you.
   - **Expect:** "No pinned sessions match".

### BOARD-012 Pin / unpin a session
1. Click the pin button in the title bar.
   - **Expect:** button active; the session appears in the Pinned strip and the card shows a pin icon.
2. Pin a remote session, then disconnect its host (unreachable, not forgotten).
   - **Expect:** an "Offline" pin tile; clicking it tries to reconnect; right-click → Unpin removes it.
3. Restart the app.
   - **Expect:** pins persist.

### BOARD-013 Mark as unread / read
1. Session menu → Mark as unread.
   - **Expect:** a mail icon on its card and on the title pill.
2. Open the session.
   - **Expect:** the mail icon stays.
3. Session menu → Mark as read.
   - **Expect:** icon gone; state survives restart either way.

### TAG-001 Tag a session — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-29, user doesn't use tags (PLAN D21). Not run against the Rust app; record it as "Not-ported".
1. Session menu → Tag → Bug.
   - **Expect:** Bug is checked; a red bug icon appears on the card.
2. Tag → Bug again.
   - **Expect:** the tag is cleared.
3. Use the title-bar tag button → Blocked.
   - **Expect:** button shows the amber icon with tooltip "Tag: Blocked"; only one tag set.

### TAG-002 Built-in tags — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-29, user doesn't use tags (PLAN D21). Not run against the Rust app; record it as "Not-ported".
1. Open the Tags dialog.
   - **Expect:** Bug, Feature, In review, Blocked, Experiment, Urgent listed with a lock, not editable.

### TAG-003 Manage custom tags — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-29, user doesn't use tags (PLAN D21). Not run against the Rust app; record it as "Not-ported".
1. Gear menu → Tags → Add tag.
   - **Expect:** a new row with focused empty name and a colour not used by any other tag.
2. Type "Refactor" (try more than 24 characters), pick Pink.
   - **Expect:** name stops at 24 chars; the Tag submenu shows it with a pink tag icon.
3. Tag a session with it, then delete it in the dialog.
   - **Expect:** the session no longer shows any tag.
4. Restart.
   - **Expect:** custom tags persist.

### TAG-004 Tag display on sessions — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-29, user doesn't use tags (PLAN D21). Not run against the Rust app; record it as "Not-ported".
1. Hover a tagged card's tag icon.
   - **Expect:** tooltip shows the tag name.
2. Switch theme light/dark.
   - **Expect:** the tag colour stays legible in both.

### TAG-005 Ticket patterns dialog
1. Gear menu → Ticket Patterns.
   - **Expect:** "GitHub PR" row locked/disabled.
2. Add pattern; enter regex `atlassian\.net/browse/(` .
   - **Expect:** "Invalid regular expression."
3. Change to `atlassian\.net/browse/[A-Z]+-\d+`.
   - **Expect:** warning "Add a ( ) capture group for the id — $1 uses group 1."
4. Change to `atlassian\.net/browse/([A-Z]+-\d+)`, name "Jira", label `$1`.
   - **Expect:** no warning; Done closes and the pattern persists.

### TAG-006 PR / ticket capture badges
1. In a session, have Claude mention `https://github.com/o/r/pull/42` and `https://x.atlassian.net/browse/AB-7` (with the Jira pattern).
   - **Expect:** after the turn, badges "#42" and "AB-7" appear on the card and title pill.
2. Click "#42".
   - **Expect:** the PR opens in a new system browser window.
3. Restart the app without opening the session.
   - **Expect:** the badges still show on its card.

### AGENT-001 Create an agent
1. Gear menu → New Agent…; leave Name empty.
   - **Expect:** "Create and set up" disabled.
2. Enter name "Ticket Assistant", click Shuffle, choose a remote host.
   - **Expect:** face changes; allowed folders and account reset for the new host.
3. Click "Create and set up".
   - **Expect:** "Creating…", then the board closes and the agent's front chat opens with its face; it begins asking setup questions; it appears in Team.

### AGENT-002 Allowed folders editor
1. In New agent (This computer) click "Add folder…" and pick a folder.
   - **Expect:** the folder is listed; picking it again doesn't duplicate.
2. Choose a remote host, type `/home/me/project/` and press Enter.
   - **Expect:** `/home/me/project` is listed (trailing slash removed); × removes it.

### AGENT-003 Allow GitHub CLI
1. Tick "Allow GitHub CLI" in Agent settings and Save; reopen settings.
   - **Expect:** the box is still ticked.

### AGENT-004 Agent settings dialog
1. Session menu on an agent session → Agent settings….
   - **Expect:** "<name>: settings", host and home path shown; Save disabled.
2. Add a folder.
   - **Expect:** Save enabled and the note "Saving restarts its idle sessions…" appears.
3. Save.
   - **Expect:** dialog closes; idle agent sessions reload.
4. Open settings for an agent whose host is disconnected.
   - **Expect:** "This agent was not found. Is its host connected?"

### AGENT-005 Delete an agent
1. Agent settings → Delete agent….
   - **Expect:** confirmation naming the agent, open task count, the `.trash` path, and that branches are kept.
2. Confirm.
   - **Expect:** its sessions disappear, tabs close, it leaves Team.
3. For an agent that no longer exists on its host, choose Delete agent….
   - **Expect:** "It no longer exists on <host>. Remove it from the Team list?" and "Remove from team" removes it.

### AGENT-006 Open an agent's front chat
1. Close an agent's front chat (delete the session), then click the agent's row in Team.
   - **Expect:** a new front chat opens with the agent's face.

### AGENT-007 Agent task sessions
1. Ask an agent to start a task.
   - **Expect:** the task session appears with the agent's face, nested under the agent.
2. Click "Open task" on the task-update card in the agent's chat.
   - **Expect:** the task session's chat opens.
3. When the task finishes.
   - **Expect:** it does not count as needing you.

### AGENT-008 Export an agent
1. Right-click a not-running agent in Team → Export….
   - **Expect:** "Export “<name>”" with the what-moves note and "Include history" ticked.
2. Click Export…, save to a folder.
   - **Expect:** "Saved to <path> (<size>)"; the file exists; "Left out" lists e.g. `repos` and `work` when the agent has them.
3. Start a turn in the agent's chat, then open Export again.
   - **Expect:** "<name> is busy (its chat is running)…" and Export… disabled.
4. Export a remote agent (SSH host).
   - **Expect:** the file is saved on this computer.

### AGENT-009 Import an agent
1. Team "…" → Import agent…, pick a file exported in AGENT-008, Import to another host.
   - **Expect:** face, source and export time shown; name pre-filled; folders listed source → target, missing ones flagged; account pre-selected if the host has one with the same name.
2. Leave a flagged folder unchanged.
   - **Expect:** Import disabled with "A folder doesn’t exist on the target host…"; remove it or type an existing path → Import enabled.
3. Import.
   - **Expect:** "Imported", the agent appears in Team with its face; Open its chat starts its front chat without a setup interview (it has a ROLE.md); ROLE.md/MEMORY.md/state are there, repos/ and work/ are not; `.claude/settings.json` has the self-edit and credential deny rules.
4. Import the same file to the same host again.
   - **Expect:** name "<name> (2)" pre-filled with a note; the first agent is untouched.
5. Pick a file that isn't an agent archive (rename any file to `.agent-studio-agent`).
   - **Expect:** an error ("Not an Agent Studio agent file…"); nothing is created.

### AGENT-010 Copy an agent to another host
1. Right-click an agent → Copy to host….
   - **Expect:** "Exporting <name>…", then the dialog with "Copy to" listing only other hosts.
2. Copy.
   - **Expect:** "Copied" with "Delete the original on <host>" unticked; Done leaves the original in place.
3. Copy again with "Delete the original" ticked, then Done.
   - **Expect:** the usual "Delete agent “<name>”?" confirmation for the original.
4. While the agent's chat is running a turn, choose Copy to host….
   - **Expect:** "<name> is busy (…)"; nothing is exported.

### CHAR-001 Character avatar
1. Hover a session avatar without a character.
   - **Expect:** tooltip "No character assigned"; owl face on white disc.
2. Hover one with character "Mia" role "Release".
   - **Expect:** "Mia · Release".

### CHAR-002 Avatar motion
1. Observe roster avatars for running / waiting sessions.
   - **Expect:** running bobs, waiting wiggles.
2. Enable the OS "reduce motion" setting.
   - **Expect:** avatars are still.

### CHAR-003 Assign a character to a session
1. Session menu → Character → New character….
   - **Expect:** the Characters dialog opens on a new nameless character already assigned to that session.
2. Session menu → Character → Generic.
   - **Expect:** the session reverts to the owl.

### CHAR-004 Characters dialog
1. Gear menu → Characters → New character; type name "Mia", role "Release"; pick a face.
   - **Expect:** list shows Mia; edits apply immediately.
2. Duplicate.
   - **Expect:** "Mia 2" appears and is selected.
3. Assign Mia to two sessions, reopen the dialog.
   - **Expect:** Mia shows count 2 and "Assigned to 2 sessions."
4. Delete Mia.
   - **Expect:** those sessions show the owl.

### CHAR-005 Generic character
1. Click Randomize many times on a character.
   - **Expect:** the owl is never chosen.

### CHAR-006 Character name and shortened titles
1. Assign character "Mia" to a session named "Mia · Fix the build".
   - **Expect:** card title "Fix the build" with a "Mia" chip; tooltip shows the full name.
2. Rename the session to "mia".
   - **Expect:** card shows "mia" once, no chip.

### CHAR-007 Character persistence and migration
1. Create characters, restart the app.
   - **Expect:** characters, faces and assignments unchanged.

### ACCT-001 Claude account picker
1. Open the account select in New agent.
   - **Expect:** "Your own Claude login", existing accounts with email or "— not signed in", and "Add account…".
2. Select a not-signed-in account.
   - **Expect:** "Not signed in: the agent can't work until it is." and a "Sign in" button.

### ACCT-002 Add a Claude account
1. Choose "Add account…", type "Work", press Enter.
   - **Expect:** account created and selected; the sign-in dialog opens.

### ACCT-003 Account sign-in dialog
1. In "Sign in: Work", wait for the terminal to show the login.
   - **Expect:** the login runs; a code field below is enabled.
2. Paste a code without `#`.
   - **Expect:** hint "That doesn't look like the whole code…".
3. Paste the full code (with stray spaces/newlines), press Send code.
   - **Expect:** "Sent. The terminal says whether it worked."; the terminal receives the code.
4. Click "Start again".
   - **Expect:** a fresh login run in a new terminal.
5. Click Done.
   - **Expect:** dialog closes; the picker shows "Work — <email>" if sign-in succeeded.

### ACCT-004 Usage summary in the status bar
1. Open a local session.
   - **Expect:** status bar shows "<email> · ● 5h N% · 7d M%" and the plan at the left.
2. Open a session of an agent on another account.
   - **Expect:** numbers/email switch to that account.
3. With usage ≥75% / ≥90%.
   - **Expect:** dot turns warning / danger colour.

### ACCT-005 Usage popover
1. Click the usage item.
   - **Expect:** "Subscription usage" with bars for available windows, each with percent and "Resets in …".
2. Click outside.
   - **Expect:** popover closes.

### ACCT-006 Usage polling
1. Leave the app open 5+ minutes while using Claude elsewhere.
   - **Expect:** usage numbers update without interaction.
2. Disconnect the network briefly.
   - **Expect:** previous numbers stay.

### ACCT-007 Usage warnings
1. Cross 50% on a login.
   - **Expect:** a warning toast "Claude usage … has reached 5x% of the <window> limit."
2. Cross 75%.
   - **Expect:** a danger toast; no repeat while it stays above.
3. After the window resets and usage climbs past 50% again.
   - **Expect:** a new warning.

### LINK-001 Session links button
1. Open a session whose conversation has 3 distinct URLs.
   - **Expect:** link button shows badge "3" (plus 1 if the repo has a remote).

### LINK-002 Links dialog
1. Click the link button.
   - **Expect:** "Links" dialog; repo link first marked "Repo", others "You"/"Claude", host bold with dimmed path.
2. Click a row.
   - **Expect:** it opens in a new system browser window; dialog closes.
3. Open a new session with no links.
   - **Expect:** "No links in this session yet".

### LINK-003 Open a link elsewhere
1. Right-click a link row.
   - **Expect:** Open in app, Open in new window, Open in system default + one per installed browser, Copy link.
2. Choose "Open in app".
   - **Expect:** an in-app browser tab opens for that URL.
3. Choose "Copy link" and paste.
   - **Expect:** the URL.

### LINK-004 Link extraction rules
1. Have messages containing `https://example.com/a.`, `**https://github.com/o/r/pull/1**`, `https://github.com/o/r/pull/1#issuecomment-5`, `https://app.test/#/route`, `https://…`, `https://example`.
   - **Expect:** links listed: `https://example.com/a`, `https://github.com/o/r/pull/1` (once), `https://app.test/#/route`; the placeholders are not listed.

### LINK-005 Repository link
1. Open a session in a repo whose remote is `git@github.com:o/r.git`.
   - **Expect:** the Links dialog's first row is "Repo" `github.com/o/r`.

## Pure logic worth unit-testing

| File | Function | What | Relative imports |
|---|---|---|---|
| `src/renderer/src/needs-you.ts` | `isAgentTask`, `laneOf`, `laneFor`, `isSnoozed`, `needsYou`, `needsYouList`, `markViewed`, `applySessions`, `pruneAttention`, `NO_ATTENTION` | Needs-you lanes and attention-state transitions | type-only `'../../shared/acp'` (no ext; erased) — runnable in Node (already `scripts/check-needs-you.mjs`, imported as `needs-you.ts`) |
| `src/renderer/src/roster-groups.ts` | `buildTeamGroups`, `teamCount` | Team grouping/heads/order and count | type-only `'../../shared/acp'` — runnable (`scripts/check-roster-groups.mjs`) |
| `src/renderer/src/recent-sessions.ts` | `stampViewed`, `pickRecent`, `LAST_VIEWED_KEEP` | Last-viewed cap 30 and Recent pick | type-only `'../../shared/acp'` — runnable (`scripts/check-recent-sessions.mjs`) |
| `src/renderer/src/login-code.ts` | `loginCodeInput`, `looksLikeLoginCode` | Clean pasted sign-in code / validate `<code>#<state>` | none — runnable (`scripts/check-login-code.mjs`) |
| `src/renderer/src/session-format.ts` | `sessionActivity`, `relTime`, `projectLabel`, `hostLabel`, `untilLabel`, `scheduleLabel`, `scheduleShort` | Relative times, labels, schedule text | value import `'./workspace'` **without** `.ts` (Node type-stripping can't resolve it as-is); `relTime`/`untilLabel` use `Date.now()` |
| `src/renderer/src/session-links.ts` | `extractLinks`, `isValidRegex`, `hasCaptureGroup`, `classifyUrl`, `extractCaptures`, `repoWebUrl` | URL extraction, capture classification, git remote → web URL | imports `react`, `'./acp/store'`, `'./acp/buildThread'` (no ext, value), type-only `'./acp/protocol'`, `'./capture-store'` — needs extraction to test standalone |
| `src/renderer/src/acp/usage-store.ts` | `hostKey`, `usageKey`, `usageTargetOf`, `shortEmail`, `peakUtil`, `peakWindowLabel`, `USAGE_WINDOWS` | Usage keys, email shortening, peak window | `zustand` + type-only `'../../../shared/acp'`; no relative value imports (store creation at module load; `window` only inside `refresh`) |
| `src/renderer/src/acp/usage-warnings.ts` | (threshold logic inside `useUsageWarnings`) | 50/75 band crossing, message text | React hook; imports `'../toast-store'`, `'./usage-store'` (no ext) — extract the band logic to test |
| `src/renderer/src/tags-store.ts` | `tagColorVar`, `tagLabel`, `newTagId` (+ non-exported `nextColor`, `LEGACY_HEX` merge) | Colour var fallback, "Untitled", id prefix `user:` | `lucide-react`, `zustand`; no relative imports |
| `src/renderer/src/capture-store.ts` | `newPatternId` (+ non-exported `sameCaptures`, merge keeping built-in first) | Pattern ids, cache equality | `zustand`; no relative imports |
| `src/renderer/src/characters-store.ts` | `characterLabel`, `randomLook` (+ `adoptAgentSessions`, `pruneAssignments`, v3 `migrate`) | Labels, random look ≠ owl, agent adoption | value import `'./characters/animals'` (no ext) which uses Vite `import.meta.glob` — not Node-runnable as-is |
| `src/renderer/src/characters/animals.ts` | `animalLabel`, `isAnimal`, `toAnimal` | Animal labels, deterministic legacy-look mapping (FNV-1a) | no relative imports, but module-level `import.meta.glob` (Vite-only) |
| `src/renderer/src/components/CharacterAvatar.tsx` | `displayTitle`, `characterTitle` | Strip "<name> · " prefix from titles; avatar tooltip | `.tsx` with React; imports `'../characters-store'`, `'../characters/animals'` (no ext) — extract to test |
| `src/renderer/src/components/AgentSettingsDialog.tsx` | `ipcError` (+ non-exported `trashOf`) | Strip Electron IPC error wrapper; trash path | `.tsx`; imports `'../session-format'`, `'../characters-store'`, `'./AccountPicker'` (no ext) |
| `src/renderer/src/components/SessionsBoard.tsx` | non-exported `countsLabel`, `cardStatus`, `pinStatus`, `byUrgency` | Column summary, card/pin status, ordering | `.tsx`; many relative imports (no ext) — extract to test |
| `src/renderer/src/components/SessionRoster.tsx` | non-exported `statusOf` | Roster status text/motion | `.tsx`; relative imports (no ext) |
| `src/renderer/src/components/StatusBar.tsx` | non-exported `level`, `fmtResets`, `planLabel` | Usage colour bands 75/90, reset text, plan label | `.tsx`; relative imports (no ext) |
| `src/renderer/src/view-prefs-store.ts` | store reducers `togglePin`, `rememberPinned`, `setSessionTag`, `pruneTags`, `pruneSessions` | Pin/unread/tag/lastViewed bookkeeping | `zustand`; value import `'./recent-sessions'` (no ext) |
| `src/renderer/src/acp/bookmarks-store.ts` | store reducers `add`, `remove`, `prune` | Bookmark ordering by thread position, pruning | `zustand`; no relative imports |
# 3 — Chat thread & composer: manual acceptance tests

Preconditions unless stated: a local project folder that is a git repo (with
e.g. `src/App.tsx`, `README.md`, a gitignored `build/` folder) is open, and a
chat session in it is open on screen. "Ask the agent: '…'" means type that text
in the composer and press Enter. Steps are written in UI terms so they run
against the Electron app or a native rewrite.

## Thread data & lifecycle

### CHAT-001 Attach to a session and stream its thread live
1. Ask the agent: 'count from 1 to 30, one number per line, slowly'.
   - **Expect:** the reply appears incrementally while it streams, in a single assistant message (not one per chunk).
2. While it streams, switch to another session's chat and back.
   - **Expect:** the thread is complete — no missing or duplicated lines.
3. Close the chat tab and reopen the session.
   - **Expect:** the same thread is shown in the same order.

### CHAT-002 Thread rebuilt from the event stream (item model)
1. Ask the agent: 'read README.md, then think briefly, then make a 3-item todo list and tell me you are done'.
   - **Expect:** in order: your message, tool card(s), a Thinking block (if the model thinks), one Plan card, an assistant reply. Repeated updates to the todo list update the same Plan card.
2. Restart the app and reopen the session.
   - **Expect:** the same items in the same order.

### CHAT-003 Resync after reconnect or adapter restart
1. With a session open, kill the local engine daemon process (or disconnect the network for an SSH session) and let the app reconnect.
   - **Expect:** after reconnect the thread shows the full conversation again without duplicates; new prompts work.

### CHAT-004 Loading overlay while history streams in
1. Use `/resume` to resume a long past conversation (see CMD-005).
   - **Expect:** a spinner overlay covers the thread while history loads, then lifts showing the conversation scrolled to the bottom; it never stays longer than ~12 s. Rust app (intended, D9, decided 2026-12-27): the overlay also shows for this `/resume` replay (Electron shows it only for a `loading` snapshot), and the ~12 s limit counts from when the overlay appeared, even if items keep arriving.

### CHAT-005 Connection-lost banner
1. Open a chat on an SSH host, then drop the SSH connection (e.g. disable network).
   - **Expect:** a banner "Connection lost — reconnecting…" at the top of that chat; local sessions show no banner.
2. Keep the connection down for over a minute.
   - **Expect:** banner changes to "Connection lost."
3. Restore the network (reconnect the host).
   - **Expect:** banner disappears once connected.

## Thread rendering

### CHAT-006 Empty-thread placeholder
1. Create a new session (or send `/new`).
   - **Expect:** the thread shows "Ask Claude anything in this repo" and the sub-line about edits, commands and explanations.

### CHAT-007 User message bubbles
1. Type `**not bold** and a line` and send.
   - **Expect:** your bubble shows the literal text with asterisks (no markdown rendering).
2. Paste an image into the composer and send with text "what is this?".
   - **Expect:** the bubble shows the image thumbnail above the text; clicking it opens the lightbox.

### CHAT-008 Assistant markdown (GFM)
1. Ask the agent: 'reply only with markdown: an H2 heading, a bullet list with a nested item, a task list with one checked item, a 2x2 table, ~~struck~~ text, a blockquote, `inline code`, and the bare URL https://example.com'.
   - **Expect:** each renders formatted: heading, nested list, checkboxes, a table with borders, strikethrough, quote, code span, and the bare URL as a link.
2. Ask the agent: 'reply with the literal text <b>hi</b> outside a code block'.
   - **Expect:** no bold HTML rendering; raw HTML isn't interpreted.

### CHAT-009 Fenced code blocks with Copy
1. Ask the agent: 'reply with a python code block printing hello'.
   - **Expect:** a monospace block with a Copy button. Electron: no colour highlighting. Rust app: the code is syntax-highlighted (decided by the user 2026-12-27 — highlighting is the intended behaviour there).
2. Click Copy, paste into the composer.
   - **Expect:** the exact code is pasted; the Copy icon briefly shows a check.

### CHAT-010 Web links in chat
1. Ask the agent: 'reply with a markdown link [Example](https://example.com)'. Click the link.
   - **Expect:** the app stays on the chat; the page opens in a new window of the system browser.
2. Right-click the link.
   - **Expect:** menu with "Open in System Browser", "Open in New Window", "Copy Link"; Copy Link puts the URL on the clipboard.

### CHAT-011 Clickable file paths in assistant text
1. Ask the agent: 'without using tools, reply with: see src/App.tsx:12 and `README.md` and App.tsx and src/nope.ts'.
   - **Expect:** `src/App.tsx:12`, `README.md` and `App.tsx` (if the basename is unique) render as clickable code-style links with tooltip "Open …"; `src/nope.ts` is plain text.
2. Click `src/App.tsx:12`.
   - **Expect:** the file opens in a preview (italic/transient) editor tab; clicking another link reuses that preview tab.
3. Focus a link with Tab and press Enter.
   - **Expect:** it opens the file.

### CHAT-012 File links for gitignored / new files
1. Ask the agent: 'create build/out/report.txt with some text, then mention the path build/out/report.txt in your reply'.
   - **Expect:** after a moment the path in the reply becomes a clickable link even though `build/` is gitignored; clicking opens it.
2. Ask the agent: 'reply with the text and/or 1/2 v2.0'.
   - **Expect:** none of these become links.

### CHAT-013 Thinking blocks
1. Set Thinking effort high (if offered) and ask the agent: 'think carefully: what is 17*23?'.
   - **Expect:** a "Thinking…" block with a pulsing brain icon while it reasons, expanded with the reasoning text.
2. When the turn ends.
   - **Expect:** the label reads "Thought for Ns"; clicking the header collapses/expands it.
3. Reload the session (restart the app).
   - **Expect:** the block reads "Thinking" (no duration).

### CHAT-014 Working indicator
1. Ask the agent: 'run `sleep 5` in the shell then say done'.
   - **Expect:** a "Working…" row with a sparkle at the end of the thread while the turn runs; it disappears when the turn ends. While a thought streams as the last item, "Working…" is not shown additionally.

### CHAT-015 Interrupted marker
1. Ask the agent: 'run `sleep 60` in the shell'. While it runs, click Stop.
   - **Expect:** an "Interrupted by user" row appears; the running tool card stops spinning and shows ×.

### CHAT-016 Error rows
1. Make the engine report an error (e.g. switch model while the account can't use that model, or prompt while the Claude binary is unavailable).
   - **Expect:** a warning-styled row with the error text appears inline; running tool cards stop animating.

### CHAT-017 Model / effort switch notices
1. Pick a different model in the Model picker.
   - **Expect:** an inline row "Switched to <model name>" with a CPU icon.
2. Pick a different Thinking effort.
   - **Expect:** an inline row "Effort set to <name>" with a gauge icon.
3. Pick the already-selected model again.
   - **Expect:** no new notice.

### CHAT-018 Thread timeline styling
1. Produce a successful and a failed tool call (ask the agent: 'run `true` then run `false` in the shell').
   - **Expect:** a dot gutter along the thread; the successful tool row dot is green, the failed one red; notice/interrupted rows have no dot.

### CHAT-019 Auto-scroll and jump to bottom
1. Ask for a long reply ('list 100 fruits, one per line'). Don't scroll.
   - **Expect:** the view follows the end of the stream.
2. Scroll up during streaming.
   - **Expect:** the view stays where you are; a round down-arrow button appears above the composer.
3. Click it.
   - **Expect:** jumps to the bottom and follows again.

### CHAT-020 Reading bookmarks
1. In a long thread, scroll up and stop for ~1 s.
   - **Expect:** a pill "Bookmark this spot" above the composer. Click it.
   - **Expect:** pill turns to "Bookmarked"; a bookmark glyph appears in that row's gutter; a split pill with a bookmark icon and "1" appears.
2. Scroll to the bottom, click the "1" pill.
   - **Expect:** smoothly scrolls back to the bookmarked spot.
3. Add a second bookmark further down; open the chevron.
   - **Expect:** "Bookmarks" list with labels (start of each message) and relative times, in thread order; clicking a row jumps; × removes it; Esc closes the list.
4. Restart the app.
   - **Expect:** bookmarks are still there. After `/new`, they are hidden.

### CHAT-021 Selection popover: Copy / Mention
1. Select a sentence in an assistant reply with the mouse.
   - **Expect:** a small popover with "Copy" and "Mention" above the selection.
2. Click "Mention".
   - **Expect:** the composer contains the sentence as a `> ` quote followed by a blank line, caret at the end, and the popover is gone.
3. Select text again, click "Copy", paste into a rich-text app.
   - **Expect:** formatting (e.g. list/code) is kept.
4. Select text, press Esc.
   - **Expect:** popover disappears.

### CHAT-022 App system messages
1. Trigger an app-sent notice into a chat (e.g. a session receiving an "[Agent Studio] …" message from the app, such as a scheduled wake-up note).
   - **Expect:** it renders as a single muted line "ⓘ Agent Studio <text>", not as your bubble; Up-arrow history does not recall it (intended behaviour, agreed 2026-12-26; pinned by `composer.json` case "promptHistory: user items only…").

### CHAT-023 Task-update cards
1. In an agent's front chat, ask the agent to start a task (e.g. 'start a task to list the files in this repo and report back').
2. Wait for the task to finish its turn.
   - **Expect:** a card with the task title, chip "Finished its turn", an "Open task" button, the task's reply rendered as markdown, and a collapsed "N steps" toggle.
3. Click "N steps".
   - **Expect:** steps with check/×/spinner icons; "K earlier steps" when not all are listed.
4. If the reply is long.
   - **Expect:** it is folded with "Show more"; clicking expands and shows "Show less".
5. Click "Open task".
   - **Expect:** the task's own chat opens.
6. Start a task that needs approval for a command.
   - **Expect:** a card with chip "Needs you" and a "Waiting for the user to approve: …" line.

## Media in chat

### MEDIA-001 Inline images in assistant markdown
1. Put `docs/shot.png` in the project. Ask the agent: 'without tools, reply with ![shot](docs/shot.png)'.
   - **Expect:** the image renders inline.
2. Ask: 'reply with ![remote](https://upload.wikimedia.org/wikipedia/commons/4/47/PNG_transparency_demonstration_1.png)'.
   - **Expect:** the remote image renders.
3. Ask: 'reply with a markdown image whose src is a tiny base64 data:image/png URI'.
   - **Expect:** it renders.
4. Repeat 1 on an SSH project.
   - **Expect:** the image loads from the remote host.

### MEDIA-002 Image placeholder with reason
1. Ask the agent to reply with each of: `![a](http://example.com/x.png)`, `![b](/etc/hosts.png)`, `![c](~/x.png)`, `![d](docs/missing.png)`.
   - **Expect:** placeholders with an image-off icon and the alt text: "Only https images can load: …", "Outside the project folder: …", "Home-relative paths are not supported: …", "Couldn't load the image (404 …): …".
2. Open a chat with no project folder and repeat step 1 of MEDIA-001.
   - **Expect:** "No project folder is open".

### MEDIA-003 Images from an agent's home and allowed folders
1. In an agent's task session (cwd under the agent's home), have the agent create a PNG in an allowed folder outside the project, and reply with `![x](<absolute path>)`.
   - **Expect:** the image renders; "Open file" in the lightbox opens it.

### MEDIA-004 Images returned by tools
1. With a screenshot-capable MCP tool (e.g. a browser tool), ask the agent: 'take a screenshot of example.com'.
   - **Expect:** the screenshot thumbnail shows below the tool card header while the card is collapsed; clicking it opens the lightbox.

### MEDIA-005 Image lightbox gallery
1. Have a thread with at least 3 images (pasted, markdown, tool). Click the second one.
   - **Expect:** full-window viewer with "2 / 3", caption, and prev/next arrows.
2. Press → twice.
   - **Expect:** goes to 3 then wraps to 1.
3. Press Esc.
   - **Expect:** viewer closes; the composer did not receive the key presses.
4. Reopen, click on the dark backdrop.
   - **Expect:** viewer closes. With a single image, no arrows or counter.

### MEDIA-006 Lightbox "Open file" and "Reveal"
1. Open the lightbox on a project-file image.
   - **Expect:** the bar shows its path, "Open file" and (local project) "Reveal".
2. Click "Open file".
   - **Expect:** lightbox closes; the image opens in an editor tab.
3. Click "Reveal" (reopen first).
   - **Expect:** the OS file manager shows the file. For an SSH project, "Reveal" is absent; for a data/https image both are absent.

### MEDIA-007 Live preview of ```html blocks
1. Ask the agent: 'reply with an html code block containing a red button that shows an alert-free counter when clicked (use inline JS)'.
   - **Expect:** while streaming, the source is shown with "Preview shows when the block is complete…"; afterwards a live preview renders, sized to the content.
2. Click the button in the preview.
   - **Expect:** the counter increments (scripts run).
3. Ask for an html block with a 2000 px tall div.
   - **Expect:** inline preview is capped (~480 px) and scrolls inside.

### MEDIA-008 HTML block toolbar: Code / Open in panel / Copy
1. On a completed html block click "Code".
   - **Expect:** shows the source; button now reads "Preview"; clicking returns to the preview.
2. Click "Open in panel".
   - **Expect:** an "HTML preview" tab opens filling the editor area; clicking again focuses the same tab.
3. Click Copy.
   - **Expect:** the html source is on the clipboard.

### MEDIA-009 HTML guest sandbox and link rules
1. Ask for an html block with `<a href="https://example.com">x</a>`, `<a href="#s">jump</a>` plus a target section, `<a href="file:///etc/hosts">f</a>`, and a button calling `navigator.geolocation.getCurrentPosition`.
   - **Expect:** the https link opens in the system browser and the preview stays; `#s` scrolls within the preview; the file link does nothing; no permission prompt appears (geolocation is denied).
2. Ask for html whose script does `fetch('studio-media://stream/?ws=x&p=/etc/hosts')`.
   - **Expect:** the request fails (no file access).

### MEDIA-010 Mermaid diagrams
1. Ask the agent: 'reply with a mermaid flowchart A-->B'.
   - **Expect:** while streaming the source shows; then an SVG diagram with nodes A and B.
2. Click the block's Copy.
   - **Expect:** the mermaid source text is copied.
3. Switch the app between a light and a dark theme.
   - **Expect:** the diagram re-renders in matching colours.
4. Ask: 'reply with a mermaid block containing invalid syntax'.
   - **Expect:** the raw source is shown, no error junk.

## Tool calls & plans

### TOOL-001 Tool call card header
1. Ask the agent: 'read src/App.tsx, grep for "useState", and run `ls`'.
   - **Expect:** cards with a file icon and "Read App.tsx" (basename, full path on hover), a search icon for the grep, and a terminal icon with the full `ls` command.

### TOOL-002 Tool status and live updates
1. Ask the agent: 'run `sleep 3 && echo ok`'.
   - **Expect:** spinner + shimmer while running, then a check.
2. Ask: 'run `exit 1`'.
   - **Expect:** an × and a red-tinted card.

### TOOL-003 Expand / collapse tool output
1. Click the header of the `echo ok` card.
   - **Expect:** expands to show output; the chevron rotates; click again collapses.
2. Find a card with no output (e.g. a pending or content-less call).
   - **Expect:** its header isn't clickable and has no chevron.

### TOOL-004 Inline diffs for edits
1. Ask the agent: 'in README.md change the first line to "Hello" and add a line "World" after it'.
   - **Expect:** the Edit card header shows "+2 −1" (or similar); expanding shows the file path and a diff with + green and − red lines.
2. Ask the agent to create a new file.
   - **Expect:** the diff shows all lines as added.

### TOOL-005 Tool text / terminal output
1. Ask: 'run `printf "a\nb\n"`', expand the card.
   - **Expect:** a monospace output block with a Copy button; Copy yields the output.
2. Expand a Read card whose output includes a `<system-reminder>`.
   - **Expect:** the reminder text is visible but dimmed.

### TOOL-006 Plan / todo card
1. Ask: 'make a todo list of 3 steps and complete them one at a time, updating the list'.
   - **Expect:** one "Plan" card; items flip from ○ to ✓ (struck through) as the agent updates; no second plan card appears.

## Permissions & questions

### PERM-001 Permission request card
1. Set Permission mode to the manual/default mode. Ask: 'run `touch /tmp/x`'.
   - **Expect:** "Permission required" card with the command title and the agent's option buttons (e.g. Allow / Always allow / Reject).
2. Click the reject option.
   - **Expect:** the command is not run; the agent continues/acknowledges.

### PERM-002 Answered state of permission cards
1. Trigger a permission and click "Allow" (or equivalent).
   - **Expect:** the buttons are replaced instantly by "Answered: <option name>".
2. Trigger one where no reject option exists (if any) and click "Reject".
   - **Expect:** reads "Cancelled".
3. Restart the app.
   - **Expect:** answered cards still show their answer.

### PERM-003 Plan approval ("Ready to code?") with Open in tab
1. Switch to Plan mode. Ask: 'plan how to add a CONTRIBUTING.md'.
   - **Expect:** a permission card with the plan rendered as markdown and an "Open in tab" button.
2. Click "Open in tab".
   - **Expect:** a "Plan" tab with the plan full width; the approval buttons remain in the chat and still work.

### PERM-004 "Waiting for your permission" hint
1. Trigger a permission request and look at the composer.
   - **Expect:** "Claude is waiting for your permission above." above the input; it disappears once answered.

### PERM-005 Question forms (AskUserQuestion / MCP elicitation)
1. Ask: 'use AskUserQuestion to ask me my favourite colour (red/green/blue) and which fruits I like (multi-select apple/pear)'.
   - **Expect:** a "Question" card with radio buttons for colour, checkboxes for fruits, option descriptions after " — " where present, and an "Other"-type text box if offered.
2. Pick values, click "Submit".
   - **Expect:** card reads "Answered"; the agent's reply uses your choices.
3. Repeat and click "Skip".
   - **Expect:** card reads "Skipped"; the turn continues.

### PERM-006 Agent sessions forced into Auto mode
1. Open an agent's chat (area 2) and check the Mode picker.
   - **Expect:** it shows the Auto mode (if offered by the account/model).
2. With a model that doesn't support Auto.
   - **Expect:** the mode is the default/manual mode, not "Accept edits".

## Composer

### COMP-001 Multiline input
1. Type a line, press Shift+Enter, type another line.
   - **Expect:** two lines in the composer; it grows; after many lines it stops growing (~200 px) and scrolls.
2. Press Enter.
   - **Expect:** sent; composer empties and shrinks back.
3. Type only spaces and press Enter.
   - **Expect:** nothing is sent.

### COMP-002 Send / Stop button
1. With an empty composer.
   - **Expect:** Send button is disabled.
2. Ask: 'run `sleep 20`'.
   - **Expect:** the button turns into a Stop square; clicking it stops the turn (CHAT-015).

### COMP-003 Esc to stop a running turn
1. Ask: 'run `sleep 20`'. With the composer focused, press Esc.
   - **Expect:** the turn is cancelled ("Interrupted by user").

### COMP-004 Pasted image attachments
1. Copy an image to the clipboard and paste into the composer twice.
   - **Expect:** two thumbnails with × above the input.
2. Click × on one.
   - **Expect:** it is removed.
3. Send with no text.
   - **Expect:** the message is sent with the image only; thumbnails clear.
4. Paste plain text.
   - **Expect:** text is inserted normally, no attachment.
5. Drag an image file onto the composer.
   - **Expect:** no attachment is created (not supported).

### COMP-005 Per-session drafts
1. Type "draft A" in session 1 without sending; switch to session 2, type "draft B"; switch back.
   - **Expect:** session 1 shows "draft A", session 2 "draft B".
2. Restart the app.
   - **Expect:** drafts are gone.

### COMP-006 Prompt history with Up / Down
1. Send "one", then "two". In an empty composer press Up.
   - **Expect:** "two"; Up again → "one"; Up again stays at "one".
2. Press Down twice.
   - **Expect:** "two", then the empty draft.
3. Type "partial" then press Up then Down.
   - **Expect:** "partial" is restored.
4. Type a multi-line draft, put the caret on line 2 and press Up.
   - **Expect:** caret moves to line 1 (no history recall).

### COMP-007 @skill mention autosuggest
1. Ensure the project has a skill in `.claude/skills/` and you have a personal skill. Type "use @".
   - **Expect:** a list of up to 8 skills, project ones first, personal ones tagged "personal", with descriptions.
2. Type a few letters, press Tab.
   - **Expect:** the token becomes `@<skill-name> ` and the caret is after it; nothing sent.
3. Type "@" then Esc.
   - **Expect:** list closes; text stays.

### COMP-008 Sending clears the "follow up" flag
1. Mark the session for follow-up/unread (title bar or card menu, area 2), then send a prompt.
   - **Expect:** the follow-up/unread mark is cleared.

### COMP-009 Context-window meter
1. After the first turn of a session.
   - **Expect:** the toolbar shows "N% context".
2. Grow the conversation (paste large text a few times).
   - **Expect:** the percentage rises; at ≥75% it turns warning colour, at ≥90% danger colour.

## Slash commands

### CMD-001 Slash-command autosuggest
1. Type "/" in the composer.
   - **Expect:** up to 8 commands with descriptions, including `/new`, `/clear`, `/resume` and the agent's commands (e.g. `/compact`).
2. Type "/co".
   - **Expect:** only commands containing "co"; ↑/↓ move the highlight (wrapping).
3. Type a space.
   - **Expect:** the list closes.

### CMD-002 Recent commands memory
1. Send `/compact` (or any agent command). Type "/" again.
   - **Expect:** `/compact` is first, with a clock icon.
2. Restart the app, type "/" in any session.
   - **Expect:** still first.

### CMD-003 Apply vs complete a command
1. Type "/" and highlight a command that takes an argument; press Enter.
   - **Expect:** composer shows `/<name> ` awaiting input; nothing sent.
2. Highlight an argument-less command (e.g. `/new`) and press Tab.
   - **Expect:** composer shows `/new `; nothing happens until Enter.
3. Highlight `/new` and press Enter.
   - **Expect:** runs immediately.

### CMD-004 /new and /clear
1. In a session with history send `/new`.
   - **Expect:** the thread clears to the empty placeholder; the session tab stays the same.
2. Repeat with `/clear`.
   - **Expect:** same behaviour.

### CMD-005 /resume picker
1. In a folder with past conversations type `/resume `.
   - **Expect:** "Resume a conversation" picker with "Loading conversations…", then rows (title, "current" tag on the open one, "Nh ago · N prompts · size").
2. Type words from a title after `/resume `.
   - **Expect:** list narrows; "No conversation matches." when nothing does.
3. Arrow to a row, press Enter.
   - **Expect:** the picker closes, the thread is replaced by that conversation (loading overlay first), composer empties.
4. Reopen and press Esc.
   - **Expect:** picker closes and the draft is cleared.
5. In a fresh folder.
   - **Expect:** "No past conversations in this folder."

### CMD-006 /resume with an id
1. Copy a conversation id (hover a picker row to see it). Send `/resume <first 8 chars>`.
   - **Expect:** that conversation is resumed directly (if the prefix is unique).
2. Send `/resume <full uuid not in the list>`.
   - **Expect:** the app attempts to resume that id.

### CMD-007 Agent-provided slash commands
1. Send `/compact`.
   - **Expect:** it goes to the agent; the agent's response (compaction summary) appears in the thread.
2. With a skill installed, send `/<skill-name>`.
   - **Expect:** the agent runs the skill.

## Mode, model & effort

### MODEL-001 Permission-mode picker
1. Click the Mode dropdown.
   - **Expect:** "Permission mode" list (e.g. Default, Accept edits, Plan mode, Bypass permissions/Auto) with descriptions and a check on the current one.
2. Select "Plan mode".
   - **Expect:** label changes immediately; the next prompt is answered in plan mode.
3. Click outside an open dropdown.
   - **Expect:** it closes.

### MODEL-002 Model picker with "More models"
1. Open the Model dropdown.
   - **Expect:** "Model" list of current models; a "More models ›" entry.
2. Hover (or click) "More models".
   - **Expect:** a flyout with version-pinned models.
3. Pick a legacy model, reopen the dropdown.
   - **Expect:** the flyout starts open with a check on it; the toolbar label shows its name.

### MODEL-003 Model pill fallback
1. Use a session whose adapter reports a model but no model list (e.g. older engine).
   - **Expect:** a non-interactive pill such as "Opus 4.6".

### MODEL-004 Thinking-effort picker
1. With a model that supports effort, open the Effort dropdown.
   - **Expect:** "Thinking effort" levels with a check on the current.
2. Switch to a model without effort levels.
   - **Expect:** the Effort dropdown disappears.

### MODEL-005 Toolbar loading placeholders
1. Create a brand-new session and watch the toolbar immediately.
   - **Expect:** dimmed pulsing "Mode" and "Model" placeholders, replaced by the real pickers once the agent is ready.

## Session MCP & Skills panels

### MCP-001 MCP servers tab
1. Open the right panel's MCP tab on a session that hasn't had a turn.
   - **Expect:** "Not reported yet" and "The list shows after the session's first turn."
2. Send any prompt, wait for the turn.
   - **Expect:** servers grouped by status in order Failed / Needs authentication / Connecting / Connected / Disabled with counts, source labels (User, Project, claude.ai…), and a summary like "2 connected · 1 failed".
3. With no chat on screen.
   - **Expect:** "No session open".

### MCP-002 MCP sections collapse and filter
1. Look at "Needs authentication".
   - **Expect:** collapsed by default; others open. Click a header to toggle.
2. Open the panel filter, type part of a collapsed server's name.
   - **Expect:** matching servers shown with all sections open.

### MCP-003 MCP "Check now"
1. Click "Check now".
   - **Expect:** `/mcp` is sent to the session and its status output appears in the chat; the panel updates after that turn.
2. While the session is working.
   - **Expect:** "Check now" is disabled (tooltip "The session is busy").

### MCP-004 Copy MCP server name
1. Right-click a server, choose "Copy Name".
   - **Expect:** toast "Copied name"; clipboard has the server name.

### MCP-005 Session Skills tab — available skills
1. Open the Skills tab on a project with `.claude/skills/foo/SKILL.md` and a personal skill.
   - **Expect:** "In this project" lists foo with its description; "Personal" lists the personal skill.
2. On a project without skills.
   - **Expect:** "No project skills yet".

### MCP-006 Library skills: Active set and Show all
1. Mark some library skills Active in the Skills Manager (area 4), leave others inactive.
   - **Expect:** the Skills tab's lower section "Active skills" lists only active ones plus "Show all (N)".
2. Click "Show all (N)".
   - **Expect:** heading "Library", all skills listed; button "Show active only".

### MCP-007 Inject / update skills into the project
1. Click "Inject" on a library skill.
   - **Expect:** toast "Injected "<name>" into <project>"; it now appears under "In this project" and its button reads "Update".
2. Tick two skills, click "Inject selected (2)".
   - **Expect:** one summary toast "Injected 2 skills into <project>"; ticks clear.
3. Check the project folder.
   - **Expect:** `.claude/skills/<name>/` exists with the skill files.

### MCP-008 Skill row context menu
1. Right-click a project skill.
   - **Expect:** "Copy Name", "Copy as @mention", "Copy Path"; choosing one shows a "Copied …" toast.
2. Right-click a library skill.
   - **Expect:** additionally "Active" (checked if active) and "Inject into This Project"/"Update in This Project"; toggling Active updates the list.

## Studio MCP tools (answered by the app)

Precondition for STUDIO-002…008: right-click a local session → "Make Controller Session" (area 2); run the steps in that controller chat. Have at least one other session open.

### STUDIO-001 Controller-only tool relay
1. In the controller chat ask: 'use the agent-studio list_sessions tool'.
   - **Expect:** the tool returns the session list.
2. Make a different session the controller, then ask the old one to call list_sessions again.
   - **Expect:** the tool is unavailable or returns "Only the controller session can use the Agent Studio tools…".
3. Ask the controller to call a non-existent agent-studio tool name (if the agent can).
   - **Expect:** "Unknown tool: …".

### STUDIO-002 list_sessions
1. Ask: 'list sessions that are idle on local'.
   - **Expect:** lines like `"name" — id: … · status: idle · host: local · folder: …`; the controller marked "(this session, the controller)"; "connected hosts: local[, user@host]".

### STUDIO-003 read_session
1. Ask: 'read the last 2 turns of session <id>'.
   - **Expect:** "--- turn X of Y ---" blocks with User:, Assistant:, "• tool (status)" lines; long text clipped with "… [N characters omitted] …".

### STUDIO-004 send_prompt
1. Ask: 'send "say hi" to session <id> and wait for the reply'.
   - **Expect:** the target chat shows a user bubble "[Message from session "<controller>" (<sid>) via Agent Studio] say hi"; the tool returns "finished its turn" with the reply.
2. While the target is working, ask to send it another message.
   - **Expect:** error "…is in the middle of a turn. Call wait_for_session first…".
3. Ask to send to its own session.
   - **Expect:** error "That is your own session…".

### STUDIO-005 wait_for_session
1. Start a long turn in session B by hand. In the controller ask: 'wait for session B with timeout 5 seconds'.
   - **Expect:** "still working after 5s (call wait_for_session to keep waiting)" plus the latest turn.
2. Wait again with a long timeout.
   - **Expect:** returns "finished its turn" when B finishes.

### STUDIO-006 create_session
1. Ask: 'create a session in /tmp named probe with the message "pwd" and wait'.
   - **Expect:** a new session "probe" appears in the app, receives the labelled message, and the tool returns its reply.
2. Ask to create one with cwd "relative/path".
   - **Expect:** error "cwd must be an absolute folder path on the target host."

### STUDIO-007 cancel_turn
1. Start `sleep 60` in session B. Ask the controller to cancel B's turn.
   - **Expect:** B shows "Interrupted by user"; tool says "Stopped the current turn of …".
2. Cancel again.
   - **Expect:** "Session … isn't running a turn."

### STUDIO-008 Messages from other sessions in the target chat
1. After STUDIO-004, look at the target chat.
   - **Expect:** the delivered message is an ordinary user bubble starting "[Message from session …]" (not an "Agent Studio" system line).

## Pure logic worth unit-testing

Import-specifier note: the existing `scripts/check-*.mjs` import sources with an
explicit `.ts` extension (`'../src/renderer/src/acp/chat-media.ts'`) and rely on
Node ≥22.18 type stripping, so a module is only directly testable this way if it
has no relative value imports written without `.ts` (type-only imports are erased
and are fine).

| File | Function(s) | What it does | Relative imports | Covered by existing script |
|---|---|---|---|---|
| `src/renderer/src/acp/chat-media.ts` | `classifyImageSrc` | Classifies an image src as data / remote / file (under root or extra roots) / blocked with reason | none | yes — `check-chat-media.mjs` |
| same | `isFenceClosed` | Whether a fenced block's source has its closing fence (blockquote-aware) | none | yes — `check-chat-media.mjs` |
| same | `htmlDocument`, `htmlDataUrl`, `MAX_HTML_PREVIEW_CHARS` | Wraps html fragments in a minimal doc; builds the `data:text/html` URL | none | yes — `check-chat-media.mjs` |
| same | `toolImageUrls` | Extracts `image/*` blocks from tool content as data URIs | none | yes — `check-chat-media.mjs` |
| same | `textKey` | FNV-1a + length key for dedup (html tab ids) | none | yes — `check-chat-media.mjs` |
| `src/renderer/src/acp/file-refs.ts` | `pathTokens`, `isFileShaped`, `makeMatcher` | Path-token scanning, file-shape heuristic, token→project file resolver (cwd/root/basename/probe) | none | yes — `check-file-refs.mjs` |
| same | `normalizePosix` | Collapse `.`/`..` in a posix path | none | no |
| `src/renderer/src/acp/app-messages.ts` | `parseAppMessage` | `[Agent Studio]` prompt → task-update cards (meta or text, current + legacy formats) or system line | none | yes — `check-app-messages.mjs` (round-trips with `engine/src/acp/task-notice.ts`) |
| `src/renderer/src/resume-command.ts` | `parseResume`, `filterConversations`, `resolveResumeId`, `isSessionId`, `timeAgo`, `resumeDetail`, `formatSize` | `/resume` parsing, filtering, id/prefix resolution, row labels | none | yes — `check-resume-command.mjs` |
| `src/renderer/src/acp/buildThread.ts` | `buildThread` | Event stream → thread items (chunk coalescing, tool patching, single plan, settle-on-stop, seq-based ids) | `import type … from './protocol'` (type-only, no `.ts`) | no — high value |
| same | `isToolRunning`, `textOf`, `imagesOf`, `recapOf`, `modelLabel` | Tool status check; block text; user images; first human prompt; friendly model label | same | no |
| `src/shared/previewLinks.ts` | `classifyPreviewNav` | HTML-preview navigation → external / in-page / project / ignore | none | yes — `check-preview-links.mjs` |
| `src/shared/mediaUrl.ts` | `wsHostId`, `mediaStreamUrl`, `mediaSiteUrl`, `isStreamHost` | `studio-media://` URL builders | none | partly — `check-provider-registry.mjs` uses `mediaStreamUrl`, `wsHostId` |
| `src/shared/webTypes.ts` | `webMimeType`, `isHtml` | Web asset MIME table; html extension check | none | no |
| `src/shared/imageTypes.ts` / `pdfTypes.ts` / `videoTypes.ts` | `imageMimeType`, `pdfMimeType`, `videoMimeType` | Extension → MIME | none | no |
| `src/main/studio-tools.ts` | `createStudioTools(ops)` | Studio tool dispatcher; testable with fake `StudioOps` (controller gate, lanes, turn formatting, send/wait/busy logic) | `import type … from '../shared/acp'` (type-only, no `.ts`) | no — internal helpers `laneOf`, `turnsOf`, `clip`, `formatTurns`, `latestReply` are not exported |

Pure but not exported (would need extracting into a `.ts` module to test):
`diffLines`, `diffStat`, `displayTitle`, `bookmarkLabel`, `agentRootCovered`,
`isLegacyModel`, `optionDescription`, `chatUrlTransform`
(`src/renderer/src/components/AcpThread.tsx`); `reduceEvent`
(`src/renderer/src/acp/store.ts`, imports `zustand`); `summaryOf`/`rank`
(`McpPanel.tsx`); `matches`/`basename` (`SessionSkillsPanel.tsx`); `parseRange`,
`joinUnderRoot` (`src/main/media-protocol.ts`, imports `electron`).
`htmlSource` (`ChatMedia.tsx`) and `mermaidSource` (`Mermaid.tsx`) are exported
but depend on React elements. Store reducers in `drafts-store.ts`,
`command-history.ts`, `bookmarks-store.ts` (dedupe, max-12, thread-order sort,
prune) are testable only through `zustand`.
# 4 — Workspace: acceptance tests

Manual tests for the features in `4-workspace.features.md`, worded in UI terms so
they run against the Electron app or a future native app.

Fixtures used below:
- **REPO**: a local git repo with ≥2 commits, an `origin` remote, ≥1 other local branch (`feature`) and one remote-only branch (`origin/remote-only`). It contains `src/a/b/deep.ts` (only file in `src/a/b`, only folder in `src/a`), `README.md` with a relative image and a ```mermaid block, `index.html` linking `./page2.html`, `https://example.com` and `#anchor`, `pic.png`, `clip.mp4`, `doc.pdf`, a symlink `link -> src`, `bin.dat` (contains NUL bytes) and `big.txt` (>5 MB).
- **HOST**: an SSH server reachable with a key in the agent, Node ≥18 and npm installed, with a git repo at `~/proj`.

## Projects & workspaces

### PROJ-001 Open a local folder
1. Open the new-session card and click its folder button.
   - **Expect:** A native dialog titled "Open Project Folder" appears, offering a "New Folder" option.
2. Choose REPO.
   - **Expect:** The Explorer shows REPO as its root node; the status bar shows the branch.
3. Repeat and choose REPO again.
   - **Expect:** No duplicate workspace; the Explorer still shows one REPO.
4. Repeat and cancel the dialog.
   - **Expect:** Nothing changes, no error.
5. Open the command palette's new-session targets, choose "Browse folder…" (Local) and pick a folder.
   - **Expect:** The folder opens and a new session starts in it.

### PROJ-002 Open a folder on launch
1. Start the app with `STUDIO_OPEN_PATH=<REPO>`.
   - **Expect:** REPO is open on launch without a dialog.
2. Start with `STUDIO_OPEN_PATH=/does/not/exist`, then open the Explorer.
   - **Expect:** An error banner appears, or the tree fails to load; the app keeps running.

### PROJ-003 Several workspaces open at once
1. Open REPO locally and `~/proj` on HOST (via a remote session).
2. Switch between a chat in each.
   - **Expect:** The Explorer, Changes panel and status-bar branch show the matching folder each time; file actions in one never touch the other.
3. Open `<REPO>/` (with a trailing slash) via the environment-variable path.
   - **Expect:** It's treated as the same workspace as REPO.

### PROJ-004 Panels follow the selected session's folder
1. With no folder open, start a session in a folder that isn't open as a workspace, e.g. via palette → existing project.
   - **Expect:** The Explorer shows that session's cwd as its root.
2. With HOST disconnected, select a chat whose session lives on HOST.
   - **Expect:** The panel doesn't show a remote tree (shows "No project open" or the previous state); no crash.

### PROJ-005 Active workspace
1. Open REPO and a second folder B. Close all tabs.
   - **Expect:** The panel shows the first-opened workspace.
2. Open a file from B (e.g. via a B session's quick open).
   - **Expect:** The panel and status bar switch to B.
3. With no workspace open at all, open the Explorer.
   - **Expect:** "No project open".

### PROJ-006 Close a workspace — DROPPED (not ported)
**SKIP — dropped, not ported.** Not run against the Rust app; in the Electron app it is unreachable from the UI. Record it as "Not-ported".
1. Look for a "close folder" action anywhere in the UI.
   - **Expect (current build):** None exists. In a rewrite that adds one: closing removes the folder's tabs, and the SSH host stays connected.

### PROJ-007 Paths confined to the project root
1. Ask a test harness or devtools to call read-file on `<REPO>/../outside.txt` for REPO's workspace.
   - **Expect:** Error "Path is outside the project folder"; nothing is read.
2. Request a diff of a change whose path is `../x`.
   - **Expect:** "Path is outside the repository".

## Files

### FILE-001 Explorer file tree
1. Open REPO's Explorer.
   - **Expect:** One root row named after REPO, expanded; folders listed before files, alphabetically; no `.git` row.
2. Expand `src`.
   - **Expect:** A single row "a / b" (compressed chain) leading to `deep.ts`.
3. Look at `link`.
   - **Expect:** It shows as a folder with a "⤷" marker and is expandable.
4. Hover any row.
   - **Expect:** The tooltip is the absolute path; files show coloured type icons.

### FILE-002 Open a file from the tree
1. Single-click `README.md`, then single-click `pic.png`.
   - **Expect:** One italic preview tab whose content changes from README to the image.
2. Right-click `pic.png` → Open.
   - **Expect:** The tab turns non-italic (permanent).

### FILE-003 Reveal the active file
1. Collapse everything, then use Quick Open to open `src/a/b/deep.ts`.
   - **Expect:** The tree expands down to `deep.ts`, selects it and scrolls it into view.

### FILE-004 Filter the tree
1. Expand `src`, click the panel Search icon and type `DEEP`.
   - **Expect:** Only the path to `deep.ts` stays visible (case-insensitive).
2. Press Escape.
   - **Expect:** The filter box closes and all entries return.
3. Type a filter, then switch to the Changes view and back.
   - **Expect:** The filter is cleared.

### FILE-005 Refresh and Collapse All
1. Create a file in REPO from outside the app, then click Refresh.
   - **Expect:** The new file appears.
2. Expand several folders and click Collapse All.
   - **Expect:** All folders collapse; the root stays expanded with its children visible.

### FILE-006 New File / New Folder
1. Right-click `src` → New File…, enter `x.ts`, then Create.
   - **Expect:** `src/x.ts` appears.
2. Right-click `src/x.ts` → New Folder…, enter `dir`.
   - **Expect:** `src/dir` is created (in the file's parent).
3. New File… again with `x.ts` in `src`.
   - **Expect:** An error dialog (file exists); the file is not overwritten.
4. New File… with only spaces.
   - **Expect:** Nothing happens.

### FILE-007 Rename
1. Right-click `src/x.ts` → Rename….
   - **Expect:** The prompt is titled "Rename 'x.ts'", pre-filled with `x.ts`.
2. Enter `y.ts`.
   - **Expect:** The row is renamed `y.ts` in the same folder.
3. Rename and submit the same name.
   - **Expect:** No change, no error.

### FILE-008 Delete
1. Local: right-click `src/y.ts` → Delete.
   - **Expect:** The confirm text reads "Are you sure you want to delete 'y.ts'?", detail "You can restore it from the trash.", button "Move to Trash".
2. Confirm.
   - **Expect:** The file disappears from the tree and is in the OS trash.
3. Remote: delete a file in `~/proj`.
   - **Expect:** Button "Delete", detail "This permanently deletes it on the remote host."; the file is gone from the host.
4. Right-click the root.
   - **Expect:** No Delete or Rename items.

### FILE-009 Copy Path / Copy Relative Path
1. Right-click `src/a/b/deep.ts` → Copy Path, then paste.
   - **Expect:** The absolute path.
2. Copy Relative Path, then paste.
   - **Expect:** `src/a/b/deep.ts`.

### FILE-010 Reveal in File Manager
1. Local: right-click `README.md` → Reveal in File Manager.
   - **Expect:** The OS file manager opens with README selected.
2. Remote: right-click any entry.
   - **Expect:** No Reveal item.

### FILE-011 Upload via picker
1. Right-click `src` → Upload…, pick two local files.
   - **Expect:** Toast "Uploaded 2 items"; both appear under `src`.
2. Upload a file whose name already exists.
   - **Expect:** It's overwritten silently.
3. Cancel the picker.
   - **Expect:** No toast, no change.
4. Right-click a file.
   - **Expect:** No "Upload…" item.

### FILE-012 Drag-and-drop upload
1. Drag a folder from the desktop over the tree.
   - **Expect:** The tree shows a drag-over highlight.
2. Drop it on the `src` row.
   - **Expect:** The folder and its contents are copied into `src`; toast "Uploaded 1 item".
3. Drop a file onto `README.md`.
   - **Expect:** It lands in README's folder (the root).
4. Drop onto empty space below the rows.
   - **Expect:** It lands in the project root.

### FILE-013 Download
1. Right-click `README.md` → Download….
   - **Expect:** A Save dialog pre-filled with `README.md`; after saving, toast "Downloaded to <path>".
2. Right-click `src` → Download…, choose a folder.
   - **Expect:** `<chosen>/src` is created with the full tree.
3. Open `README.md` in a permanent tab and click the tab strip's cloud Download button.
   - **Expect:** The same Save flow.

### FILE-014 Transfer progress
1. Download a large (>100 MB) file from HOST.
   - **Expect:** The status bar shows a cloud-down icon, the file name and a rising percentage; it disappears when done.
2. Cancel a Save dialog.
   - **Expect:** No indicator appears.
3. Start two transfers at once.
   - **Expect:** The latest is shown with "(+1)".

### FILE-015 Quick Open
1. Press Ctrl/Cmd+P.
   - **Expect:** A "Search files by name" box with REPO's files; ignored files (per .gitignore) are absent.
2. Type `deep`.
   - **Expect:** `deep.ts` ranks first, with matched letters highlighted and its folder shown dimmed.
3. Use ↓/↑ and press Enter.
   - **Expect:** The highlighted file opens in a permanent tab and the palette closes.
4. Type `zzzzqq`.
   - **Expect:** "No matching files".
5. Press Ctrl/Cmd+P twice.
   - **Expect:** It toggles closed. Escape and clicking outside also close it.
6. In a non-git folder that contains `node_modules`, search for a file under `node_modules`.
   - **Expect:** Not listed.

## Editors & viewers

### EDIT-001 Editor tab strip
1. With only a chat open, look above the chat.
   - **Expect:** No tab strip.
2. Open a file and a terminal.
   - **Expect:** The strip appears with chat (robot icon) on the left, then file and terminal tabs with their icons.
3. Close all tabs.
   - **Expect:** The letterpress watermark shows.

### EDIT-002 Preview tabs and Keep Open
1. Single-click file A, then file B in the tree.
   - **Expect:** One italic tab, now showing B.
2. Right-click the tab → Keep Open, then single-click file C.
   - **Expect:** B stays (upright); C opens as a new italic tab.
3. Single-click B again.
   - **Expect:** B stays permanent.

### EDIT-003 Per-session tab sets
1. In session 1 open file A. Switch to session 2 and open file B.
   - **Expect:** Session 2 shows only B (plus its chat).
2. Switch back to session 1.
   - **Expect:** A is back; B is hidden.
3. Delete session 1.
   - **Expect:** Its tabs are gone.

### EDIT-004 Tab context menu and close
1. Open file tabs A, B, C (permanent); right-click B → Close Others.
   - **Expect:** Only B (and chat tabs) remain.
2. Open A and C again, activate B and close it.
   - **Expect:** C (its right neighbour) becomes active.
3. Right-click → Close All.
   - **Expect:** All of this session's file/diff tabs close; chat stays.
4. With a single tab, open its context menu.
   - **Expect:** "Close Others" is disabled.

### EDIT-005 Maximize the editor
1. Double-click a tab.
   - **Expect:** The activity bar, side panel and roster hide.
2. Double-click again.
   - **Expect:** They return.
3. With no session active, use the strip's Maximize button.
   - **Expect:** The same toggle.

### EDIT-006 Text editor
1. Open `src/a/b/deep.ts`.
   - **Expect:** Syntax-highlighted, editable editor.
2. Type, switch to another tab and back.
   - **Expect:** Your edits and the dirty dot remain.
3. Open `big.txt`.
   - **Expect:** "File is too large to display (X.X MB)".
4. Open `bin.dat`.
   - **Expect:** "File appears to be binary".

### EDIT-007 Dirty indicator and discard
1. Edit a file.
   - **Expect:** A filled dot appears on its tab.
2. Close the tab.
   - **Expect:** "Discard unsaved changes?" with the tab title and a "Discard" button.
3. Cancel, then close and Discard.
   - **Expect:** The tab closes; reopening shows the on-disk content.

### EDIT-008 Save
1. Edit a file and press Ctrl/Cmd+S.
   - **Expect:** The dirty dot clears; the content is on disk.
2. Open `README.md` (preview) without editing and press Ctrl/Cmd+S.
   - **Expect:** The file is unchanged on disk (not truncated).
3. Make the file read-only on disk, edit and save.
   - **Expect:** An error banner; the dot stays.

### EDIT-009 New untitled file and Save As
1. With no workspace, press Ctrl/Cmd+N.
   - **Expect:** "Open a folder before creating a new file."
2. With REPO open, press Ctrl/Cmd+N twice.
   - **Expect:** Tabs "Untitled-1" and "Untitled-2", with the cursor ready to type.
3. Type text and press Ctrl/Cmd+S.
   - **Expect:** A "Save As" prompt with the placeholder "e.g. notes/todo.md — relative to the workspace".
4. Enter `notes.txt`.
   - **Expect:** The tab becomes "notes.txt"; the Explorer shows `notes.txt` without a manual refresh.

### EDIT-010 Breadcrumbs
1. Open `src/a/b/deep.ts`.
   - **Expect:** Breadcrumbs `src › a › b › deep.ts`, with folder icons and the TS icon last.

### EDIT-011 Image viewer
1. Open `pic.png`.
   - **Expect:** The image fits the pane (not upscaled beyond 100%); the toolbar shows "W × H", the zoom %, and "Fit" highlighted.
2. Ctrl/Cmd+scroll over a corner.
   - **Expect:** It zooms toward the cursor and Fit un-highlights.
3. Drag the image.
   - **Expect:** It pans.
4. Click 1:1.
   - **Expect:** 100%, centred.
5. Double-click.
   - **Expect:** Back to Fit.
6. Zoom in until the buttons disable.
   - **Expect:** It stops at 3200%; at ≥300% pixels are crisp.
7. Open an image larger than 25 MB.
   - **Expect:** "File is too large to display".

### EDIT-012 Video viewer
1. Open `clip.mp4`.
   - **Expect:** Video player controls; playback works.
2. Seek to the end.
   - **Expect:** It seeks without downloading the whole file first (also on HOST).

### EDIT-013 PDF viewer
1. Open `doc.pdf`.
   - **Expect:** A PDF viewer with page navigation and zoom.

### EDIT-014 Markdown preview
1. Open `README.md`.
   - **Expect:** Rendered markdown; the relative image shows; the mermaid block renders as a diagram.
2. Hover a code block and click Copy.
   - **Expect:** The icon becomes a check; the clipboard holds the code (mermaid source for diagrams).
3. Click a link.
   - **Expect:** Nothing navigates.
4. Click the tab strip's "Show source", edit a heading, then "Show preview".
   - **Expect:** The preview shows the edited heading before saving.

### EDIT-015 HTML live preview
1. Open `index.html`.
   - **Expect:** The page renders, with its scripts running and relative assets loading.
2. Interact with the page, switch tabs and come back.
   - **Expect:** The page state is preserved (not reloaded).
3. Show source, edit, save, show preview, and click Reload in the tab strip.
   - **Expect:** The page reflects the saved edit.
4. Have the page request camera access.
   - **Expect:** Denied silently, with no prompt.

### EDIT-016 Links inside the HTML preview
1. Click the `./page2.html` link.
   - **Expect:** `page2.html` opens in a new permanent file tab; the preview stays on index.
2. Click the `https://example.com` link.
   - **Expect:** It opens in the OS default browser.
3. Click `#anchor`.
   - **Expect:** The page scrolls in place.

### EDIT-017 Diff view
1. Modify a tracked file and click it in Changes.
   - **Expect:** An italic diff tab; side-by-side; scrolled to the first change.
2. Use Next/Previous Change.
   - **Expect:** It jumps between hunks.
3. Click the layout toggle.
   - **Expect:** The inline view.
4. Click Open File.
   - **Expect:** The diff tab stays (now permanent) and the file opens in its own tab.
5. Delete a tracked file and open its diff.
   - **Expect:** The right side is empty and there is no Open File button.
6. Open an untracked file's diff.
   - **Expect:** The left side is empty.

### EDIT-018 File-type icons
1. View `tsconfig.json`, `README.md`, `.gitignore` and `x.unknownext` in the tree.
   - **Expect:** Distinct Seti glyphs and colours; the unknown extension gets the grey default glyph.

## Git

### GIT-001 Source Control panel — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. In REPO, stage file A, then modify it again; modify file B; create an untracked folder with 2 files; open Changes.
   - **Expect:** Groups "Staged Changes" (A, letter M), "Changes" (A and B), "Untracked" (2 separate files, letter U), each with a count.
2. Create a merge conflict and refresh.
   - **Expect:** A "Merge Conflicts" group first, letter "!".
3. Rename a tracked file with `git mv` and hover it.
   - **Expect:** Tooltip "old → new".
4. Be 1 commit ahead of upstream.
   - **Expect:** The branch row shows "1↑".
5. Open Changes in a non-repo folder.
   - **Expect:** "Not a git repository".
6. In a clean repo.
   - **Expect:** "No changes".

### GIT-002 List / tree view — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click the tree/list toggle.
   - **Expect:** Changes nest under folder rows, with single-child chains folded ("src/a/b") and no folder suffix on rows.
2. Restart the app.
   - **Expect:** The chosen view mode is kept.

### GIT-003 Filter and Collapse All — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Search "deep" in Changes.
   - **Expect:** Only changes whose path contains "deep" remain.
2. In tree view click Collapse All.
   - **Expect:** Folders collapse; groups stay expanded.

### GIT-004 Open a change as a diff — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click a change.
   - **Expect:** A diff opens in the italic preview tab, titled with the file name.

### GIT-005 Discard changes — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Right-click a modified file → Discard Changes.
   - **Expect:** "Discard changes in <file>?" / "Your changes will be lost — this cannot be undone."
2. Confirm.
   - **Expect:** The file reverts to HEAD and leaves the list.
3. Right-click the "Untracked" group → Discard All Changes and confirm.
   - **Expect:** "Discard all N changes?"; the untracked files are deleted from disk.
4. Discard a staged new file.
   - **Expect:** It's unstaged and deleted.

### GIT-006 Copy path of a change — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Right-click a change → Copy Path.
   - **Expect:** The clipboard holds the repo-relative path.

### GIT-007 Branch indicator
1. Open REPO.
   - **Expect:** The status bar shows the branch name.
2. Run `git checkout feature` in an external terminal.
   - **Expect:** Within about 5 s (or on refocus) the status bar shows "feature".
3. Detach HEAD.
   - **Expect:** "detached HEAD".
4. Open a non-repo folder.
   - **Expect:** No branch item.

### GIT-008 Branch switcher — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click the branch in the status bar.
   - **Expect:** Popup "On branch main", search box, checkboxes "Pull latest" (ticked) and "Ignore local changes" (unticked); local branches first, then `origin/remote-only` with a "remote" tag; the current branch has a check icon.
2. Type "rem".
   - **Expect:** Fuzzy-filtered to the remote-only branch.
3. Untick Pull latest and click `feature`.
   - **Expect:** "Switching to feature…" then toast "Switched to feature"; the popup closes; the status bar shows feature.
4. Click `origin/remote-only`.
   - **Expect:** A local tracking branch `remote-only` is created and checked out.
5. Make a conflicting uncommitted edit and switch to another branch.
   - **Expect:** Toast "Switch failed · …".
6. Retry with Ignore local changes ticked.
   - **Expect:** The switch succeeds and tracked edits are discarded.

### GIT-009 Pull latest / reset to upstream — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Have upstream 1 commit ahead; open the switcher and click the current branch with Pull latest ticked.
   - **Expect:** "Pulling…", then a "Pulled latest · …" toast; the branch is updated.
2. With nothing new, repeat.
   - **Expect:** "Already up to date."
3. Diverge local and upstream; pull.
   - **Expect:** A "Pull failed" toast (fast-forward only); long output is available behind "Details".
4. Tick Ignore local changes and pull.
   - **Expect:** "Resetting to upstream…"; the local branch equals upstream; untracked files survive.
5. Untick Pull latest and click the current branch.
   - **Expect:** The popup just closes.

### GIT-010 Git Graph — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click "Graph" in the status bar.
   - **Expect:** A "Git Graph" tab with lane graph, ref badges (HEAD, main, origin/main, tags), subjects, 7-char hashes, authors and relative times.
2. Click it again.
   - **Expect:** The same tab is reused.
3. Toggle "Current branch".
   - **Expect:** Commits only on other branches disappear.
4. Open in a repo with no commits.
   - **Expect:** "No commits yet." In a non-repo: "This folder is not a git repository."

### GIT-011 Branch / worktree info per session
1. Create a session in a linked worktree (`git worktree add ../wt feature`).
   - **Expect:** The sessions list/roster labels it with branch `feature` and marks it as a worktree of REPO.
2. Run a session in a non-repo folder.
   - **Expect:** No branch label.

### GIT-012 Repository remote URL
1. Open the session links popover for a session in REPO.
   - **Expect:** The repository URL (origin) is listed.
2. Remove `origin` but keep a remote `upstream`.
   - **Expect:** The upstream URL is used instead.

## Terminal

### TERM-001 Open a terminal tab — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Click "Terminal" in the status bar twice.
   - **Expect:** Tabs "Terminal" and "Terminal 2"; `pwd` in each prints the workspace root.

### TERM-002 Local shell — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. In a local terminal run `echo $TERM $COLORTERM` and then `vim`.
   - **Expect:** `xterm-256color truecolor`; vim runs full-screen and quits cleanly.

### TERM-003 Remote shell — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Open a terminal in a HOST workspace and run `pwd; hostname`.
   - **Expect:** The workspace path on HOST, the HOST hostname, and no visible `cd` line.
2. Resize the window and run `tput cols`.
   - **Expect:** It matches the new width.

### TERM-004 Terminal lifetime — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Start `sleep 1000; echo done` (or `top`), switch to another tab and back.
   - **Expect:** Still running.
2. Type `exit`.
   - **Expect:** Grey "[process exited]"; typing does nothing.
3. Run `exit 3` in a new terminal.
   - **Expect:** "[process exited with code 3]".
4. Close a terminal tab running `top`.
   - **Expect:** The process is killed (check with `ps` from another terminal).

### TERM-005 Terminal rendering — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Run `ls --color` and a box-drawing TUI such as `htop`.
   - **Expect:** Dark palette, monospaced glyphs, no clipping at cell edges.
2. Print 20,000 lines.
   - **Expect:** About 10,000 lines of scrollback are available.

### TERM-006 Clipboard shortcuts — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Select text and press Ctrl+Shift+C; press Ctrl+Shift+V.
   - **Expect:** The text is pasted exactly once.
2. Start `sleep 100` and press Ctrl+C.
   - **Expect:** It's interrupted.
3. Shift+Insert.
   - **Expect:** Pastes.

### TERM-007 Context menu — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Right-click with no selection.
   - **Expect:** Native menu with Copy disabled, Paste and Select All.
2. Select All, then right-click → Copy.
   - **Expect:** The clipboard holds the visible buffer text.

### TERM-008 Programmatic input — DROPPED (not ported)
**SKIP — dropped, not ported.** Dropped from the rewrite 2026-12-28, user rarely uses it (PLAN D18). Not run against the Rust app; record it as "Not-ported".
1. Start an account sign-in from the accounts UI (area 2).
   - **Expect:** A terminal opens and the login command is typed and run automatically.

## Browser panel

### BROW-001 In-app browser tab
1. From a session's links popover, open a URL in the app.
   - **Expect:** A globe-icon tab showing the page.
2. Switch away and back.
   - **Expect:** The page isn't reloaded.
3. Open the same URL again.
   - **Expect:** The same tab is reused.

### BROW-002 Navigation bar
1. Click a link inside the page.
   - **Expect:** The address updates; Back is enabled.
2. Click Back, then Forward.
   - **Expect:** Navigation works; the buttons enable and disable correctly.
3. Type `example.org` in the address box and press Enter.
   - **Expect:** It loads `https://example.org`.
4. During a load.
   - **Expect:** The reload button shows ×, and clicking it stops the load.

### BROW-003 External browser
1. Open the links popover's browser choices.
   - **Expect:** "System default" plus each installed browser, each name listed once.
2. Choose Firefox.
   - **Expect:** The link opens in Firefox.
3. Try to open a `file://` URL externally (harness).
   - **Expect:** Refused with "Refusing to open non-http URL".

## SSH remotes

### SSH-001 Connect dialog
1. Open Remote Hosts → Connect host….
   - **Expect:** "Connect to SSH Remote" with Host, Port (22), Username, Password and Private key; Connect is disabled.
2. Fill Host and Username.
   - **Expect:** Connect is enabled.
3. Connect to a non-existent host.
   - **Expect:** "Connecting…", then an inline error; the dialog stays open.
4. Connect to HOST.
   - **Expect:** The dialog closes; HOST appears in Remote Hosts as "connected"; its projects and sessions appear.

### SSH-002 Authentication
1. Connect with an empty password and a key loaded in the agent.
   - **Expect:** Success.
2. Set the Private key to `~/missing_key`.
   - **Expect:** Error "Cannot read private key: <home>/missing_key".
3. Connect with the correct password and no key.
   - **Expect:** Success.

### SSH-003 One connection per host
1. Connect to HOST twice through the dialog.
   - **Expect:** The second connect returns quickly; one HOST entry.
2. Open a remote terminal and a remote folder.
   - **Expect:** Both work without new credential prompts.

### SSH-004 Engine provisioning
1. On a fresh HOST (no `~/.agent-studio-server`), connect.
   - **Expect:** Connect succeeds (slower the first time); `~/.agent-studio-server/<id>/dist/cli.js` and `natives/claude-agent-sdk-<os>-<arch>-<ver>/claude` exist.
2. Reconnect.
   - **Expect:** No re-upload (fast).
3. On a host without node.
   - **Expect:** The connect error mentions "requires Node.js (>=18)".
4. On a host with Node 16.
   - **Expect:** "Remote Node.js is too old (v16…); need >=18."
5. On a host without npm (and no cached native).
   - **Expect:** An error mentioning that npm is required.

### SSH-005 Remote engine start and tunnel
1. After connecting, start a remote session.
   - **Expect:** It runs; the engine daemon process is running on HOST.
2. Leave an older engine folder under `~/.agent-studio-server/`, then reconnect.
   - **Expect:** The old folder is removed (unless a running process uses it).
3. Against a server with `AllowStreamLocalForwarding no`.
   - **Expect:** The connect error says the server doesn't support Unix-socket forwarding.

### SSH-006 Saved hosts and auto-reconnect
1. Connect HOST, quit and relaunch.
   - **Expect:** HOST reconnects automatically and its sessions reappear.
2. Stop HOST's sshd and relaunch.
   - **Expect:** HOST is listed as "lost" with Reconnect.
3. Inspect `remote-hosts.json`.
   - **Expect:** No plain-text password.

### SSH-007 Health, recovery and reconnect
1. Briefly drop the network.
   - **Expect:** HOST shows "reconnecting", then "connected" again; open remote sessions resync.
2. Keep the network down for over a minute.
   - **Expect:** It becomes "lost".
3. Restore the network and wait about 15–120 s.
   - **Expect:** It reconnects on its own.
4. Click Reconnect while lost.
   - **Expect:** "reconnecting" right away, then connected or an error banner.

### SSH-008 Remote Hosts dialog
1. Gear menu → Remote Hosts with no hosts.
   - **Expect:** "No remote hosts yet. Connect one to get started."
2. With HOST connected.
   - **Expect:** A row with "connected" and a Disconnect button.
3. With HOST lost.
   - **Expect:** Reconnect and Forget buttons.

### SSH-009 Disconnect / forget
1. Disconnect HOST.
   - **Expect:** HOST leaves the list; its workspaces, tabs and sessions disappear.
2. Relaunch.
   - **Expect:** HOST is not reconnected.

### SSH-010 Remote folder picker
1. Command palette → new session → "Browse folder…" for HOST.
   - **Expect:** "Open Remote Folder" at the remote home, showing subfolders only (sorted) and "..".
2. Click a folder, then "..".
   - **Expect:** It navigates down and back up.
3. Type `/tmp` and press Enter.
   - **Expect:** Jumps to /tmp.
4. Click New folder, type `a/b`, press Enter.
   - **Expect:** Error "Folder name can’t contain “/” or be “.” or “..”."
5. Type `newdir`, press Enter.
   - **Expect:** It's created and you're inside it.
6. Press Escape in the new-folder field.
   - **Expect:** The field disappears.
7. Click "Open newdir".
   - **Expect:** The picker closes and a session starts in that folder; the Explorer shows it.

### SSH-011 Remote workspaces survive reconnects
1. With a remote file tab open, drop and restore the connection, then click Refresh in the Explorer and reopen the file.
   - **Expect:** It loads; no "Project is not open" error.

### SSH-012 Remote file and git operations
1. In `~/proj` on HOST, run Quick Open, Changes, Discard, a branch switch and a Git Graph.
   - **Expect:** Same behaviour as local.
2. In a remote repo with a huge generated diff, open Changes.
   - **Expect:** An error about exceeding the display limit rather than a hang.

## Skills library

### SKILL-001 Skills Manager window
1. Gear menu → Skills.
   - **Expect:** The overlay opens, showing the library, a header (New, Scan, Expand, Close) and the library path footer.
2. Double-click the header.
   - **Expect:** Expands to near full screen; double-click again restores.
3. Open the New skill dialog and press Escape.
   - **Expect:** Only the dialog closes. Escape again closes the manager.

### SKILL-002 Skill list
1. With a library containing skills, some marked active.
   - **Expect:** "Active" and "Collected" groups with counts, sorted by name; the same name from several sources appears once.
2. Add a library skill whose SKILL.md has no frontmatter.
   - **Expect:** It's listed by folder name with a red error icon ("Missing frontmatter").
3. With an empty library and nothing pending.
   - **Expect:** "Library empty — Scan to collect skills".

### SKILL-003 Scan
1. Put a new skill in HOST's `~/.claude/skills` and open the manager.
   - **Expect:** Toast "1 new skill awaiting approval"; it appears under "Pending approval".
2. Reject it and click Scan again.
   - **Expect:** It isn't offered again.
3. Disconnect HOST and Scan.
   - **Expect:** HOST appears under "Disconnected".

### SKILL-004 Approve / reject
1. Click ✓ on a pending skill.
   - **Expect:** Toast "Added "<name>" to the library"; it moves to Collected (inactive).
2. Select a pending skill.
   - **Expect:** A note "Pending approval — scanned from <host> · personal skills…" with Reject and Approve buttons.
3. Approve a pending skill whose name already exists in the library.
   - **Expect:** An error toast "A library skill named … already exists"; it stays pending.
4. "Approve all" with 3 pending.
   - **Expect:** "Approved 3 skills".

### SKILL-005 Viewer
1. Select a skill with resources.
   - **Expect:** Files listed under its row; SKILL.md preview has no frontmatter block.
2. Toggle Raw.
   - **Expect:** The verbatim file including frontmatter.
3. Select a PNG resource.
   - **Expect:** "Binary file (N KB) — preview not available".
4. A resource >2 MB.
   - **Expect:** Ends with "… (truncated)".

### SKILL-006 Edit
1. Select a library skill's SKILL.md and click the pencil.
   - **Expect:** A textarea with Cancel and Save.
2. Edit and press Ctrl/Cmd+S.
   - **Expect:** Toast "Saved"; the viewer shows the new text.
3. Select a pending skill.
   - **Expect:** No pencil; double-click doesn't edit.

### SKILL-007 New skill
1. Click New and enter `my skill/x`.
   - **Expect:** A skill named `my skill-x` is created, Active and selected, with a template SKILL.md.
2. Create the same name again.
   - **Expect:** Error toast "… already exists".

### SKILL-008 Duplicate
1. Select an active skill → Duplicate.
   - **Expect:** The prompt is pre-filled with "<name>-copy".
2. Submit.
   - **Expect:** Toast "Duplicated as "<name>-copy""; the copy is Active and selected.

### SKILL-009 Delete
1. Select a library skill → Delete.
   - **Expect:** "Delete "<name>"?" / "This permanently removes it from the app library."
2. Confirm.
   - **Expect:** Toast "Deleted "<name>""; the selection clears; its folder is gone.

### SKILL-010 Active toggle
1. Tick a Collected skill's checkbox.
   - **Expect:** It moves to Active immediately and stays after reopening the manager.

### SKILL-011 Library folder footer
1. With no selection, click the open-folder button.
   - **Expect:** The OS file manager opens `<userData>/skills` (created if missing).
2. Select a library skill and click copy path.
   - **Expect:** Toast "Path copied"; the clipboard holds that skill's folder.

### SKILL-012 Disconnected hosts
1. With HOST lost, open the manager and click Reconnect next to HOST.
   - **Expect:** A reconnect attempt starts (HOST status becomes reconnecting).

### SKILL-013 Project Skills tab and injection
1. Activity bar → Skills view for REPO.
   - **Expect:** Sections "In this project", "Personal" (if any) and "Active skills".
2. Click Inject on an active skill.
   - **Expect:** Toast "Injected "<name>" into REPO"; it appears under "In this project"; its button now reads "Update".
3. Delete a file from the library copy, then Update.
   - **Expect:** The project copy no longer has that file.
4. Tick two skills and click "Inject selected (2)".
   - **Expect:** "Injected 2 skills into REPO".
5. Click "Show all (N)".
   - **Expect:** Inactive library skills are listed too.
6. Right-click a row → Copy as @mention.
   - **Expect:** The clipboard holds "@<name>".
7. Repeat the inject on a HOST workspace.
   - **Expect:** `~/proj/.claude/skills/<name>` exists on HOST.

## Pure logic worth unit-testing

Import specifiers in `src/` never carry a `.ts` extension (e.g. `'./types'`,
`'../../shared/types'`); the existing `scripts/check-*.mjs` import modules with an
explicit `.ts` under Node ≥22.18 type stripping, so any module whose own relative
imports are extension-less only works there if those imports are type-only or the
module has none.

| File | Function(s) | What it does | Imports |
|---|---|---|---|
| `src/main/git/parseStatus.ts` | `parseGitStatus` | Parses `git status --porcelain=v2 --branch -z` into branch, upstream, ahead/behind and changes (renames take origPath from the next NUL token; conflicts; untracked) | type-only `../../shared/types` (no ext); no Node/electron |
| `src/main/git/parseLog.ts` | `parseGitLog`, `LOG_FORMAT` | Splits \x1e/\x1f-delimited log output into commits (parents, author, ms date, refs from `%D`, subject) | type-only `../../shared/types`; none else |
| `src/main/git/worktree.ts` | `parseWorktreeInfo` | Turns rev-parse lines plus a short sha into root, repo, repoRoot, branch (null if "HEAD"), head, linked | runtime `child_process`, `path`, `util`, type `ssh2`, relative `../ssh-exec` (no ext) — test needs those resolvable |
| `src/main/providers/local.ts` | `assertRepoRelative`, `assertBranchName`, `gitError`, `isMissingInHead` | Git path/branch validation and stderr classification | heavy: `child_process`, `fs`, `path`, relative `../git/*`, `../textFile`, `../fileList`, `../../shared/*` (no ext) — consider extracting |
| `src/main/fileList.ts` | `capFiles`, `IGNORED_DIRS`, `MAX_LISTED_FILES` (`walkFiles` touches fs) | Dedupe and cap the quick-open list at 50k, order-preserving | Node `fs`, `path`; no relative imports |
| `src/main/textFile.ts` | `ensureText`, `MAX_TEXT_FILE_SIZE` | Rejects >5 MB ("too large (X MB)") or NUL in the first 8000 bytes ("binary"); else utf8 | none (uses global `Buffer`) |
| `src/main/ssh-exec.ts` | `shellQuote` | POSIX single-quote escaping | type-only `ssh2` |
| `src/main/provider-registry.ts` | `ProviderRegistry` (`add`/`get`/`find`/`close`/`dropHost`/`clear`) | Dedupe by id; re-root SSH folders after a reconnect; keepFolders semantics | none (already tested by `scripts/check-provider-registry.mjs`) |
| `src/main/media-protocol.ts` | `resolveSite` (exported); `parseRange`, `joinUnderRoot`, `withIndexFallback` (private) | Range parsing (suffix, clamp, 416), root-escape refusal, index.html fallback | electron `protocol`/`session`, relative `./ipc` — extract private helpers to test |
| `src/main/remote-hosts.ts` | (none pure) | — | electron `safeStorage`, `fs` |
| `src/main/skills-library.ts` | `parseFrontmatter`, `sanitizeName`, `assertWithin`, `assertSkillDir`, `resolveWithin` (all private) | Frontmatter name/description incl. folded/literal blocks; name sanitising; path confinement | electron `app`, `fs`, `path` — extract to test |
| `src/shared/types.ts` | `workspaceId`, `engineHostKey` | Workspace id normalisation (`kind:host:root`, trailing slashes); engine host key | none |
| `src/shared/mediaUrl.ts` | `wsHostId`, `mediaStreamUrl`, `mediaSiteUrl`, `isStreamHost` | FNV-1a host handle ("ws"+16 hex); URL builders with encoding | none |
| `src/shared/previewLinks.ts` | `classifyPreviewNav` | Classifies preview navigation: external / in-page / project / ignore | none (tested by `scripts/check-preview-links.mjs`) |
| `src/shared/webTypes.ts` | `webMimeType`, `isHtml` | Web asset MIME table; html/htm/xhtml detection | none |
| `src/shared/imageTypes.ts`, `videoTypes.ts`, `pdfTypes.ts` | `imageMimeType`, `videoMimeType`, `pdfMimeType`, `MAX_IMAGE_FILE_SIZE` | Extension → MIME | none |
| `src/renderer/src/fuzzy.ts` | `fuzzyMatch` | DP subsequence match with consecutive/start/boundary bonuses and +1000 basename bonus for slash-free queries; returns positions | none |
| `src/renderer/src/gitgraph/graph.ts` | `Graph` (`loadCommits`, `getWidth`, `render`) | Lane layout for the commit graph | type-only `./types` (no ext); constructor/render use DOM (`document`/SVG), so test layout via a DOM shim or by extracting vertex/branch layout |
| `src/renderer/src/tabs-store.ts` | `isAgentTab`, `tabInSession`, `visibleTabs`, `fileTabId`, `diffTabId`, `gitGraphTabId`, `browserTabId`, `terminalTabId`, `newChatTabId`, `chatTabId`, `planTabId`, `htmlTabId`; store reducers `open`/`close`/`closeOthers`/`pruneChats` | Tab identity, per-session visibility, preview-slot reuse, neighbour activation | `zustand`, type-only `../../shared/types` (no ext); reducers testable via `useTabsStore.getState()` |
| `src/renderer/src/editor-buffer-store.ts` | `bufferContent`; store `ensure`/`setContent`/`markSaved`/`discard`/`prune` | Dirty tracking (content vs baseline) | `zustand` |
| `src/renderer/src/diff-view-store.ts` | `isSideBySide` | Side-by-side default true unless explicitly false | `zustand` |
| `src/renderer/src/workspace.ts` | `sessionInWorkspace`, `workspaceForSession`, `hostKeyForSession`, `normRoot`, `groupKey` | Session ↔ workspace matching (same host, cwd under root; longest root wins) | type-only `../../shared/acp`, `../../shared/types` (no ext) |
| `src/renderer/src/git-info-store.ts` | `gitInfoKey` | Cache key `"<host|local> <cwd>"` | `zustand`, type-only shared |
| `src/renderer/src/components/FileIcon.tsx` | `fileIconStyle` | Filename/extension → Seti glyph and colour | no imports (TSX: needs a JSX-capable loader) |
| `src/renderer/src/components/editors.tsx` | `isMarkdown`, `relativeToRoot`, `baseName`; private `normalizePath`, `resolveMarkdownImageSrc`, `dirName` | Markdown extension check; root-relative paths; `.`/`..` collapse; markdown image src resolution | imports `monaco-editor`, React, stores — extract helpers to test |
| `src/renderer/src/components/GitPanel.tsx` | private `buildGroups`, `buildTree`/`emitDir` | Group status into Conflicts/Staged/Changes/Untracked; fold single-child dir chains | imports monaco tree widget — extract to test |
| `src/renderer/src/components/FileTree.tsx` | private `sortEntries`, `parentOf`, `joinPath`, `relativeTo` | Folders-first sort with `.git` hidden; path helpers | imports monaco — extract to test |
| `src/renderer/src/components/BranchSwitcher.tsx` | inline `items` memo | Local + remote-only branch list (strip remote prefix, skip if local exists) | extract to test |
| `src/renderer/src/components/BrowserPane.tsx` | private `toUrl` | Adds `https://` when no http(s) scheme | React — extract |
| `src/renderer/src/components/GitGraphView.tsx` | private `refBadges`, `relTime`, `headHash`, `shortHash` | `%D` refs → badges; relative time strings | React, CSS import — extract |
| `src/renderer/src/components/SkillsManager.tsx` | private `stripFrontmatter`, `sourceRank`, `describeOrigin`, `formatSize` | SKILL.md frontmatter strip; source ranking; size formatting | React, lucide, react-markdown — extract |
