//! The thread's cards: thinking blocks (CHAT-013), tool calls with inline
//! diffs and output (TOOL-001…005), the plan (TOOL-006), permission requests
//! (PERM-001/002/003) and question forms (PERM-005). What they show comes
//! from `studio_core::cards`; this file only draws it.
//!
//! Every piece of selectable text is a fragment numbered in the same order
//! `ThreadView::fragments` lists them — keep the two in step.

use super::*;
use gpui::{FontWeight, HighlightStyle, StrikethroughStyle};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use studio_core::cards::{self as logic, DiffKind, FieldKind, FormValues};
use ui::code;
use ui::markdown_view::{copy_button, MONO};

/// The answers of one open question form.
pub struct Form {
    pub values: FormValues,
    /// Text fields, by property key.
    pub inputs: HashMap<String, Entity<TextareaState>>,
    /// Each text field's edits go into `values` as they happen (PERM-005).
    subs: Vec<Subscription>,
}

/// A rounded, bordered card at 85 % of the thread width (as in the Electron app).
fn card(border: u32) -> gpui::Div {
    div().w(relative(0.85)).flex().flex_col().rounded(px(6.)).border_1().border_color(rgb(border)).bg(rgb(PANEL()))
}

fn card_title(icon_name: &str, label: &str, color: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(icon_name, px(15.), rgb(color)))
        .child(label.to_string())
}

