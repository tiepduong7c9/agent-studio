//! Prompts the app sent into a chat (AppMessageCard.tsx): the engine's
//! task-update notices as cards — title, status chip, "Open task", the reply
//! as markdown folded behind "Show more", notes and the steps folded away
//! (CHAT-023, AGENT-007, NAV-017) — and any other "[Agent Studio]" message
//! as a quiet system line (CHAT-022). What they say comes from
//! `studio_core::app_messages`; this file only draws it.
//!
//! Selectable text, in `ThreadView::fragments` order: a system line's text;
//! for tasks, each reply's markdown fragments, card after card.

use super::*;
use gpui::{linear_color_stop, linear_gradient, FontWeight};
use studio_core::app_messages::{self as logic, AppMessage, TaskCardView, TaskStatus, FOLD_PX};
use ui::markdown_view::MONO;

/// A user row that is an app message, parsed once when the row changes.
pub struct AppRow {
    pub msg: AppMessage,
    pub cards: Vec<TaskCardView>,
    /// Each update's reply as markdown (None = no reply text).
    pub replies: Vec<Option<Rc<Vec<Block>>>>,
}

impl AppRow {
    /// None for a prompt the user wrote.
    pub fn parse(text: &str, meta: Option<&Value>, link: impl Fn(&mut Vec<Block>)) -> Option<AppRow> {
        let msg = logic::parse_app_message(text, meta)?;
        let (cards, replies) = match &msg {
            AppMessage::System { .. } => (Vec::new(), Vec::new()),
            AppMessage::Tasks { updates } => (
                updates.iter().map(logic::task_card_view).collect(),
                updates
                    .iter()
                    .map(|u| {
                        (!u.reply.is_empty()).then(|| {
                            let b = safe::or_fallback(
                                "markdown of a task reply",
                                || {
                                    let mut b = markdown::parse(&u.reply);
                                    link(&mut b);
                                    b
                                },
                                || markdown::plain_blocks(&u.reply),
                            );
                            Rc::new(b)
                        })
                    })
                    .collect(),
            ),
        };
        Some(AppRow { msg, cards, replies })
    }

    /// The selectable fragments, in drawing order.
    pub fn fragments(&self) -> Vec<Fragment<'_>> {
        match &self.msg {
            AppMessage::System { text } => vec![plain(text)],
            AppMessage::Tasks { .. } => self.replies.iter().flatten().flat_map(|b| markdown::fragments(b)).collect(),
        }
    }
}

/// The card's accent (`--appmsg-accent`).
fn accent(s: TaskStatus) -> u32 {
    match s {
        TaskStatus::Done => LANE_DONE,
        TaskStatus::Waiting => YELLOW(),
        TaskStatus::Exited => DIM(),
        TaskStatus::Failed => RED(),
    }
}

fn note(text: impl Into<SharedString>) -> gpui::Div {
    div().mt(px(6.)).text_size(px(12.)).italic().text_color(rgb(DIM())).child(text.into())
}

fn line(icon_name: &str, text: String, color: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .mt(px(6.))
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(icon(icon_name, px(12.), rgb(color)))
        .child(div().min_w_0().child(text))
}

impl ThreadView {
    /// The task sessions "Open task" can open (task id → sid), for the chat on
    /// screen (`useTaskSession`, computed by the workspace from the session list).
    pub fn set_task_sessions(&mut self, map: HashMap<String, String>, cx: &mut Context<Self>) {
        if self.task_sessions != map {
            self.task_sessions = map;
            cx.notify();
        }
    }

    /// The card width (85 % of the thread, minus the gutter) for the fold estimate.
    fn card_width(&self) -> f32 {
        ((self.list_width - 54.) * 0.85 - 24.).max(200.)
    }

