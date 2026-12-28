//! The chat composer (COMP-001…COMP-009, CMD-001…CMD-006, CHAT-021 Mention):
//! a multi-line gpui-component `Textarea` (undo/redo, word motion, IME,
//! clipboard come from it) with the app's behaviour layered on top by
//! capturing its key actions before it sees them. Every decision (what a key
//! does, what Enter sends, the suggestion lists, history, drafts, the Mention
//! quote) is `studio_core::composer`; this file only wires it to the view.

use gpui::{
    div, img, prelude::*, pulsating_between, px, relative, rgb, Animation, AnimationExt, App, ClipboardEntry, ClipboardItem, Context,
    Entity, EventEmitter, FontWeight, MouseButton, SharedString, Subscription, Window,
};
use gpui_component::input::{Enter, Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use studio_core::composer::{
    self as logic, apply_command, apply_mention, cmd_suggestions, complete_command, key_action, mention_query, mention_suggestions,
    prompt_blocks, quote_selection, submit_action, Attachment, Command, CommandChoice, Drafts, HistoryDir, HistoryNav, Key, KeyAction,
    KeyCtx, Popup, RecentCommands, SkillRef, Submit,
};
use studio_core::models::{MenuRow, ModelPicker, Picker, Toolbar};
use studio_core::resume::{filter_conversations, is_session_id, resolve_resume_id, resume_detail, ResumeEntry, RESUME_MAX_ROWS};
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

/// COMP-001: grows with the text up to ~200 px (9 lines), then scrolls.
const MAX_ROWS: usize = 9;

pub enum ComposerEvent {
    /// Send these prompt blocks (images first, then text).
    Prompt(serde_json::Value),
    NewConversation,
    /// Switch to this past conversation.
    Resume(String),
    Cancel,
    /// The @-autosuggest needs the session's skills (once per typing run).
    LoadSkills,
    /// The /resume picker opened: list the conversations.
    LoadConversations,
    /// MODEL-001: picked a permission mode.
    SetMode(String),
    /// MODEL-002: picked a model.
    SetModel(String),
    /// MODEL-004: picked an effort level.
    SetEffort(String),
}

impl EventEmitter<ComposerEvent> for Composer {}

struct ResumePicker {
    /// None while loading.
    list: Option<Vec<ResumeEntry>>,
    highlight: usize,
}

pub struct Composer {
    input: Entity<TextareaState>,
    sid: Option<String>,
    drafts: Drafts,
    recent: RecentCommands,
    recent_path: Option<PathBuf>,
    nav: HistoryNav,
    history: Vec<String>,
    commands: Vec<Command>,
    skills: Vec<SkillRef>,
    /// The current "@" typing run already asked for the skills.
    skills_requested: bool,
    attachments: Vec<(Attachment, Arc<gpui::Image>)>,
    next_attachment: u64,
    working: bool,
    waiting: bool,
    usage_pct: Option<u32>,
    current_conversation: Option<String>,
    cmd_open: bool,
    cmd_highlight: usize,
    mention_open: bool,
    mention_highlight: usize,
    resume: Option<ResumePicker>,
    focused: bool,
    /// Text we put in the box ourselves: its Change event is not typing.
    programmatic: Option<String>,
    /// MODEL-001…005: what the toolbar pickers show.
    toolbar: Toolbar,
    /// An open picker menu (tag: "mode" | "model" | "effort").
    menu: Option<OpenMenu>,
    _subs: Vec<Subscription>,
}

impl Composer {
    pub fn new(recent_path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, MAX_ROWS).placeholder("Reply to Claude…"));
        let subs = vec![cx.subscribe_in(&input, window, Self::on_input_event)];
        let recent = recent_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<RecentCommands>(&s).ok())
            .unwrap_or_default();
        Composer {
            input,
            sid: None,
            drafts: Drafts::default(),
            recent,
            recent_path,
            nav: HistoryNav::default(),
            history: Vec::new(),
            commands: Vec::new(),
            skills: Vec::new(),
            skills_requested: false,
            attachments: Vec::new(),
            next_attachment: 0,
            working: false,
            waiting: false,
            usage_pct: None,
            current_conversation: None,
            cmd_open: false,
            cmd_highlight: 0,
            mention_open: false,
            mention_highlight: 0,
            resume: None,
            focused: false,
            programmatic: None,
            toolbar: Toolbar { placeholders: true, mode: None, model: None, effort: None },
            menu: None,
            _subs: subs,
        }
    }

    // ── fed by the workspace ─────────────────────────────────────────────────

    /// Switch to another session's draft (COMP-005). Attachments are local to
    /// the mounted composer, so they go (like the Electron remount).
    pub fn set_session(&mut self, sid: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.sid == sid {
            return;
        }
        if let Some(old) = &self.sid {
            let text = self.text(cx);
            self.drafts.set(old, &text);
        }
        self.sid = sid;
        let draft = self.sid.as_deref().map(|s| self.drafts.get(s).to_string()).unwrap_or_default();
        self.programmatic = Some(draft.clone());
        self.input.update(cx, |s, cx| {
            s.set_value(draft.clone(), window, cx);
            s.set_selected_range(draft.len()..draft.len(), cx);
        });
        self.attachments.clear();
        self.nav.clear();
        self.history.clear();
        self.commands.clear();
        self.skills.clear();
        self.skills_requested = false;
        self.close_popups();
        self.focus(window, cx);
        cx.notify();
    }

    /// Forget drafts of sessions that are gone.
    /// The recent commands, replaced (an Electron import rewrote them).
    pub fn set_recent(&mut self, r: RecentCommands) {
        self.recent = r;
    }

    pub fn prune_drafts(&mut self, live: &HashSet<String>) {
        self.drafts.prune(live);
    }

    pub fn set_history(&mut self, history: Vec<String>) {
        self.history = history;
    }

    pub fn set_state(
        &mut self,
        working: bool,
        waiting: bool,
        usage_pct: Option<u32>,
        commands: &[Command],
        conversation: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.working = working;
        self.waiting = waiting;
        self.usage_pct = usage_pct;
        if self.commands != commands {
            self.commands = commands.to_vec();
        }
        self.current_conversation = conversation;
        cx.notify();
    }

    /// MODEL-001…005: the pickers' state (from `PickerState::toolbar`).
    pub fn set_toolbar(&mut self, toolbar: Toolbar, cx: &mut Context<Self>) {
        if self.toolbar != toolbar {
            self.toolbar = toolbar;
            cx.notify();
        }
    }

    /// Probe: the open picker menu's tag and rows.
    #[cfg(feature = "screenshot")]
    pub fn probe_menu(&self, cx: &App) -> Option<(String, Vec<String>, bool)> {
        self.menu.as_ref().map(|m| (m.tag.clone(), m.menu.read(cx).labels(), m.menu.read(cx).submenu_open()))
    }

    /// Probe: open a picker as a click would ("mode" | "model" | "effort").
    #[cfg(feature = "screenshot")]
    pub fn probe_open_picker(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = gpui::point(px(200.), window.viewport_size().height - px(60.));
        self.open_picker(which, at, window, cx);
    }

    /// Screenshot: show the open picker's flyout.
    #[cfg(feature = "screenshot")]
    pub fn probe_open_flyout(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.as_ref().map(|m| m.menu.clone()) {
            m.update(cx, |m, cx| m.open_first_submenu(cx));
        }
    }

    /// Probe: choose a row of the open picker by id, as a click would.
    #[cfg(feature = "screenshot")]
    pub fn probe_choose(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.menu.as_ref().map(|m| m.menu.clone()) else { return false };
        m.update(cx, |m, cx| m.choose(id, cx))
    }

    #[cfg(feature = "screenshot")]
    pub fn toolbar(&self) -> &Toolbar {
        &self.toolbar
    }

    fn open_picker(&mut self, which: &str, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let rows = |p: &Picker| -> Vec<MenuItem> {
            let mut v = vec![MenuItem::Label(p.title.into())];
            v.extend(p.items.iter().map(row_item));
            v
        };
        let items = match which {
            "mode" => self.toolbar.mode.as_ref().map(rows),
            "effort" => self.toolbar.effort.as_ref().map(rows),
            "model" => match &self.toolbar.model {
                Some(ModelPicker::Menu { title, items, primary, legacy, start_open, .. }) => {
                    let by_id = |id: &String| items.iter().find(|r| &r.id == id).map(row_item);
                    let mut v = vec![MenuItem::Label((*title).into())];
                    v.extend(primary.iter().filter_map(by_id));
                    if !legacy.is_empty() {
                        v.push(MenuItem::Submenu {
                            label: "More models".into(),
                            items: legacy.iter().filter_map(by_id).collect(),
                            start_open: *start_open,
                            active: *start_open,
                        });
                    }
                    Some(v)
                }
                _ => None,
            },
            _ => None,
        };
        let Some(items) = items else { return };
        let menu = OpenMenu::new(items, at, which, window, cx, |this: &mut Self, tag, ev, window, cx| {
            if let MenuEvent::Chose(id) = ev {
                let id = id.to_string();
                cx.emit(match tag {
                    "mode" => ComposerEvent::SetMode(id),
                    "model" => ComposerEvent::SetModel(id),
                    _ => ComposerEvent::SetEffort(id),
                });
            }
            this.menu = None;
            this.focus(window, cx);
            cx.notify();
        })
        .above();
        self.menu = Some(menu);
        cx.notify();
    }

    pub fn set_skills(&mut self, skills: Vec<SkillRef>, cx: &mut Context<Self>) {
        self.skills = skills;
        cx.notify();
    }

    pub fn set_conversations(&mut self, list: Vec<ResumeEntry>, cx: &mut Context<Self>) {
        if let Some(p) = self.resume.as_mut() {
            p.list = Some(list);
            cx.notify();
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// CHAT-021 Mention: quote the thread selection into the draft, caret at the end.
    pub fn mention(&mut self, selection: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = quote_selection(&self.text(cx), selection);
        self.set_text(&text, window, cx);
        self.focus(window, cx);
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Screenshots: type into the box as if by hand.
    #[cfg(feature = "screenshot")]
    pub fn demo_type(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.insert(text.to_string(), window, cx));
    }

    /// Screenshots: a pasted image.
    #[cfg(feature = "screenshot")]
    pub fn demo_attach(&mut self, image: gpui::Image, cx: &mut Context<Self>) {
        self.attach(image, cx);
    }

    /// Probe: the open suggestion list and its labels, the attachment count,
    /// and the caret.
    #[cfg(feature = "screenshot")]
    pub fn probe_state(&self, cx: &App) -> (Option<Popup>, Vec<String>, usize, std::ops::Range<usize>) {
        let text = self.text(cx);
        let popup = self.popup(&text);
        let labels = match popup {
            Some(Popup::Command) => self.cmd_list(&text).into_iter().map(|c| format!("/{}", c.name)).collect(),
            Some(Popup::Mention) => self.mention_list(&text).into_iter().map(|s| format!("@{}", s.name)).collect(),
            Some(Popup::Resume) => self
                .resume_matches(&text)
                .map(|m| m.into_iter().map(|c| c.title.unwrap_or_default()).collect())
                .unwrap_or_else(|| vec!["(loading)".into()]),
            None => Vec::new(),
        };
        (popup, labels, self.attachments.len(), self.input.read(cx).selected_range())
    }

    // ── text helpers ─────────────────────────────────────────────────────────

    /// Replace the draft (undoable) and put the caret at its end.
    fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.programmatic = Some(text.to_string());
        self.input.update(cx, |s, cx| {
            s.replace_all(text.to_string(), window, cx);
            s.set_selected_range(text.len()..text.len(), cx);
        });
        if let Some(sid) = &self.sid {
            self.drafts.set(sid, text);
        }
        cx.notify();
    }

    fn close_popups(&mut self) {
        self.cmd_open = false;
        self.mention_open = false;
        self.resume = None;
    }

    fn on_input_event(&mut self, _: &Entity<TextareaState>, ev: &InputEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let text = self.text(cx);
                if let Some(sid) = &self.sid {
                    self.drafts.set(sid, &text);
                }
                if self.programmatic.take().as_deref() == Some(text.as_str()) {
                    cx.notify();
                    return;
                }
                // Typing (onChange): back to the live draft, re-open the suggestions.
                self.nav.reset();
                self.cmd_open = true;
                self.cmd_highlight = 0;
                self.mention_open = true;
                self.mention_highlight = 0;
                // One skills fetch per "@" typing run.
                if mention_query(&text).is_some() {
                    if !self.skills_requested {
                        self.skills_requested = true;
                        cx.emit(ComposerEvent::LoadSkills);
                    }
                } else {
                    self.skills_requested = false;
                }
                // Typing "/resume " opens the picker; the rest of the line filters it.
                if text.starts_with("/resume") && text["/resume".len()..].starts_with(char::is_whitespace) {
                    match self.resume.as_mut() {
                        Some(p) => p.highlight = 0,
                        None => self.open_resume(cx),
                    }
                } else {
                    self.resume = None;
                }
                cx.notify();
            }
            InputEvent::Focus => {
                self.focused = true;
                cx.notify();
            }
            InputEvent::Blur => {
                // Like the textarea's onBlur: suggestion lists close.
                self.focused = false;
                self.close_popups();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {}
        }
    }

    // ── suggestions ──────────────────────────────────────────────────────────

    fn cmd_list(&self, text: &str) -> Vec<Command> {
        if !self.cmd_open {
            return Vec::new();
        }
        cmd_suggestions(text, &self.commands, &self.recent)
    }

    fn mention_list(&self, text: &str) -> Vec<SkillRef> {
        if !self.mention_open {
            return Vec::new();
        }
        mention_suggestions(text, &self.skills)
    }

    fn resume_matches(&self, text: &str) -> Option<Vec<ResumeEntry>> {
        let p = self.resume.as_ref()?;
        let q = logic::parse_resume(text)?;
        Some(
            p.list.as_deref().map(|l| filter_conversations(l, &q).into_iter().take(RESUME_MAX_ROWS).cloned().collect()).unwrap_or_default(),
        )
    }

    fn popup(&self, text: &str) -> Option<Popup> {
        if self.resume_matches(text).is_some() {
            Some(Popup::Resume)
        } else if !self.mention_list(text).is_empty() {
            Some(Popup::Mention)
        } else if !self.cmd_list(text).is_empty() {
            Some(Popup::Command)
        } else {
            None
        }
    }

    fn open_resume(&mut self, cx: &mut Context<Self>) {
        self.resume = Some(ResumePicker { list: None, highlight: 0 });
        self.cmd_open = false;
        cx.emit(ComposerEvent::LoadConversations);
        cx.notify();
    }

    fn record(&mut self, name: &str) {
        self.recent.record(name);
        if let Some(p) = &self.recent_path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string(&self.recent) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    // ── keys ─────────────────────────────────────────────────────────────────

    /// Handle `key` before the text field does. Returns true when consumed.
    fn key(&mut self, key: Key, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // IME composition owns Enter/arrows/Escape.
        if self.input.read(cx).is_composing() {
            return false;
        }
        let text = self.text(cx);
        let sel = self.input.read(cx).selected_range();
        let ctx = KeyCtx {
            shift,
            working: self.working,
            popup: self.popup(&text),
            caret_first: logic::caret_on_first_line(&text, sel.start, sel.end),
            caret_last: logic::caret_on_last_line(&text, sel.start, sel.end),
        };
        let step = |i: usize, n: usize, fwd: bool| logic::wrap_step(i, n, fwd);
        match key_action(key, ctx) {
            KeyAction::ResumeNext | KeyAction::ResumePrev => {
                let n = self.resume_matches(&text).map_or(0, |m| m.len());
                if let Some(p) = self.resume.as_mut() {
                    p.highlight = step(p.highlight, n, key_action(key, ctx) == KeyAction::ResumeNext);
                }
            }
            KeyAction::ResumeCloseClear => {
                self.resume = None;
                self.set_text("", window, cx);
            }
            KeyAction::MentionNext | KeyAction::MentionPrev => {
                let n = self.mention_list(&text).len();
                self.mention_highlight = step(self.mention_highlight, n, key_action(key, ctx) == KeyAction::MentionNext);
            }
            KeyAction::MentionPick => {
                let list = self.mention_list(&text);
                if let Some(s) = list.get(self.mention_highlight.min(list.len().saturating_sub(1))) {
                    self.pick_mention(&s.name.clone(), window, cx);
                }
            }
            KeyAction::MentionClose => self.mention_open = false,
            KeyAction::CmdNext | KeyAction::CmdPrev => {
                let n = self.cmd_list(&text).len();
                self.cmd_highlight = step(self.cmd_highlight, n, key_action(key, ctx) == KeyAction::CmdNext);
            }
            KeyAction::CmdApply | KeyAction::CmdComplete => {
                let list = self.cmd_list(&text);
                if let Some(c) = list.get(self.cmd_highlight.min(list.len().saturating_sub(1))).cloned() {
                    let choice = if key_action(key, ctx) == KeyAction::CmdApply { apply_command(&c) } else { complete_command(&c) };
                    self.choose_command(choice, window, cx);
                }
            }
            KeyAction::CmdClose => self.cmd_open = false,
            KeyAction::HistoryOlder | KeyAction::HistoryNewer => {
                let dir = if key == Key::Up { HistoryDir::Older } else { HistoryDir::Newer };
                match self.nav.recall(dir, &self.history, &text) {
                    Some(t) => {
                        if t != text {
                            self.set_text(&t, window, cx);
                        }
                    }
                    None => return false,
                }
            }
            KeyAction::Cancel => cx.emit(ComposerEvent::Cancel),
            KeyAction::Send => self.send(window, cx),
            KeyAction::Default => return false,
        }
        cx.notify();
        true
    }

    fn pick_mention(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.mention_open = false;
        let t = apply_mention(&self.text(cx), name);
        self.set_text(&t, window, cx);
        self.focus(window, cx);
    }

    fn choose_command(&mut self, choice: CommandChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.cmd_open = false;
        match choice {
            CommandChoice::Fill(t) => {
                // Like the Electron app's setDraft: not typing, so no picker yet.
                self.set_text(&t, window, cx);
                self.focus(window, cx);
            }
            CommandChoice::Run(t) => self.run_text(&t, window, cx),
        }
    }

    /// The Send button / Enter.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        self.run_text(&text, window, cx);
    }

    fn run_text(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        match submit_action(raw, self.attachments.len()) {
            Submit::Nothing => {}
            Submit::NewConversation => {
                cx.emit(ComposerEvent::NewConversation);
                self.set_text("", window, cx);
                self.cmd_open = false;
            }
            Submit::Resume(arg) => self.submit_resume(&arg, window, cx),
            Submit::Prompt { text, record } => {
                if let Some(r) = record {
                    self.record(&r);
                }
                let atts: Vec<Attachment> = self.attachments.iter().map(|(a, _)| a.clone()).collect();
                cx.emit(ComposerEvent::Prompt(prompt_blocks(&text, &atts)));
                self.attachments.clear();
                self.cmd_open = false;
                self.nav.clear();
                self.set_text("", window, cx);
            }
        }
        cx.notify();
    }

    /// Enter on "/resume [arg]": an id (or unique id prefix) resumes directly,
    /// else the highlighted row, opening the picker first if needed.
    fn submit_resume(&mut self, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.resume.as_ref().and_then(|p| p.list.clone());
        if !arg.is_empty() {
            if let Some(named) = list.as_deref().and_then(|l| resolve_resume_id(l, arg)) {
                let id = named.session_id.clone();
                return self.resume_into(&id, window, cx);
            }
            if is_session_id(arg) {
                return self.resume_into(arg.trim(), window, cx);
            }
        }
        if self.resume.is_none() {
            if arg.is_empty() {
                self.set_text("/resume ", window, cx);
            }
            return self.open_resume(cx);
        }
        let text = self.text(cx);
        let matches = self.resume_matches(&text).unwrap_or_default();
        let hl = self.resume.as_ref().map_or(0, |p| p.highlight);
        if let Some(pick) = matches.get(hl.min(matches.len().saturating_sub(1))) {
            let id = pick.session_id.clone();
            self.resume_into(&id, window, cx);
        }
    }

    fn resume_into(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.resume = None;
        self.set_text("", window, cx);
        self.record("resume");
        self.nav.reset();
        if self.current_conversation.as_deref() != Some(id) {
            cx.emit(ComposerEvent::Resume(id.to_string()));
        }
    }

    // ── paste (COMP-004) ─────────────────────────────────────────────────────

    fn attach(&mut self, image: gpui::Image, cx: &mut Context<Self>) {
        let mime = image.format.mime_type();
        let mime = if mime.is_empty() { "image/png" } else { mime };
        let a = Attachment { id: self.next_attachment, mime_type: mime.to_string(), data: logic::base64_encode(&image.bytes) };
        self.next_attachment += 1;
        self.attachments.push((a, Arc::new(image)));
        cx.notify();
    }

    /// Images in the clipboard become attachments; anything else pastes as text.
    fn paste(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let images: Vec<gpui::Image> = item
            .entries()
            .iter()
            .filter_map(|e| match e {
                ClipboardEntry::Image(i) => Some(i.clone()),
                _ => None,
            })
            .collect();
        if images.is_empty() {
            return false;
        }
        for i in images {
            self.attach(i, cx);
        }
        true
    }

    // ── rendering ────────────────────────────────────────────────────────────

    fn render_popup(&self, text: &str, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let row = |id: SharedString, active: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(3.))
                .rounded_md()
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(SURFACE())))
                .hover(|d| d.bg(rgb(SURFACE())))
        };
        let frame = |id: &'static str| {
            div()
                .id(id)
                .absolute()
                .bottom(relative(1.))
                .left_0()
                .right_0()
                .mb_1()
                .p_1()
                .flex()
                .flex_col()
                .max_h(px(320.))
                .overflow_y_scroll()
                .rounded_lg()
                .bg(rgb(PANEL()))
                .border_1()
                .border_color(rgb(BORDER()))
                .shadow_md()
                .text_size(px(12.5))
        };
        let dim = |s: String| div().text_color(rgb(DIM())).truncate().child(s);
        match self.popup(text)? {
            Popup::Resume => {
                let p = self.resume.as_ref()?;
                let matches = self.resume_matches(text).unwrap_or_default();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
                let mut el = frame("resume-picker").child(
                    div()
                        .flex()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Resume a conversation")
                        .child(div().text_color(rgb(FAINT())).font_weight(FontWeight::NORMAL).child("↑↓ choose · Enter resume · Esc close")),
                );
                el = match &p.list {
                    None => el.child(div().px_2().py_1().text_color(rgb(DIM())).child("Loading conversations…")),
                    Some(l) if matches.is_empty() => el.child(div().px_2().py_1().text_color(rgb(DIM())).child(if l.is_empty() {
                        "No past conversations in this folder."
                    } else {
                        "No conversation matches."
                    })),
                    Some(_) => el.children(matches.iter().enumerate().map(|(i, c)| {
                        let id = c.session_id.clone();
                        let current = self.current_conversation.as_deref() == Some(c.session_id.as_str());
                        row(format!("resume-{i}").into(), i == p.highlight)
                            .child(div().flex_1().truncate().child(c.title.clone().unwrap_or_else(|| "Untitled conversation".into())))
                            .when(current, |d| d.child(tag("current")))
                            .child(dim(resume_detail(c, now)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.resume_into(&id, window, cx);
                                }),
                            )
                    })),
                };
                Some(el.into_any_element())
            }
            Popup::Mention => {
                let list = self.mention_list(text);
                Some(
                    frame("mention-suggest")
                        .children(list.into_iter().enumerate().map(|(i, s)| {
                            let name = s.name.clone();
                            row(format!("mention-{i}").into(), i == self.mention_highlight)
                                .child(div().text_color(rgb(ACCENT())).child(format!("@{}", s.name)))
                                .when(!s.description.is_empty(), |d| d.child(dim(s.description.clone())))
                                .when(s.scope == "host", |d| d.child(tag("personal")))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.pick_mention(&name, window, cx);
                                    }),
                                )
                        }))
                        .into_any_element(),
                )
            }
            Popup::Command => {
                let list = self.cmd_list(text);
                Some(
                    frame("cmd-suggest")
                        .children(list.into_iter().enumerate().map(|(i, c)| {
                            let recent = self.recent.contains(&c.name);
                            let cmd = c.clone();
                            row(format!("cmd-{i}").into(), i == self.cmd_highlight)
                                .child(div().text_color(rgb(ACCENT())).child(format!("/{}", c.name)))
                                .when(!c.description.is_empty(), |d| d.child(dim(c.description.clone())))
                                .when(recent, |d| d.child(div().text_color(rgb(FAINT())).child("◷")))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.choose_command(apply_command(&cmd), window, cx);
                                    }),
                                )
                        }))
                        .into_any_element(),
                )
            }
        }
    }
}

