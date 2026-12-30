//! The command palette (NAV-011/012, SESS-001/002): the command list ("New
//! Session", "Go to Session", "Open Sessions Board"), then the New Session
//! targets — open folders (none until Phase 4), the host's projects
//! (`listProjects`), the folders of live sessions, "Browse folder…" (local;
//! remote hosts come with SSH in Phase 3) — optionally scoped to one host by a
//! board column. Escape (or Backspace on an empty query) on the targets steps
//! back to the commands and drops the scope. What it lists and how it ranks is
//! `studio_core::{navigation, new_session}`.

use gpui::{div, prelude::*, px, rgb, Context, Entity, EventEmitter, FontWeight, MouseButton, SharedString, Subscription, Window};
use gpui_component::input::{Backspace, Enter, Escape, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use studio_core::navigation::{keeps_open, palette_chrome, palette_commands, palette_key, rank_palette, KeyAction, PaletteItem, Step};
use studio_core::new_session::{new_session_targets, ProjectRef, Target, TargetAction, TargetInput};
use studio_core::session::SessionMeta;
use ui::assets::icon;
use ui::theme::*;

pub enum PaletteEvent {
    Pick(TargetAction),
    GoToSession,
    OpenBoard,
    Close,
}

impl EventEmitter<PaletteEvent> for Palette {}

pub struct Palette {
    input: Entity<TextareaState>,
    sessions: Vec<SessionMeta>,
    projects: Option<Vec<ProjectRef>>,
    step: Step,
    /// A board column's host (`Some(None)` = this machine).
    scope: Option<Option<String>>,
    targets: Vec<Target>,
    active: usize,
    _subs: Vec<Subscription>,
}

impl Palette {
    pub fn new(sessions: Vec<SessionMeta>, step: Step, scope: Option<Option<String>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1));
        let subs = vec![cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })];
        input.update(cx, |s, cx| s.focus(window, cx));
        let mut p = Palette { input, sessions, projects: None, step, scope, targets: Vec::new(), active: 0, _subs: subs };
        p.rebuild();
        p.set_placeholder(window, cx);
        p
    }

    fn set_placeholder(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ch = palette_chrome(self.step, self.scope.as_ref().map(|h| h.as_deref()));
        self.input.update(cx, |s, cx| s.set_placeholder(ch.placeholder, window, cx));
    }

    pub fn set_projects(&mut self, projects: Vec<ProjectRef>, cx: &mut Context<Self>) {
        self.projects = Some(projects);
        self.rebuild();
        cx.notify();
    }

    #[cfg(feature = "screenshot")]
    pub fn step(&self) -> Step {
        self.step
    }

    fn rebuild(&mut self) {
        let input = TargetInput {
            workspaces: Vec::new(),
            projects: self.projects.clone().unwrap_or_default(),
            sessions: self.sessions.clone(),
            remote_hosts: Vec::new(),
            scope: self.scope.clone(),
        };
        self.targets = new_session_targets(&input);
    }

    fn query(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The rows of this step: commands or targets as palette items.
    fn items(&self) -> Vec<PaletteItem> {
        match self.step {
            Step::Commands => palette_commands(!self.sessions.is_empty()),
            Step::Targets => self
                .targets
                .iter()
                .map(|t| PaletteItem {
                    key: t.key.clone(),
                    icon: t.icon,
                    label: t.label.clone(),
                    detail: t.detail.clone(),
                    badge: t.badge.clone(),
                })
                .collect(),
        }
    }

    /// The ranked rows: (index into items, highlighted label chars).
    pub fn results(&self, cx: &gpui::App) -> Vec<(usize, Vec<usize>)> {
        rank_palette(&self.query(cx), &self.items())
    }

    /// Probe: (label, detail, badge) of the ranked rows.
    #[cfg(feature = "screenshot")]
    pub fn probe_rows(&self, cx: &gpui::App) -> Vec<(String, String, String)> {
        let items = self.items();
        self.results(cx).into_iter().map(|(i, _)| (items[i].label.clone(), items[i].detail.clone(), items[i].badge.clone())).collect()
    }

    /// Probe: the crumb and the input's placeholder.
    #[cfg(feature = "screenshot")]
    pub fn probe_chrome(&self) -> studio_core::navigation::PaletteChrome {
        palette_chrome(self.step, self.scope.as_ref().map(|h| h.as_deref()))
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_type(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.replace_all(q.to_string(), window, cx));
        self.active = 0;
        cx.notify();
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(ix, window, cx);
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        if step == Step::Commands {
            self.scope = None;
            self.rebuild();
        }
        self.active = 0;
        self.input.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.set_placeholder(window, cx);
        cx.notify();
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.items();
        let Some((i, _)) = self.results(cx).get(ix).cloned() else { return };
        let key = items[i].key.clone();
        match self.step {
            Step::Commands => match key.as_str() {
                "new-session" => self.go(Step::Targets, window, cx),
                "goto-session" => cx.emit(PaletteEvent::GoToSession),
                _ => cx.emit(PaletteEvent::OpenBoard),
            },
            Step::Targets => {
                let action = self.targets[i].action.clone();
                // A remote "Browse folder…" keeps the palette (Phase 3's picker).
                if !keeps_open(&key) {
                    cx.emit(PaletteEvent::Pick(action));
                }
            }
        }
    }

    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match palette_key(self.step, key, &self.query(cx)) {
            Some(KeyAction::Back) => {
                self.go(Step::Commands, window, cx);
                true
            }
            Some(KeyAction::Close) => {
                cx.emit(PaletteEvent::Close);
                true
            }
            None => false,
        }
    }

    fn label_el(label: &str, positions: &[usize]) -> gpui::Div {
        highlighted(label, positions)
    }
}