/// A clickable header area that doesn't start a text selection.
fn clickable(id: SharedString) -> gpui::Stateful<gpui::Div> {
    div().id(id).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn spinner(id: SharedString, size: Pixels, color: u32) -> AnyElement {
    icon("loader-circle", size, rgb(color))
        .with_animation(id, Animation::new(Duration::from_millis(900)).repeat(), |s, t| {
            s.with_transformation(gpui::Transformation::rotate(gpui::percentage(t)))
        })
        .into_any_element()
}

impl ThreadView {
    /// Fragment `frag` of row `row` with highlights.
    fn frag(&self, row: usize, frag: usize, text: &str, hl: Vec<(std::ops::Range<usize>, HighlightStyle)>) -> SelectableText {
        let key = FragKey { row, frag };
        SelectableText::highlighted(key, text.to_string(), hl, &self.registry).selected(self.sel_of(row, frag, text))
    }

    fn toggle_in(set: &mut HashSet<String>, key: &str) {
        if !set.remove(key) {
            set.insert(key.to_string());
        }
    }

    // ── CHAT-013 thinking ───────────────────────────────────────────────────

    pub(super) fn render_thought(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let ThreadItem::Thought { id, text, started_at, ended_at } = &self.rows[ix].item else { return div().into_any_element() };
        let live = self.live.live_thought.as_deref() == Some(id.as_str());
        let open = !self.collapsed_thoughts.contains(id);
        let has_text = !text.trim().is_empty();
        let label = logic::thought_label(live, started_at.as_ref().and_then(|n| n.as_f64()), ended_at.as_ref().and_then(|n| n.as_f64()));
        let color = if live { SYN().keyword } else { DIM() };
        let brain = icon("brain", px(14.), rgb(color));
        let brain = if live {
            brain
                .with_animation(
                    SharedString::from(format!("brain-{id}")),
                    Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.35, 1.0)),
                    |s, t| s.opacity(t),
                )
                .into_any_element()
        } else {
            brain.into_any_element()
        };
        let key = id.clone();
        div()
            .w(relative(0.85))
            .flex()
            .flex_col()
            .child(
                clickable(SharedString::from(format!("thought-{id}")))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .py(px(3.))
                    .text_size(px(12.))
                    .text_color(rgb(color))
                    .when(has_text, |d| d.cursor_pointer().hover(|d| d.text_color(rgb(TEXT()))))
                    .child(brain)
                    .child(label)
                    .when(has_text, |d| d.child(icon(if open { "chevron-down" } else { "chevron-right" }, px(12.), rgb(DIM()))))
                    .when(has_text, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            Self::toggle_in(&mut this.collapsed_thoughts, &key);
                            this.selection = None;
                            this.list.remeasure_items(ix..ix + 1);
                            cx.notify();
                        }))
                    }),
            )
            .when(open && has_text, |d| {
                d.child(div().pl(px(20.)).pt(px(2.)).text_size(px(12.)).italic().text_color(rgb(DIM())).child(self.frag(
                    ix,
                    0,
                    text,
                    Vec::new(),
                )))
            })
            .into_any_element()
    }

    // ── TOOL-001…005 tool cards ─────────────────────────────────────────────

    pub(super) fn render_tool(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // MEDIA-004: images the tool returned, under the header even while collapsed.
        let tool_images = self.image_els(ix, super::media::ImgStyle::Tool, cx);
        let row = &self.rows[ix];
        let (ThreadItem::Tool { id, .. }, Some(tc)) = (&row.item, row.card.clone()) else { return div().into_any_element() };
        let id = id.clone();
        let open = tc.has_content && self.expanded_tools.contains(&id);
        let running = tc.status == "run";
        let failed = matches!(&row.item, ThreadItem::Tool { status, .. } if status == "failed");
        let status_el = match tc.status {
            "ok" => icon("check", px(13.), rgb(GREEN())).into_any_element(),
            "err" => icon("x", px(13.), rgb(RED())).into_any_element(),
            _ => spinner(SharedString::from(format!("spin-{id}")), px(13.), DIM()),
        };
        let key = id.clone();
        let full_title = tc.full_title.clone();
        let header = clickable(SharedString::from(format!("tool-{id}")))
            // TOOL-001: the full title (paths) on hover.
            .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(full_title.clone()).build(window, cx))
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(6.))
            .when(tc.has_content, |d| d.cursor_pointer().hover(|d| d.bg(rgb(SURFACE()))))
            .child(icon(tc.meta.icon, px(13.), rgb(ACCENT())))
            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(11.)).text_color(rgb(QUOTE())).child(self.frag(
                ix,
                0,
                &tc.title,
                Vec::new(),
            )))
            .when_some(tc.stat, |d, s| {
                d.child(
                    div()
                        .flex()
                        .gap(px(5.))
                        .text_size(px(11.))
                        .when(s.add > 0, |d| d.child(div().text_color(rgb(GREEN())).child(format!("+{}", s.add))))
                        .when(s.del > 0, |d| d.child(div().text_color(rgb(RED())).child(format!("−{}", s.del)))),
                )
            })
            .child(status_el)
            .when(tc.has_content, |d| {
                d.child(icon(if open { "chevron-down" } else { "chevron-right" }, px(13.), rgb(DIM())))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_tool(&key, cx)))
            });

        let mut body = div().flex().flex_col().gap(px(6.)).px(px(9.)).pb(px(9.));
        if open {
            let mut frag = 1;
            for (si, s) in tc.sections.iter().enumerate() {
                match s {
                    logic::CardSection::Diff { path, rows } => {
                        let mut bx = div().flex().flex_col().rounded(px(4.)).border_1().border_color(rgb(BORDER())).overflow_hidden();
                        if let Some(p) = path {
                            bx = bx.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(11.))
                                    .text_color(rgb(DIM()))
                                    .bg(rgb(BG()))
                                    .border_b_1()
                                    .border_color(rgb(BORDER()))
                                    .child(self.frag(ix, frag, p, Vec::new())),
                            );
                            frag += 1;
                        }
                        let mut lines = div()
                            .id(SharedString::from(format!("diff-{id}-{si}")))
                            .flex()
                            .flex_col()
                            .py(px(6.))
                            .bg(rgb(BG()))
                            .max_h(px(300.))
                            .overflow_y_scroll()
                            .font_family(MONO)
                            .text_size(px(11.))
                            .line_height(relative(1.5));
                        for d in rows {
                            let (bg, gutter) = match d.kind {
                                DiffKind::Add => (Some(DIFF_ADD_BG()), GREEN()),
                                DiffKind::Del => (Some(DIFF_DEL_BG()), RED()),
                                DiffKind::Ctx => (None, DIM()),
                            };
                            lines = lines.child(
                                div()
                                    .flex()
                                    .px_2()
                                    .min_h(px(16.5))
                                    .when_some(bg, |r, c| r.bg(gpui::rgba(c)))
                                    .child(div().flex_none().w(px(12.)).text_color(rgb(gutter)).child(d.gutter()))
                                    .child(div().flex_1().min_w_0().child(self.frag(ix, frag, &d.text, Vec::new()))),
                            );
                            frag += 1;
                        }
                        body = body.child(bx.child(lines));
                    }
                    logic::CardSection::Output(o) => {
                        let hl = if o.parts.iter().any(|p| p.reminder) {
                            // System reminders dimmed (TOOL-005).
                            let mut at = 0;
                            let mut v = Vec::new();
                            for p in &o.parts {
                                if p.reminder {
                                    v.push((
                                        at..at + p.text.len(),
                                        HighlightStyle {
                                            color: Some(rgb(FAINT()).into()),
                                            font_style: Some(gpui::FontStyle::Italic),
                                            ..Default::default()
                                        },
                                    ));
                                }
                                at += p.text.len();
                            }
                            v
                        } else {
                            o.lang.as_deref().and_then(|l| self.highlights.get(l, &o.body)).map(|h| code::styles(&h)).unwrap_or_default()
                        };
                        let copy = copy_button(SharedString::from(format!("out-{id}-{si}")), o.body.clone(), window, cx);
                        body = body.child(
                            div()
                                .flex()
                                .flex_col()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(BORDER()))
                                .bg(rgb(BG()))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .items_center()
                                        .pl_2()
                                        .pr_1()
                                        .py(px(2.))
                                        .bg(rgb(PANEL()))
                                        .border_b_1()
                                        .border_color(rgb(BORDER()))
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(rgb(DIM()))
                                                .child(o.lang.as_deref().map(str::to_uppercase).unwrap_or_else(|| "OUTPUT".into())),
                                        )
                                        .child(copy),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("outbox-{id}-{si}")))
                                        .p_2()
                                        .max_h(px(260.))
                                        .overflow_y_scroll()
                                        .font_family(MONO)
                                        .text_size(px(11.))
                                        .line_height(relative(1.5))
                                        .child(self.frag(ix, frag, &o.body, hl)),
                                ),
                        );
                        frag += 1;
                    }
                }
            }
        }

        let tint = failed;
        card(if tint { RED() } else { BORDER() })
            .relative()
            .when(tint, |d| d.bg(gpui::rgba(FAILED_BG())))
            .child(header)
            .when(!tool_images.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).px(px(9.)).pb(px(9.)).children(tool_images)))
            .when(open, |d| d.child(body))
            // TOOL-002: a pulsing line along the bottom while running.
            .when(running, |d| {
                d.child(div().absolute().left_0().right_0().bottom_0().h(px(2.)).bg(rgb(ACCENT())).with_animation(
                    SharedString::from(format!("run-{id}")),
                    Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.1, 0.8)),
                    |d, t| d.opacity(t),
                ))
            })
            .into_any_element()
    }

    // ── TOOL-006 plan ───────────────────────────────────────────────────────

    pub(super) fn render_plan(&self, ix: usize) -> AnyElement {
        let ThreadItem::Plan { entries, .. } = &self.rows[ix].item else { return div().into_any_element() };
        let mut c = card(BORDER()).px_3().py(px(10.)).gap_1().child(card_title("list-todo", "Plan", ACCENT()).mb_1());
        for (i, e) in logic::plan_entries(entries).iter().enumerate() {
            let hl = if e.done {
                vec![(
                    0..e.text.len(),
                    HighlightStyle {
                        strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }),
                        color: Some(rgb(DIM()).into()),
                        ..Default::default()
                    },
                )]
            } else {
                Vec::new()
            };
            c = c.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_none().w(px(14.)).text_color(rgb(if e.done { GREEN() } else { DIM() })).child(if e.done {
                        "✓"
                    } else {
                        "○"
                    }))
                    .child(div().flex_1().min_w_0().child(self.frag(ix, i, &e.text, hl))),
            );
        }
        c.into_any_element()
    }

    // ── PERM-001/002/003 permission requests ────────────────────────────────

    pub(super) fn render_permission(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let plan_images = std::cell::RefCell::new(self.image_els(ix, super::media::ImgStyle::Markdown, cx).into_iter().map(Some).collect());
        let row = &self.rows[ix];
        let ThreadItem::Permission { id, request_id, request, resolved } = &row.item else { return div().into_any_element() };
        let title = request.pointer("/toolCall/title").and_then(Value::as_str);
        let plan = row.blocks.clone();
        let mut c = card(if resolved.is_none() { ORANGE() } else { BORDER() }).px_3().py(px(10.)).gap_2();
        let mut head =
            div().flex().items_center().justify_between().child(card_title("shield-question-mark", "Permission required", ORANGE()));
        if plan.is_some() {
            // PERM-003: "Open in tab" waits for editor tabs (Phase 4); the plan can be copied.
            head = head.child(copy_button(SharedString::from(format!("plan-copy-{id}")), plan_text(request), window, cx));
        }
        c = c.child(head);
        if let Some(t) = title {
            c = c.child(div().text_size(px(12.)).text_color(rgb(QUOTE())).child(self.frag(ix, 0, t, Vec::new())));
        }
        if let Some(blocks) = plan {
            let ctx = MdContext {
                row: ix,
                first_frag: usize::from(title.is_some()),
                id,
                selection: self.selection,
                registry: &self.registry,
                highlights: &self.highlights,
                images: Some(&plan_images),
            };
            c = c.child(
                div()
                    .id(SharedString::from(format!("plan-{id}")))
                    .p_3()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(BORDER()))
                    .bg(rgb(BG()))
                    .max_h(px(420.))
                    .overflow_y_scroll()
                    .child(markdown_view::render(&blocks, &ctx, window, cx)),
            );
        }
        match resolved {
            Some(r) => c = c.child(div().text_size(px(12.)).text_color(rgb(DIM())).child(logic::permission_resolved(request, r))),
            None => {
                let mut bar = div().flex().flex_wrap().gap_2();
                for (i, a) in logic::permission_actions(request).into_iter().enumerate() {
                    let allow = a.option_id.as_deref().is_some_and(|o| {
                        request["options"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|x| x["optionId"].as_str() == Some(o) && x["kind"].as_str().is_some_and(|k| k.starts_with("allow")))
                    });
                    let (rid, oid) = (request_id.clone(), a.option_id.clone());
                    bar = bar.child(
                        crate::workspace::button(
                            SharedString::from(format!("{request_id}-{i}")),
                            a.label,
                            if allow { GREEN() } else { TEXT() },
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(ThreadEvent::Answer { request_id: rid.clone(), option: oid.clone() })),
                        ),
                    );
                }
                c = c.child(bar);
            }
        }
        c.into_any_element()
    }

    // ── PERM-005 question forms ─────────────────────────────────────────────

    pub(super) fn render_elicitation(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ThreadItem::Elicitation { request_id, request, resolved, .. } = &self.rows[ix].item else { return div().into_any_element() };
        let (request_id, request, resolved) = (request_id.clone(), request.clone(), resolved.clone());
        let message = request["message"].as_str().filter(|m| !m.is_empty()).map(str::to_string);
        let mut c = card(if resolved.is_none() { ORANGE() } else { BORDER() }).px_3().py(px(10.)).gap_2().child(card_title(
            "circle-question-mark",
            "Question",
            ACCENT(),
        ));
        if let Some(m) = &message {
            c = c.child(self.frag(ix, 0, m, Vec::new()));
        }
        if let Some(r) = &resolved {
            return c.child(div().text_size(px(12.)).text_color(rgb(DIM())).child(logic::elicitation_resolved(r))).into_any_element();
        }
        let fields = logic::form_fields(&request);
        let form = self.forms.entry(request_id.clone()).or_insert_with(|| Form {
            values: FormValues::default(),
            inputs: HashMap::new(),
            subs: Vec::new(),
        });
        for f in fields.iter().filter(|f| f.kind == FieldKind::Text) {
            if !form.inputs.contains_key(&f.key) {
                let ph = f.placeholder.clone().unwrap_or_default();
                let st = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).placeholder(ph));
                // Like the Electron input's onChange: every edit sets the value, so a
                // field typed in and cleared again is sent as "" (never typed: absent).
                let (rid, key) = (request_id.clone(), f.key.clone());
                form.subs.push(cx.subscribe(&st, move |this, st, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let v = st.read(cx).value().to_string();
                        this.form_text(&rid, &key, v);
                    }
                }));
                form.inputs.insert(f.key.clone(), st);
            }
        }
        let values = form.values.clone();
        let inputs = form.inputs.clone();
        let mut fields_el = div().flex().flex_col().gap_3();
        for (fi, f) in fields.iter().enumerate() {
            let mut fe = div().flex().flex_col().gap_1();
            if let Some(t) = &f.title {
                fe = fe.child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(t.clone()));
            }
            if let Some(d) = &f.description {
                fe = fe.child(div().text_size(px(12.)).text_color(rgb(DIM())).child(d.clone()));
            }
            match f.kind {
                FieldKind::Single | FieldKind::Multi => {
                    for (oi, o) in f.options.iter().enumerate() {
                        let multi = f.kind == FieldKind::Multi;
                        let checked = if multi { values.picked(&f.key, &o.value) } else { values.str(&f.key) == Some(o.value.as_str()) };
                        let mark = if multi {
                            div()
                                .size(px(14.))
                                .flex_none()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(rgb(if checked { ACCENT() } else { BORDER() }))
                                .when(checked, |d| d.bg(rgb(ACCENT())))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(checked, |d| d.child(icon("check", px(11.), rgb(BG()))))
                        } else {
                            div()
                                .size(px(14.))
                                .flex_none()
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(if checked { ACCENT() } else { BORDER() }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(checked, |d| d.child(div().size(px(7.)).rounded_full().bg(rgb(ACCENT()))))
                        };
                        let (rid, key, val) = (request_id.clone(), f.key.clone(), o.value.clone());
                        fe = fe.child(
                            clickable(SharedString::from(format!("opt-{request_id}-{fi}-{oi}")))
                                .flex()
                                .items_center()
                                .gap_2()
                                .py(px(2.))
                                .cursor_pointer()
                                .child(mark)
                                .child(div().text_size(px(12.5)).child(o.value.clone()))
                                .when_some(o.description.clone(), |d, desc| {
                                    d.child(div().text_size(px(12.)).text_color(rgb(DIM())).child(format!("— {desc}")))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| this.form_pick(&rid, &key, &val, multi, cx))),
                        );
                    }
                }
                FieldKind::Text => {
                    if let Some(st) = inputs.get(&f.key) {
                        fe = fe.child(
                            div()
                                .id(SharedString::from(format!("field-{request_id}-{fi}")))
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(BORDER()))
                                .bg(rgb(BG()))
                                .cursor_text()
                                // Keep the thread from taking the focus / starting a selection.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(Textarea::new(st).appearance(false)),
                        );
                    }
                }
            }
            fields_el = fields_el.child(fe);
        }
        let (rid, rid2) = (request_id.clone(), request_id.clone());
        c.child(fields_el)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        crate::workspace::button(SharedString::from(format!("{request_id}-submit")), "Submit", ACCENT())
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| this.form_submit(&rid, cx))),
                    )
                    .child(
                        crate::workspace::button(SharedString::from(format!("{request_id}-skip")), "Skip", DIM())
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| this.form_skip(&rid2, cx))),
                    ),
            )
            .into_any_element()
    }

    /// TOOL-003: expand / collapse a tool card.
    pub fn toggle_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        Self::toggle_in(&mut self.expanded_tools, id);
        self.selection = None;
        if let Some(ix) = self.rows.iter().position(|r| r.item.id() == id) {
            self.list.remeasure_items(ix..ix + 1);
        }
        cx.notify();
    }

    /// A radio (`multi` false) or checkbox option was clicked.
    pub fn form_pick(&mut self, request_id: &str, key: &str, value: &str, multi: bool, cx: &mut Context<Self>) {
        if let Some(form) = self.forms.get_mut(request_id) {
            if multi {
                form.values.toggle(key, value);
            } else {
                form.values.set(key, Value::String(value.to_string()));
            }
        }
        cx.notify();
    }

    /// The text field `key` of an open form (created when the form is drawn; probe).
    #[cfg(feature = "screenshot")]
    pub fn form_input(&self, request_id: &str, key: &str) -> Option<Entity<TextareaState>> {
        self.forms.get(request_id)?.inputs.get(key).cloned()
    }

    /// A text field changed (every keystroke, as Electron's onChange).
    fn form_text(&mut self, request_id: &str, key: &str, value: String) {
        if let Some(form) = self.forms.get_mut(request_id) {
            form.values.set(key, Value::String(value));
        }
    }

    /// The answers a submit would send now (probe).
    #[cfg(feature = "screenshot")]
    pub fn form_answer(&self, request_id: &str) -> Option<Value> {
        self.forms.get(request_id).map(|f| f.values.accept())
    }

    /// Submit: what was picked and typed, in first-edit order (PERM-005).
    pub fn form_submit(&mut self, request_id: &str, cx: &mut Context<Self>) {
        let Some(form) = self.forms.get(request_id) else { return };
        cx.emit(ThreadEvent::Elicit { request_id: request_id.to_string(), response: form.values.accept() });
    }

    /// Skip declines; the turn goes on (PERM-005).
    pub fn form_skip(&mut self, request_id: &str, cx: &mut Context<Self>) {
        cx.emit(ThreadEvent::Elicit { request_id: request_id.to_string(), response: logic::decline() });
    }
}