fn row_item(r: &MenuRow) -> MenuItem {
    MenuItem::action(r.id.clone(), r.name.clone()).checked(r.checked).description(r.description.clone())
}

impl Composer {
    /// MODEL-001…005: placeholders, then the mode / model / effort dropdowns
    /// (or the read-only model pill).
    fn render_pickers(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let tb = &self.toolbar;
        let chip = |id: &'static str, ic: &'static str, label: String, open: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(2.))
                .rounded_md()
                .text_color(rgb(DIM()))
                .cursor_pointer()
                .when(open, |d| d.bg(rgb(BG())))
                .hover(|d| d.bg(rgb(BG())).text_color(rgb(TEXT())))
                .child(icon(ic, px(12.), rgb(DIM())))
                .child(label)
                .child(icon("chevron-down", px(11.), rgb(FAINT())))
        };
        let open = |tag: &str| self.menu.as_ref().is_some_and(|m| m.tag == tag);
        let mut out = Vec::new();
        if tb.placeholders {
            for (ic, l) in [("zap", "Mode"), ("cpu", "Model")] {
                out.push(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .text_color(rgb(FAINT()))
                        .child(icon(ic, px(12.), rgb(FAINT())))
                        .child(l)
                        .with_animation(
                            SharedString::from(format!("ph-{l}")),
                            Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.35, 0.8)),
                            |d, t| d.opacity(t),
                        )
                        .into_any_element(),
                );
            }
        }
        if let Some(m) = &tb.mode {
            out.push(
                chip("picker-mode", "zap", m.label.clone(), open("mode"))
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| this.open_picker("mode", ev.position(), window, cx)))
                    .into_any_element(),
            );
        }
        match &tb.model {
            Some(ModelPicker::Menu { label, .. }) => out.push(
                chip("picker-model", "cpu", label.clone(), open("model"))
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| this.open_picker("model", ev.position(), window, cx)))
                    .into_any_element(),
            ),
            Some(ModelPicker::Pill { label }) => out.push(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .text_color(rgb(DIM()))
                    .child(icon("cpu", px(12.), rgb(DIM())))
                    .child(label.clone())
                    .into_any_element(),
            ),
            None => {}
        }
        if let Some(e) = &tb.effort {
            out.push(
                chip("picker-effort", "gauge", e.label.clone(), open("effort"))
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| this.open_picker("effort", ev.position(), window, cx)))
                    .into_any_element(),
            );
        }
        if let Some(m) = &self.menu {
            out.push(m.render());
        }
        out
    }
}