    pub(super) fn render_app(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(app) = self.rows[ix].app.clone() else { return div().into_any_element() };
        let id = self.rows[ix].item.id().to_string();
        match &app.msg {
            AppMessage::System { text } => div()
                .w(relative(0.85))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(5.))
                .text_size(px(12.))
                .text_color(rgb(DIM()))
                .border_1()
                .border_color(rgb(SURFACE()))
                .rounded(px(6.))
                .child(icon("info", px(12.), rgb(DIM())))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child("Agent Studio"))
                .child(div().min_w_0().child(self.text(ix, text)))
                .into_any_element(),
            AppMessage::Tasks { updates } => {
                let mut col = div().w(relative(0.85)).flex().flex_col().gap(px(8.));
                let mut frag = 0;
                let width = self.card_width();
                for (i, (u, view)) in updates.iter().zip(&app.cards).enumerate() {
                    let key = format!("{id}#{i}");
                    let reply = app.replies.get(i).cloned().flatten();
                    let el = self.render_task_card(ix, &key, u, view, reply.as_ref(), frag, width, window, cx);
                    frag += reply.map_or(0, |b| markdown::fragments(&b).len());
                    col = col.child(el);
                }
                col.into_any_element()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_task_card(
        &mut self,
        ix: usize,
        key: &str,
        u: &logic::TaskUpdate,
        v: &TaskCardView,
        reply: Option<&Rc<Vec<Block>>>,
        first_frag: usize,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = accent(u.status);
        let tall = reply.is_some() && logic::reply_is_tall(&u.reply, width);
        let expanded = self.expanded_replies.contains(key);
        let folded = tall && !expanded;
        let steps_open = self.open_steps.contains(key);
        let tip = v.title_tip.clone();
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .min_w_0()
            .child(icon("list-checks", px(14.), rgb(color)))
            .child(
                div()
                    .id(SharedString::from(format!("task-title-{key}")))
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .tooltip(move |_, cx| cx.new(|_| crate::chrome::Tip(tip.clone().into())).into())
                    .child(u.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(9.))
                    .text_size(px(10.5))
                    .text_color(rgb(color))
                    .bg(rgb(mix(color, PANEL(), 0.14)))
                    .border_1()
                    .border_color(rgb(mix(color, PANEL(), 0.35)))
                    .child(v.chip),
            );
        if let Some(sid) = self.task_sessions.get(&u.task_id).cloned() {
            head = head.child(
                div()
                    .id(SharedString::from(format!("task-open-{key}")))
                    .relative()
                    .children(self.hit(format!("task-open-{}", u.task_id)))
                    .ml_auto()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(rgb(ACCENT()))
                    .border_1()
                    .border_color(rgb(SURFACE()))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(SURFACE())))
                    .tooltip(|_, cx| cx.new(|_| crate::chrome::Tip("Open the task's chat".into())).into())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadEvent::OpenSession(sid.clone()))))
                    .child(icon("square-arrow-out-up-right", px(12.), rgb(ACCENT())))
                    .child("Open task"),
            );
        }
        let mut body = div().flex().flex_col().min_w_0().flex_1().px_3().pt(px(8.)).pb(px(10.)).text_size(px(13.)).child(head);
        match reply {
            Some(blocks) => {
                let ctx = MdContext {
                    row: ix,
                    first_frag,
                    id: key,
                    selection: self.selection,
                    registry: &self.registry,
                    highlights: &self.highlights,
                    images: None,
                };
                let md = markdown_view::render(blocks, &ctx, window, cx);
                let mut r = div().relative().mt(px(6.)).flex().flex_col().min_w_0();
                if let Some(n) = v.lead_note {
                    r = r.child(note(n).mt_0());
                }
                r = r.child(md);
                if let Some(n) = &v.cut_note {
                    r = r.child(note(n.clone()));
                }
                if folded {
                    r = r.max_h(px(FOLD_PX)).overflow_hidden().child(div().absolute().left_0().right_0().bottom_0().h(px(66.)).bg(
                        linear_gradient(
                            180.,
                            linear_color_stop(gpui::Hsla::from(rgba(PANEL() << 8)), 0.),
                            linear_color_stop(gpui::Hsla::from(rgb(PANEL())), 1.),
                        ),
                    ));
                }
                body = body.child(r);
            }
            None => body = body.child(note(v.empty.unwrap_or_default())),
        }
        if tall {
            let k = key.to_string();
            body = body.child(
                div()
                    .id(SharedString::from(format!("task-more-{key}")))
                    .relative()
                    .children(self.hit(format!("task-more-{}", u.task_id)))
                    .mt(px(2.))
                    .text_size(px(12.))
                    .text_color(rgb(ACCENT()))
                    .cursor_pointer()
                    .hover(|d| d.underline())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cards_toggle(&mut this.expanded_replies, &k);
                        this.selection = None;
                        this.list.remeasure_items(ix..ix + 1);
                        cx.notify();
                    }))
                    .child(if expanded { "Show less" } else { "Show more" }),
            );
        }
        if let Some(t) = v.interrupted {
            body = body.child(line("circle-slash", t.into(), DIM()));
        }
        if let Some(e) = &v.error {
            body = body.child(line("triangle-alert", e.clone(), RED()));
        }
        for w in &v.waiting {
            body = body.child(line("shield-question-mark", w.clone(), YELLOW()));
        }
        if let Some(label) = &v.steps_label {
            let k = key.to_string();
            let toggle = div()
                .id(SharedString::from(format!("task-steps-{key}")))
                .relative()
                .children(self.hit(format!("task-steps-{}", u.task_id)))
                .flex()
                .items_center()
                .gap(px(3.))
                .text_size(px(11.))
                .text_color(rgb(DIM()))
                .cursor_pointer()
                .hover(|d| d.text_color(rgb(TEXT())))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cards_toggle(&mut this.open_steps, &k);
                    this.list.remeasure_items(ix..ix + 1);
                    cx.notify();
                }))
                .child(icon(if steps_open { "chevron-down" } else { "chevron-right" }, px(12.), rgb(DIM())))
                .child(label.clone());
            let mut steps = div().mt(px(8.)).flex().flex_col().child(toggle);
            if steps_open {
                let mut list = div().mt(px(4.)).pl(px(15.)).flex().flex_col().gap(px(2.));
                if let Some(e) = &v.earlier_label {
                    list = list.child(div().text_size(px(11.)).italic().text_color(rgb(DIM())).child(e.clone()));
                }
                for s in &v.steps {
                    let c = match s.icon {
                        "check" => LANE_DONE,
                        "x" => RED(),
                        _ => DIM(),
                    };
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .text_size(px(11.))
                            .font_family(MONO)
                            .text_color(rgb(mix(TEXT(), BG(), 0.8)))
                            .child(icon(s.icon, px(11.), rgb(c)))
                            .child(div().min_w_0().truncate().child(s.title.clone())),
                    );
                }
                steps = steps.child(list);
            }
            body = body.child(steps);
        }
        div()
            .flex()
            .rounded(px(6.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(SURFACE()))
            .bg(rgb(PANEL()))
            .child(div().w(px(3.)).flex_none().bg(rgb(color)))
            .child(body)
            .into_any_element()
    }
}

