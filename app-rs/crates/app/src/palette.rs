//! SESS-001/002: the New Session picker — the command palette's "targets"
//! step (the palette's command list itself is NAV-011, Phase 2). Lists open
//! folders (none until Phase 4), the host's projects (`listProjects`), the
//! folders of live sessions, then "Browse folder…" (local; remote hosts come
//! with SSH in Phase 3). Typing ranks rows with the palette's fuzzy rules.
//! What it lists and how it ranks is `studio_core::new_session`.

use gpui::{div, prelude::*, px, rgb, Context, Entity, EventEmitter, FontWeight, MouseButton, SharedString, Subscription, Window};
use gpui_component::input::{Enter, Escape, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use studio_core::new_session::{new_session_targets, rank_targets, ProjectRef, Target, TargetAction, TargetInput};
use studio_core::session::SessionMeta;
use ui::assets::icon;
use ui::theme::*;

pub enum PaletteEvent {
    Pick(TargetAction),
    Close,
}

impl EventEmitter<PaletteEvent> for Palette {}

pub struct Palette {
    input: Entity<TextareaState>,
    sessions: Vec<SessionMeta>,
    projects: Option<Vec<ProjectRef>>,
    targets: Vec<Target>,
    active: usize,
    _subs: Vec<Subscription>,
}

impl Palette {
    pub fn new(sessions: Vec<SessionMeta>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx
            .new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder("Select a project or browse a folder to start a session"));
        let subs = vec![cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })];
        input.update(cx, |s, cx| s.focus(window, cx));
        let mut p = Palette { input, sessions, projects: None, targets: Vec::new(), active: 0, _subs: subs };
        p.rebuild();
        p
    }

    pub fn set_projects(&mut self, projects: Vec<ProjectRef>, cx: &mut Context<Self>) {
        self.projects = Some(projects);
        self.rebuild();
        cx.notify();
    }

    fn rebuild(&mut self) {
        let input = TargetInput {
            workspaces: Vec::new(),
            projects: self.projects.clone().unwrap_or_default(),
            sessions: self.sessions.clone(),
            remote_hosts: Vec::new(),
            scope: None,
        };
        self.targets = new_session_targets(&input);
    }

    fn query(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The ranked rows: (index into targets, highlighted label chars).
    pub fn results(&self, cx: &gpui::App) -> Vec<(usize, Vec<usize>)> {
        rank_targets(&self.query(cx), &self.targets)
    }

    /// Probe: the labels and details of the ranked rows.
    #[cfg(feature = "screenshot")]
    pub fn probe_rows(&self, cx: &gpui::App) -> Vec<(String, String, String)> {
        self.results(cx)
            .into_iter()
            .map(|(i, _)| (self.targets[i].label.clone(), self.targets[i].detail.clone(), self.targets[i].badge.clone()))
            .collect()
    }

    /// Probe/screenshot: type a query.
    #[cfg(feature = "screenshot")]
    pub fn probe_type(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.replace_all(q.to_string(), window, cx));
        self.active = 0;
        cx.notify();
    }

    /// Probe: pick row `ix` as a click would.
    #[cfg(feature = "screenshot")]
    pub fn probe_choose(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.choose(ix, cx);
    }

    fn choose(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some((i, _)) = self.results(cx).get(ix).cloned() {
            cx.emit(PaletteEvent::Pick(self.targets[i].action.clone()));
        }
    }

    fn label_el(label: &str, positions: &[usize]) -> gpui::Div {
        // Matched chars in the accent colour (highlightMatch).
        let mut row = div().flex();
        let mut run = String::new();
        let mut run_hit = false;
        let flush = |row: gpui::Div, run: &mut String, hit: bool| {
            if run.is_empty() {
                return row;
            }
            let t = std::mem::take(run);
            row.child(div().when(hit, |d| d.text_color(rgb(ACCENT)).font_weight(FontWeight::SEMIBOLD)).child(t))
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
}

impl Render for Palette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let results = self.results(cx);
        let n = results.len();
        let active = self.active.min(n.saturating_sub(1));
        let list = div().id("palette-list").flex().flex_col().max_h(px(360.)).overflow_y_scroll().children(results.iter().enumerate().map(
            |(row, (i, pos))| {
                let t = &self.targets[*i];
                div()
                    .id(SharedString::from(format!("pal-{row}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(5.))
                    .cursor_pointer()
                    .when(row == active, |d| d.bg(rgb(SURFACE)))
                    .child(icon(if t.icon == "search" { "search" } else { "folder" }, px(14.), rgb(DIM)))
                    .child(Self::label_el(&t.label, pos).flex_none())
                    .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(rgb(FAINT)).child(t.detail.clone()))
                    .child(
                        div().flex_none().px_1().rounded_sm().bg(rgb(BG)).text_size(px(10.5)).text_color(rgb(DIM)).child(t.badge.clone()),
                    )
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.active != row {
                            this.active = row;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.choose(row, cx);
                        }),
                    )
            },
        ));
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
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                let a = this.active;
                this.choose(a, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(PaletteEvent::Close);
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Close)))
            .w(px(620.))
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER))
            .shadow_lg()
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .pt_2()
                    .text_size(px(11.5))
                    .text_color(rgb(DIM))
                    .child(icon("plus", px(12.), rgb(DIM)))
                    .child("New Session"),
            )
            .child(div().mx_2().my_1().px_2().py_1().rounded_md().bg(rgb(SURFACE)).child(Textarea::new(&self.input).appearance(false)))
            .child(if n == 0 {
                div().px_3().py_2().text_color(rgb(DIM)).child("No matches").into_any_element()
            } else {
                list.into_any_element()
            })
            .when(self.projects.is_none(), |d| {
                d.child(div().px_3().py_1().text_size(px(11.)).text_color(rgb(FAINT)).child("Loading projects…"))
            })
            .child(div().h(px(6.)))
    }
}