fn tag(label: &'static str) -> gpui::Div {
    div().flex_none().px_1().rounded_sm().bg(rgb(SURFACE())).text_color(rgb(DIM())).text_size(px(10.5)).child(label)
}

impl Render for Composer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text(cx);
        let can_send = !text.trim().is_empty() || !self.attachments.is_empty();
        let weak = cx.entity().downgrade();
        let popup = self.render_popup(&text, cx);

        let attachments = (!self.attachments.is_empty()).then(|| {
            div().flex().flex_wrap().gap_2().pb_2().children(self.attachments.iter().map(|(a, image)| {
                let id = a.id;
                div()
                    .relative()
                    .size(px(56.))
                    .rounded_md()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(BORDER()))
                    .child(img(image.clone()).size_full().object_fit(gpui::ObjectFit::Cover))
                    .child(
                        div()
                            .id(("att-remove", id as usize))
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .size(px(16.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(PANEL()))
                            .text_size(px(10.))
                            .cursor_pointer()
                            .child("×")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.attachments.retain(|(a, _)| a.id != id);
                                cx.notify();
                            })),
                    )
            }))
        });

        let toolbar = div()
            .flex()
            .items_center()
            .gap_2()
            .pt_1()
            .text_size(px(11.5))
            .children(self.render_pickers(cx))
            .when_some(self.usage_pct, |d, pct| {
                let color = if pct >= 90 {
                    RED()
                } else if pct >= 75 {
                    ORANGE()
                } else {
                    DIM()
                };
                d.child(div().text_color(rgb(color)).child(format!("{pct}% context")))
            })
            .child(div().flex_1())
            .child(if self.working {
                round_button("stop", "■", RED(), true).on_click(cx.listener(|_, _, _, cx| cx.emit(ComposerEvent::Cancel)))
            } else {
                round_button("send", "↑", ACCENT(), can_send).on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
            });

        let input = Textarea::new(&self.input)
            .appearance(false)
            .on_paste(move |item, _window, cx| weak.update(cx, |this, cx| this.paste(item, cx)).unwrap_or(false));

        div()
            .relative()
            .m_3()
            .mt_1()
            .flex()
            .flex_col()
            .when(self.waiting, |d| {
                d.child(div().pb_1().text_size(px(12.)).text_color(rgb(ORANGE())).child("Claude is waiting for your permission above."))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(rgb(SURFACE()))
                    .border_1()
                    .border_color(rgb(if self.focused { BORDER() } else { SURFACE() }))
                    .children(popup)
                    .children(attachments)
                    .child(
                        div()
                            .key_context("Composer")
                            .capture_action(cx.listener(|this, a: &Enter, window, cx| {
                                if a.secondary || this.key(Key::Enter, a.shift, window, cx) {
                                    if a.secondary {
                                        this.send(window, cx);
                                    }
                                    cx.stop_propagation();
                                }
                            }))
                            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                                if this.key(Key::Up, false, window, cx) {
                                    cx.stop_propagation();
                                }
                            }))
                            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                                if this.key(Key::Down, false, window, cx) {
                                    cx.stop_propagation();
                                }
                            }))
                            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                                if this.key(Key::Escape, false, window, cx) {
                                    cx.stop_propagation();
                                }
                            }))
                            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                                if this.key(Key::Tab, false, window, cx) {
                                    cx.stop_propagation();
                                }
                            }))
                            .text_size(px(13.5))
                            .child(input),
                    )
                    .child(toolbar),
            )
    }
}

fn round_button(id: &'static str, glyph: &'static str, color: u32, enabled: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(BG()))
        .bg(rgb(if enabled { color } else { FAINT() }))
        .when(enabled, |d| d.cursor_pointer())
        .child(glyph)
}
