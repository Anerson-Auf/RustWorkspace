use super::*;

pub(super) struct Resizing {
    pub bar: Divider,
    pub ratio: u16,
    start: f32,
    queued: bool,
}

fn along(axis: Axis, p: Point<Pixels>) -> f32 {
    match axis {
        Axis::Columns => p.x.into(),
        Axis::Rows => p.y.into(),
    }
}

fn place(f: Frame) -> Div {
    div()
        .absolute()
        .left(px(f.x))
        .top(px(f.y))
        .w(px(f.w))
        .h(px(f.h))
        .overflow_hidden()
}

impl Shell {
    pub(super) fn resize_move(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.resizing else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.finish_resize(false, cx);
            return;
        }
        let ratio = r.bar.dragged(along(r.bar.axis, e.position) - r.start);
        if r.ratio == ratio {
            return;
        }
        r.ratio = ratio;
        self.view.layout.resize(r.bar.id, ratio);
        if !r.queued {
            r.queued = true;
            cx.on_next_frame(w, |s, _, _| {
                if let Some(r) = &mut s.resizing {
                    r.queued = false;
                    let cmd = Request::Resize(r.bar.id, r.ratio, false);
                    s.send(cmd);
                }
            });
        }
        cx.notify();
    }

    pub(super) fn resize_end(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Cx) {
        if let Some(r) = &mut self.resizing {
            let delta = along(r.bar.axis, e.position) - r.start;
            if delta.abs() > 0.5 {
                r.ratio = r.bar.dragged(delta);
            }
        }
        self.finish_resize(false, cx);
    }

    pub(super) fn finish_resize(&mut self, cancel: bool, cx: &mut Cx) {
        if let Some(r) = self.resizing.take() {
            let ratio = if cancel { r.bar.ratio } else { r.ratio };
            self.view.layout.resize(r.bar.id, ratio);
            self.send(Request::Resize(r.bar.id, ratio, true));
            cx.notify();
        }
    }

    fn divider(&self, bar: Divider, cx: &mut Cx) -> impl IntoElement {
        let vertical = bar.axis == Axis::Columns;
        let active = self.resizing.as_ref().is_some_and(|r| r.bar.id == bar.id);
        let hint = self.t("Drag to resize · Double-click to balance");
        place(bar.bounds)
            .id(("divider", bar.id))
            .aria_label(hint)
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(if active { 0x336857 } else { LIFT }))
            .hover(|b| b.bg(rgb(0x426658)))
            .cursor(if vertical {
                CursorStyle::ResizeLeftRight
            } else {
                CursorStyle::ResizeUpDown
            })
            .child(
                div()
                    .rounded_full()
                    .bg(rgb(if active { GREEN } else { MUTED }))
                    .w(px(if vertical { 2. } else { 26. }))
                    .h(px(if vertical { 26. } else { 2. })),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    if e.click_count == 2 {
                        s.send(Request::Resize(bar.id, HALF, true));
                    } else {
                        s.resizing = Some(Resizing {
                            bar,
                            ratio: bar.ratio,
                            start: along(bar.axis, e.position),
                            queued: false,
                        });
                    }
                    cx.notify();
                }),
            )
            .tooltip(move |_, cx| tooltip_view(hint, cx))
    }

    fn targets(&self, pane: &Pane, f: Frame, cx: &mut Cx) -> Div {
        let id = pane.id;
        let x = f.w * 0.24;
        let y = f.h * 0.24;
        let middle = f.w - x * 2.;
        let zones = [
            (
                Frame::new(x, f.h),
                DropAt::Edge(Axis::Columns, true),
                "Left",
            ),
            (
                Frame {
                    x: f.w - x,
                    ..Frame::new(x, f.h)
                },
                DropAt::Edge(Axis::Columns, false),
                "Right",
            ),
            (
                Frame {
                    x,
                    ..Frame::new(middle, y)
                },
                DropAt::Edge(Axis::Rows, true),
                "Above",
            ),
            (
                Frame {
                    x,
                    y: f.h - y,
                    ..Frame::new(middle, y)
                },
                DropAt::Edge(Axis::Rows, false),
                "Below",
            ),
            (
                Frame {
                    x,
                    y,
                    w: middle,
                    h: f.h - y * 2.,
                },
                DropAt::Center,
                "Move here",
            ),
        ];
        let only = if pane.ids.len() == 1 {
            pane.selected
        } else {
            None
        };
        let mut layer = place(f).bg(rgb(BG));
        for (frame, at, label) in zones {
            layer = layer.child(
                place(frame)
                    .id((label, id))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(rgb(LIFT))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .drag_over::<Drag>(move |b, d, _, _| {
                        if only == Some(d.id) {
                            return b;
                        }
                        b.bg(rgb(0x20463e))
                            .border_color(rgb(GREEN))
                            .text_color(rgb(GREEN))
                    })
                    .on_drop(
                        cx.listener(move |s, d: &Drag, _, _| s.send(Request::Dock(d.id, id, at))),
                    )
                    .child(div().truncate().child(self.t(label))),
            );
        }
        layer
    }

    pub(super) fn workspace(&self, w: &Window, cx: &mut Cx) -> Div {
        let size = w.viewport_size();
        let bounds = Frame::new(size.width.into(), f32::from(size.height) - BAR as f32);
        let layout = &self.view.layout;
        let mut layer = div().relative().size_full().overflow_hidden();
        let dragging = cx.has_active_drag();
        if !layout.divided() && !dragging {
            return layer;
        }
        let geometry = layout.geometry(bounds);
        for (pane, mut f) in geometry.panes {
            let id = pane.id;
            if layout.divided() {
                let focused = layout.focused == id;
                layer = layer.child(
                    place(Frame {
                        h: STRIP.min(f.h),
                        ..f
                    })
                    .flex()
                    .items_center()
                    .bg(rgb(if focused { 0x19282a } else { BAR_BG }))
                    .child(self.tab_strip(pane, (f.w - 62.).max(1.), cx))
                    .child(
                        tool(("add-to", id), "plus", self.t("Add window to pane"))
                            .on_click(cx.listener(move |s, _, _, _| s.send(Request::PickIn(id)))),
                    )
                    .child(div().flex_1())
                    .child(
                        tool(
                            ("merge", id),
                            "fold-horizontal",
                            self.t("Merge with adjacent pane"),
                        )
                        .on_click(cx.listener(move |s, _, _, _| s.send(Request::Merge(id)))),
                    ),
                );
                f.y += STRIP;
                f.h -= STRIP;
            }
            if dragging && f.h > 0. {
                layer = layer.child(self.targets(pane, f, cx));
            }
        }
        for bar in geometry.bars {
            layer = layer.child(self.divider(bar, cx));
        }
        layer
    }
}