/// `highlightMatch`: matched chars in the accent colour.
pub fn highlighted(label: &str, positions: &[usize]) -> gpui::Div {
    let mut row = div().flex();
    let mut run = String::new();
    let mut run_hit = false;
    let flush = |row: gpui::Div, run: &mut String, hit: bool| {
        if run.is_empty() {
            return row;
        }
        let t = std::mem::take(run);
        row.child(div().when(hit, |d| d.text_color(rgb(ACCENT())).font_weight(FontWeight::SEMIBOLD)).child(t))
    };
    for (i, ch) in label.chars().enumerate() {
        let hit = positions.contains(&i);
        if hit != run_hit {
            row = flush(row, &mut run, run_hit);
            run_hit = hit;
        }
        run.push(ch);
    }
    flush(row, &mut run, run_hit)
}

fn row_icon(name: &str) -> &'static str {
    match name {
        "search" => "search",
        "add" => "plus",
        "robot" => "users",
        "editor-layout" => "square-kanban",
        _ => "folder",
    }
}

impl Render for Palette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.items();
        let results = self.results(cx);
        let n = results.len();
        let active = self.active.min(n.saturating_sub(1));
        let list = div().id("palette-list").flex().flex_col().max_h(px(360.)).overflow_y_scroll().children(results.iter().enumerate().map(
            |(row, (i, pos))| {
                let t = &items[*i];
                div()
                    .id(SharedString::from(format!("pal-{row}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(5.))
                    .cursor_pointer()
                    .when(row == active, |d| d.bg(rgb(SURFACE())))
                    .child(icon(row_icon(t.icon), px(14.), rgb(DIM())))
                    .child(Self::label_el(&t.label, pos).flex_none())
                    .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(rgb(FAINT())).child(t.detail.clone()))
                    .when(!t.badge.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px_1()
                                .rounded_sm()
                                .bg(rgb(BG()))
                                .text_size(px(10.5))
                                .text_color(rgb(DIM()))
                                .child(t.badge.clone()),
                        )
                    })
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.active != row {
                            this.active = row;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.choose(row, window, cx);
                        }),
                    )
            },
        ));
        let crumb = palette_chrome(self.step, self.scope.as_ref().map(|h| h.as_deref())).crumb;
        div()
            .id("palette")
            .key_context("Palette")
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                let n = this.results(cx).len();
                this.active = (this.active + 1).min(n.saturating_sub(1));
                cx.stop_propagation();
                cx.notify();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.active = this.active.saturating_sub(1);
                cx.stop_propagation();
                cx.notify();
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                cx.stop_propagation();
                let a = this.active;
                this.choose(a, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.key("Escape", window, cx);
            }))
            .capture_action(cx.listener(|this, _: &Backspace, window, cx| {
                if this.key("Backspace", window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Close)))
            .w(px(620.))
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .shadow_lg()
            .text_size(px(13.))
            .when_some(crumb, |d, c| {
                d.child(
                    div()
                        .id("palette-crumb")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .pt_2()
                        .text_size(px(11.5))
                        .text_color(rgb(DIM()))
                        .child(icon("plus", px(12.), rgb(DIM())))
                        .child(c),
                )
            })
            .child(div().mx_2().my_1().px_2().py_1().rounded_md().bg(rgb(SURFACE())).child(Textarea::new(&self.input).appearance(false)))
            .child(if n == 0 {
                div().px_3().py_2().text_color(rgb(DIM())).child("No matches").into_any_element()
            } else {
                list.into_any_element()
            })
            .when(self.step == Step::Targets && self.projects.is_none(), |d| {
                d.child(div().px_3().py_1().text_size(px(11.)).text_color(rgb(FAINT())).child("Loading projects…"))
            })
            .child(div().h(px(6.)))
    }
}