/// What the tasks probe reads of an app-message row.
#[cfg(feature = "screenshot")]
#[derive(Debug)]
pub struct ProbeAppRow {
    pub ix: usize,
    pub system: Option<String>,
    pub task_ids: Vec<String>,
    pub chips: Vec<&'static str>,
    /// "Open task" target per card.
    pub open: Vec<Option<String>>,
    pub tall: Vec<bool>,
    pub expanded: Vec<bool>,
    pub steps_open: Vec<bool>,
    pub earlier: Vec<Option<String>>,
}

#[cfg(feature = "screenshot")]
impl ThreadView {
    /// Card buttons record their bounds here (the roster's hit map) for real clicks.
    pub fn set_hits(&mut self, hits: HitMap) {
        self.hits = Some(hits);
    }

    pub fn probe_app_rows(&self) -> Vec<ProbeAppRow> {
        let width = self.card_width();
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(ix, r)| {
                let app = r.app.as_deref()?;
                let id = r.item.id();
                let mut p = ProbeAppRow {
                    ix,
                    system: None,
                    task_ids: Vec::new(),
                    chips: Vec::new(),
                    open: Vec::new(),
                    tall: Vec::new(),
                    expanded: Vec::new(),
                    steps_open: Vec::new(),
                    earlier: Vec::new(),
                };
                match &app.msg {
                    AppMessage::System { text } => p.system = Some(text.clone()),
                    AppMessage::Tasks { updates } => {
                        for (i, (u, v)) in updates.iter().zip(&app.cards).enumerate() {
                            let key = format!("{id}#{i}");
                            p.task_ids.push(u.task_id.clone());
                            p.chips.push(v.chip);
                            p.open.push(self.task_sessions.get(&u.task_id).cloned());
                            p.tall.push(!u.reply.is_empty() && logic::reply_is_tall(&u.reply, width));
                            p.expanded.push(self.expanded_replies.contains(&key));
                            p.steps_open.push(self.open_steps.contains(&key));
                            p.earlier.push(v.earlier_label.clone());
                        }
                    }
                }
                Some(p)
            })
            .collect()
    }

    /// Scroll so row `ix` starts at the top of the thread.
    pub fn probe_reveal(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.) });
        cx.notify();
    }

    /// CHAT-018: each row's (up, down) rail connectors.
    pub fn probe_rails(&self) -> Vec<(bool, bool)> {
        (0..self.rows.len()).map(|ix| rail_segments(|i| self.rows.get(i).map(|r| on_rail(&r.item)), ix)).collect()
    }
}

impl ThreadView {
    /// Probe: an invisible child recording the parent's painted bounds under `key`.
    #[cfg(feature = "screenshot")]
    fn hit(&self, key: String) -> Option<AnyElement> {
        let hits = self.hits.clone()?;
        Some(
            gpui::canvas(
                move |b, _, _| {
                    hits.borrow_mut().insert(key.clone(), b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    #[cfg(not(feature = "screenshot"))]
    fn hit(&self, _key: String) -> Option<AnyElement> {
        None
    }
}

fn cards_toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}

fn rgba(v: u32) -> gpui::Rgba {
    gpui::rgba(v)
}
