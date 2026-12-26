use crate::{
    bridge::Bridge,
    language::Language,
    native,
    protocol::{BAR, Item, Mode, Request, View},
    update,
};
use gpui_kit::{
    component::{Icon, Theme, ThemeMode, TitleBar, tooltip::Tooltip},
    prelude::*,
    *,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

gpui_kit::assets::icon_assets!(
    Icons,
    [
        AppWindow,
        ArrowUpRight,
        Check,
        Download,
        Layers,
        PanelsTopLeft,
        Plus,
        RefreshCw,
        Search,
        Settings,
        WindowClose,
        WindowMaximize,
        WindowMinimize,
        WindowRestore,
        X
    ]
);

const BG: u32 = 0x0e1216;
const BAR_BG: u32 = 0x151b20;
const LIFT: u32 = 0x232e35;
const MUTED: u32 = 0xa4b3bf;
const TEXT: u32 = 0xecf3f6;
const GREEN: u32 = 0x84f4cc;

type Cx<'a> = Context<'a, Shell>;
struct Shell {
    preference: Language,
    language: Language,
    bridge: Bridge,
    view: View,
    mode: Mode,
    focus: FocusHandle,
    cursor: usize,
    scroll: ScrollHandle,
    tabs: ScrollHandle,
    query: String,
    ready: Option<update::Ready>,
    checking: bool,
    progress: Option<u8>,
    status: String,
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn icon(name: &str, size: f32) -> Icon {
    Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
}
fn tool(id: impl Into<ElementId>, name: &str, label: impl Into<String>) -> Stateful<Div> {
    let label = label.into();
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .size(px(30.))
        .flex_shrink_0()
        .justify_center()
        .rounded_md()
        .text_color(rgb(MUTED))
        .hover(|b| b.bg(rgb(LIFT)).text_color(rgb(TEXT)))
        .active(|b| b.bg(rgb(0x314149)))
        .child(icon(name, 16.))
        .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
}

#[derive(Clone)]
struct Drag {
    id: usize,
    title: String,
    index: usize,
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(LIFT))
            .text_color(rgb(TEXT))
            .rounded_md()
            .w(px(150.))
            .p_2()
            .truncate()
            .child(self.title.clone())
    }
}

impl Shell {
    fn t(&self, english: &'static str) -> &'static str {
        self.language.text(english)
    }

    fn choose(&mut self, language: Language, cx: &mut Cx) {
        self.preference = language;
        self.language = language.effective();
        if language.save().is_err() {
            self.status = "Could not save your preference.".into();
        }
        cx.notify();
    }

    fn check(&mut self, manual: bool, cx: &mut Cx) {
        if self.checking || self.ready.is_some() {
            return;
        }
        self.checking = true;
        self.status = "Checking for updates…".into();
        cx.notify();
        let (tx, rx) = async_channel::bounded(2);
        let task = cx
            .background_executor()
            .spawn(async move { update::check(manual, tx) });
        cx.spawn(async move |weak, cx| {
            while let Ok(percent) = rx.recv().await {
                let _ = weak.update(cx, |s, cx| {
                    if s.checking && s.progress != Some(percent) {
                        s.progress = Some(percent);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                s.checking = false;
                s.progress = None;
                s.status = match result {
                    Ok(Some(ready)) => {
                        s.ready = Some(ready);
                        String::new()
                    }
                    Ok(None) if manual => "Up to date".into(),
                    Err(msg) => msg.into(),
                    _ => String::new(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn restart(&mut self, cx: &mut Cx) {
        if let Some(ready) = &self.ready {
            match ready.launch() {
                Ok(()) => {
                    self.send(Request::Exit);
                    cx.quit();
                }
                Err(error) => {
                    self.status = error.into();
                    self.ready = None;
                    self.send(Request::Settings);
                    cx.notify();
                }
            }
        }
    }

    fn send(&self, cmd: Request) {
        self.bridge.send(cmd);
    }

    fn accept(&mut self, view: View, cx: &mut Cx) {
        if (self.view.active != view.active || self.view.tabs.len() != view.tabs.len())
            && let Some(i) = view.tabs.iter().position(|v| Some(v.id) == view.active)
        {
            self.tabs.scroll_to_item(i);
        }
        if self.view.picker.is_none() || view.picker.is_none() {
            self.query.clear();
            self.cursor = 0;
            self.scroll = ScrollHandle::new();
        }
        self.view = view;
        self.cursor = self.cursor.min(self.filtered().len().saturating_sub(1));
        cx.notify();
    }

    fn filtered(&self) -> Vec<&Item> {
        let q = self.query.to_lowercase();
        self.view
            .picker
            .iter()
            .flatten()
            .filter(|v| {
                q.is_empty()
                    || v.title.to_lowercase().contains(&q)
                    || v.app.to_lowercase().contains(&q)
            })
            .collect()
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Cx) {
        let key = &e.keystroke;
        if key.modifiers.control && key.key == "," {
            self.send(if self.view.settings {
                Request::Cancel
            } else {
                Request::Settings
            });
            return;
        }
        if self.view.settings {
            let current = self.preference;
            match key.key.as_str() {
                "escape" | "enter" => self.send(Request::Cancel),
                "right" | "down" | "tab" => self.choose(
                    match current {
                        Language::System => Language::English,
                        Language::English => Language::Russian,
                        Language::Russian => Language::System,
                    },
                    cx,
                ),
                "left" | "up" => self.choose(
                    match current {
                        Language::System => Language::Russian,
                        Language::English => Language::System,
                        Language::Russian => Language::English,
                    },
                    cx,
                ),
                _ => {}
            }
            return;
        }
        if self.view.picker.is_none() {
            match key.key.as_str() {
                "enter" | "o" => self.send(Request::Pick),
                "left" => self.send(Request::Step(-1)),
                "right" => self.send(Request::Step(1)),
                "delete" => {
                    if let Some(id) = self.view.active {
                        self.send(Request::Detach(id))
                    }
                }
                _ => {}
            }
            return;
        }
        let count = self.filtered().len().max(1);
        match key.key.as_str() {
            "escape" => self.send(Request::Cancel),
            "up" => self.cursor = (self.cursor + count - 1) % count,
            "down" => self.cursor = (self.cursor + 1) % count,
            "tab" => {
                self.mode = match self.mode {
                    Mode::Auto => Mode::Managed,
                    Mode::Managed => Mode::Embedded,
                    Mode::Embedded => Mode::Auto,
                }
            }
            "enter" => {
                if let Some(v) = self.filtered().get(self.cursor) {
                    self.send(Request::Attach(v.id, v.pid, self.mode))
                }
            }
            "backspace" => {
                self.query.pop();
                self.cursor = 0;
            }
            "f5" => self.send(Request::Pick),
            _ => {
                if !key.modifiers.control
                    && !key.modifiers.alt
                    && self.query.len() < 100
                    && let Some(ch) = key.key_char.as_ref()
                {
                    self.query.push_str(ch);
                    self.cursor = 0;
                }
            }
        }
        self.scroll.scroll_to_item(self.cursor);
        cx.notify();
    }

    fn bar(&self, w: &Window, cx: &mut Cx) -> impl IntoElement {
        let open = self.view.picker.is_some() || self.view.settings;
        let width = (f32::from(w.viewport_size().width) - 290.).max(122.);
        let tab_width = (width / self.view.tabs.len().max(1) as f32).clamp(125., 205.);
        let mut tabs = row()
            .id("tabs")
            .min_w_0()
            .max_w(px(width))
            .h_full()
            .overflow_x_scroll()
            .track_scroll(&self.tabs)
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, _| {
                let y = e.delta.pixel_delta(px(20.)).y;
                if y != px(0.) {
                    s.send(Request::Step(if y > px(0.) { -1 } else { 1 }));
                }
            }));
        for (i, item) in self.view.tabs.iter().enumerate() {
            let id = item.id;
            let active = self.view.active == Some(id) && !open;
            let tip = format!(
                "{} · {}\n{}",
                item.app,
                self.t(item.mode.label()),
                item.title
            );
            let drag = Drag {
                id,
                title: item.title.clone(),
                index: i,
            };
            let weak = cx.weak_entity();
            tabs = tabs.child(
                row()
                    .id(("tab", id))
                    .w(px(tab_width - 3.))
                    .mr(px(3.))
                    .h(px(32.))
                    .gap_2()
                    .pl_2()
                    .pr_1()
                    .rounded_md()
                    .cursor_pointer()
                    .role(Role::Tab)
                    .aria_label(tip.clone())
                    .flex_shrink_0()
                    .text_color(rgb(MUTED))
                    .hover(|b| b.bg(rgb(LIFT)))
                    .when(active, |b| {
                        b.bg(rgb(0x243b39))
                            .text_color(rgb(TEXT))
                            .border_b_2()
                            .border_color(rgb(GREEN))
                    })
                    .child(icon(
                        if item.mode == Mode::Embedded {
                            "panels-top-left"
                        } else {
                            "app-window"
                        },
                        15.,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(
                        tool(
                            ("detach", id),
                            "arrow-up-right",
                            self.t("Return to desktop"),
                        )
                        .size(px(23.))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.send(Request::Detach(id));
                        })),
                    )
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .on_click(cx.listener(move |s, _, _, _| s.send(Request::Select(id))))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |s, _, _, _| s.send(Request::Detach(id))),
                    )
                    .on_drag(drag, move |drag, _, _, cx| {
                        let _ = weak.update(cx, |s, _| s.send(Request::Drag(drag.id)));
                        cx.new(|_| drag.clone())
                    })
                    .drag_over::<Drag>(move |b, d, _, _| {
                        let b = b.border_color(rgb(GREEN));
                        if d.index > i {
                            b.border_l_2()
                        } else {
                            b.border_r_2()
                        }
                    })
                    .on_drop(cx.listener(move |s, d: &Drag, _, _| s.send(Request::Move(d.id, id)))),
            );
        }
        let maximized = w.is_maximized();
        row()
            .h(px(BAR as f32))
            .flex_shrink_0()
            .px_1()
            .bg(rgb(BAR_BG))
            .border_b_1()
            .border_color(rgb(LIFT))
            .child(
                row()
                    .w(px(37.))
                    .h_full()
                    .justify_center()
                    .text_color(rgb(GREEN))
                    .child(icon("layers", 20.))
                    .window_control_area(WindowControlArea::Drag),
            )
            .when(self.view.tabs.is_empty(), |b| {
                b.child(
                    row()
                        .h_full()
                        .pr_3()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("RustWorkspace")
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .child(tabs)
            .when(!self.view.tabs.is_empty(), |b| {
                b.child(
                    tool("add", "plus", self.t("Add window · Ctrl+Alt+O"))
                        .on_click(cx.listener(|s, _, _, _| s.send(Request::Pick))),
                )
            })
            .child(
                div()
                    .h_full()
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                tool("settings", "settings", self.t("Settings · Ctrl+,"))
                    .when(self.view.settings, |b| {
                        b.bg(rgb(LIFT)).text_color(rgb(GREEN))
                    })
                    .on_click(cx.listener(|s, _, _, _| {
                        s.send(if s.view.settings {
                            Request::Cancel
                        } else {
                            Request::Settings
                        })
                    })),
            )
            .when_some(self.ready.as_ref(), |b, r| {
                b.child(
                    tool(
                        "update",
                        "download",
                        format!("{} · {}", self.t("Update ready"), r.version),
                    )
                    .text_color(rgb(GREEN))
                    .on_click(cx.listener(|s, _, _, _| s.send(Request::Settings))),
                )
            })
            .child(
                tool("min", "window-minimize", self.t("Minimize"))
                    .w(px(38.))
                    .window_control_area(WindowControlArea::Min),
            )
            .child(
                tool(
                    "zoom",
                    if maximized {
                        "window-restore"
                    } else {
                        "window-maximize"
                    },
                    self.t("Maximize or restore"),
                )
                .w(px(38.))
                .window_control_area(WindowControlArea::Max),
            )
            .child(
                tool(
                    "close",
                    "window-close",
                    self.t("Close and restore all windows"),
                )
                .w(px(38.))
                .hover(|b| b.bg(rgb(0xc03c4b)))
                .window_control_area(WindowControlArea::Close),
            )
    }

    fn update_controls(&self, cx: &mut Cx) -> impl IntoElement {
        let text = if let Some(ready) = &self.ready {
            format!("{} · v{}", self.t("Update ready"), ready.version)
        } else if let Some(value) = self.progress {
            format!("{} · {value}%", self.t("Downloading"))
        } else if self.status.is_empty() && self.view.settings {
            self.t("Automatic checks every 6 hours").to_owned()
        } else if self.status.is_empty() {
            format!("RustWorkspace v{}", update::CURRENT)
        } else {
            self.language.text(&self.status).to_owned()
        };
        let hint = text.clone();
        row()
            .w_full()
            .h(px(30.))
            .flex_shrink_0()
            .gap_2()
            .text_size(px(13.))
            .child(
                div()
                    .id("update-status")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(text)
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)),
            )
            .when(self.ready.is_some(), |b| {
                b.child(
                    row()
                        .id("later")
                        .rounded_md()
                        .h(px(30.))
                        .px_2()
                        .cursor_pointer()
                        .hover(|b| b.bg(rgb(LIFT)))
                        .child(self.t("Tomorrow"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(ready) = &s.ready {
                                match ready.postpone() {
                                    Ok(()) => {
                                        s.ready = None;
                                        s.status = "Reminder set for tomorrow".into();
                                    }
                                    Err(error) => s.status = error.into(),
                                }
                                cx.notify();
                            }
                        })),
                )
                .child(
                    row()
                        .id("restart")
                        .h(px(30.))
                        .px_2()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(rgb(GREEN))
                        .text_color(rgb(BG))
                        .hover(|b| b.bg(rgb(0xa6ffde)))
                        .active(|b| b.bg(rgb(0x63d9b3)))
                        .child(self.t("Restart now"))
                        .on_click(cx.listener(|s, _, _, cx| s.restart(cx))),
                )
            })
            .when(!self.checking && self.ready.is_none(), |b| {
                b.child(
                    tool("settings-check", "refresh-cw", self.t("Check for updates"))
                        .on_click(cx.listener(|s, _, _, cx| s.check(true, cx))),
                )
            })
    }

    fn footer(&self, cx: &mut Cx) -> impl IntoElement {
        row()
            .w_full()
            .gap_3()
            .h(px(42.))
            .flex_shrink_0()
            .px_4()
            .text_color(rgb(MUTED))
            .child(self.update_controls(cx))
    }

    fn home(&self, cx: &mut Cx) -> impl IntoElement {
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .text_color(rgb(GREEN))
                    .mb_2()
                    .child(icon("panels-top-left", 42.)),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(23.))
                    .child(self.t("Group your windows")),
            )
            .child(
                div()
                    .text_color(rgb(MUTED))
                    .child(self.t("Choose an open window to create your first tab.")),
            )
            .child(
                row()
                    .id("pick")
                    .role(Role::Button)
                    .aria_label(self.t("Add window"))
                    .mt_3()
                    .h(px(38.))
                    .px_4()
                    .gap_2()
                    .cursor_pointer()
                    .rounded_lg()
                    .bg(rgb(GREEN))
                    .text_color(rgb(BG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|b| b.bg(rgb(0xa6ffde)))
                    .active(|b| b.bg(rgb(0x63d9b3)))
                    .child(icon("plus", 17.))
                    .child(self.t("Add window"))
                    .on_click(cx.listener(|s, _, _, _| s.send(Request::Pick))),
            )
            .child(
                div()
                    .mt_2()
                    .text_color(rgb(MUTED))
                    .text_size(px(12.))
                    .child(
                        self.t(
                            "Ctrl + Alt + O   ·   Or hold Ctrl and drag a window to the top bar",
                        ),
                    ),
            )
    }

    fn settings(&self, cx: &mut Cx) -> impl IntoElement {
        let mut choices = row().gap_1().p_1().rounded_lg().bg(rgb(BG));
        for (i, (value, label)) in [
            (Language::System, self.t("System")),
            (Language::English, "English"),
            (Language::Russian, "Русский"),
        ]
        .into_iter()
        .enumerate()
        {
            choices = choices.child(
                row()
                    .id(("language", i))
                    .role(Role::Button)
                    .aria_label(label)
                    .flex_1()
                    .justify_center()
                    .rounded_md()
                    .h(px(34.))
                    .gap_1()
                    .cursor_pointer()
                    .hover(|b| b.bg(rgb(LIFT)))
                    .active(|b| b.bg(rgb(0x314149)))
                    .when(self.preference == value, |b| {
                        b.bg(rgb(0x203b34))
                            .text_color(rgb(GREEN))
                            .child(icon("check", 15.))
                    })
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| s.choose(value, cx))),
            );
        }
        col()
            .size_full()
            .justify_center()
            .items_center()
            .p_4()
            .child(
                col()
                    .id("preferences")
                    .w_full()
                    .max_w(px(440.))
                    .bg(rgb(BAR_BG))
                    .rounded_xl()
                    .border_1()
                    .border_color(rgb(LIFT))
                    .p_4()
                    .gap_3()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.t("Settings")),
                            )
                            .child(
                                tool("done", "x", self.t("Back · Esc"))
                                    .on_click(cx.listener(|s, _, _, _| s.send(Request::Cancel))),
                            ),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.t("Language")),
                    )
                    .child(choices)
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(MUTED))
                            .child(self.t(if self.preference == Language::System {
                                "Follow the Windows display language."
                            } else {
                                "Changes apply immediately."
                            })),
                    )
                    .child(
                        col()
                            .border_t_1()
                            .border_color(rgb(LIFT))
                            .pt_2()
                            .gap_1()
                            .child(
                                row().justify_between().child(self.t("Updates")).child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(MUTED))
                                        .child(format!("v{}", update::CURRENT)),
                                ),
                            )
                            .child(self.update_controls(cx))
                            .when(self.ready.is_some(), |b| {
                                b.child(div().text_size(px(12.)).text_color(rgb(MUTED)).child(
                                    self.t("Restarting returns all windows to the desktop."),
                                ))
                            }),
                    )
                    .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, _| {
                        if e.position.y > px(BAR as f32) {
                            s.send(Request::Cancel)
                        }
                    })),
            )
    }

    fn picker(&self, cx: &mut Cx) -> impl IntoElement {
        let mut modes = row().gap_1().flex_shrink_0();
        for (i, mode) in [Mode::Auto, Mode::Managed, Mode::Embedded]
            .into_iter()
            .enumerate()
        {
            modes = modes.child(
                row()
                    .id(("mode", i))
                    .px_2()
                    .h(px(28.))
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|b| b.bg(rgb(LIFT)))
                    .when(self.mode == mode, |b| {
                        b.bg(rgb(0x203b34))
                            .text_color(rgb(GREEN))
                            .child(icon("check", 13.))
                    })
                    .child(self.t(mode.label()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.mode = mode;
                        cx.notify();
                    })),
            );
        }
        let mut list = col()
            .id("list")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_1();
        let items = self.filtered();
        if items.is_empty() {
            list = list.child(
                div()
                    .py_4()
                    .text_color(rgb(MUTED))
                    .child(self.t("No matching windows. Refresh or try a different search.")),
            );
        }
        for (i, item) in items.iter().enumerate() {
            let (id, pid) = (item.id, item.pid);
            let title = item.title.clone();
            list = list.child(
                row()
                    .id(("item", id))
                    .w_full()
                    .px_3()
                    .h(px(44.))
                    .gap_3()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|b| b.bg(rgb(LIFT)))
                    .when(i == self.cursor, |b| {
                        b.bg(rgb(0x1b302e)).border_l_2().border_color(rgb(GREEN))
                    })
                    .child(
                        div()
                            .w(px(100.))
                            .truncate()
                            .text_color(rgb(GREEN))
                            .child(item.app.clone()),
                    )
                    .child(div().min_w_0().flex_1().truncate().child(title.clone()))
                    .child(icon("plus", 15.))
                    .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .on_click(
                        cx.listener(move |s, _, _, _| s.send(Request::Attach(id, pid, s.mode))),
                    ),
            );
        }
        col().size_full().items_center().px_4().pt_4().child(
            col()
                .id("picker")
                .w_full()
                .max_w(px(690.))
                .max_h_full()
                .min_h_0()
                .gap_2()
                .child(
                    row()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(19.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("Add window")),
                        )
                        .child(
                            row()
                                .child(
                                    tool("refresh", "refresh-cw", self.t("Refresh · F5"))
                                        .on_click(cx.listener(|s, _, _, _| s.send(Request::Pick))),
                                )
                                .child(
                                    tool("cancel", "x", self.t("Back · Esc")).on_click(
                                        cx.listener(|s, _, _, _| s.send(Request::Cancel)),
                                    ),
                                ),
                        ),
                )
                .child(
                    row()
                        .bg(rgb(BAR_BG))
                        .rounded_md()
                        .px_3()
                        .gap_2()
                        .h(px(36.))
                        .flex_shrink_0()
                        .text_color(rgb(MUTED))
                        .child(icon("search", 16.))
                        .child(div().flex_1().truncate().child(if self.query.is_empty() {
                            self.t("Type a window or app name…").into()
                        } else {
                            self.query.clone()
                        })),
                )
                .child(modes)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(match self.mode {
                            Mode::Auto => self
                                .t("Chooses a mode based on the window type and display scaling."),
                            Mode::Managed => self.t(
                                "Keeps the window independent. Best for browsers and chat apps.",
                            ),
                            Mode::Embedded => {
                                self.t("Experimental. Some apps may lose focus or keyboard input.")
                            }
                        }),
                )
                .child(list)
                .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, _| {
                    if e.position.y > px(BAR as f32) {
                        s.send(Request::Cancel)
                    }
                })),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let idle = self.view.tabs.is_empty() && !self.view.settings;
        let pick = self.view.picker.is_some();
        col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .font_family("Segoe UI")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(self.bar(w, cx))
            .when_some(self.view.error.as_ref(), |b, e| {
                b.child(
                    div()
                        .px_4()
                        .py_1()
                        .text_color(rgb(0xffbb95))
                        .child(self.language.text(e).to_owned()),
                )
            })
            .child(
                col()
                    .min_h_0()
                    .flex_1()
                    .when(pick, |b| b.child(self.picker(cx)))
                    .when(self.view.settings, |b| b.child(self.settings(cx)))
                    .when(!pick && idle, |b| b.child(self.home(cx))),
            )
            .when(idle || pick, |b| b.child(self.footer(cx)))
    }
}

pub fn run() {
    gpui_kit::application().with_assets(Icons).run(|cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            window_min_size: Some(size(px(490.), px(360.))),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                if std::env::args().any(|a| a == "--compact") {
                    size(px(490.), px(360.))
                } else {
                    size(px(960.), px(640.))
                },
                cx,
            ))),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |w, cx| {
            w.set_window_title("RustWorkspace");
            let RawWindowHandle::Win32(handle) = w.window_handle().unwrap().as_raw() else {
                unreachable!()
            };
            let id = handle.hwnd.get() as usize;
            native::icon(native::hwnd(id));
            let (bridge, rx) = Bridge::start(id).expect("Window manager");
            cx.new(|cx: &mut Cx| {
                let focus = cx.focus_handle();
                w.focus(&focus, cx);
                let preference = Language::load();
                let mut shell = Shell {
                    preference,
                    language: preference.effective(),
                    bridge,
                    view: View::default(),
                    focus,
                    mode: Mode::Auto,
                    cursor: 0,
                    scroll: ScrollHandle::new(),
                    tabs: ScrollHandle::new(),
                    query: String::new(),
                    ready: None,
                    checking: false,
                    progress: None,
                    status: String::new(),
                };
                cx.spawn(async move |weak, cx| {
                    let mut initial = true;
                    while let Ok(view) = rx.recv().await {
                        if initial {
                            initial = false;
                            if let Some(status) = update::confirm() {
                                let _ = weak.update(cx, |s, cx| {
                                    s.status = status.into();
                                    cx.notify();
                                });
                            }
                        }
                        if weak.update(cx, |s, cx| s.accept(view, cx)).is_err() {
                            return;
                        }
                    }
                    let _ = weak.update(cx, |s, cx| {
                        s.view = View {
                            error: Some(
                                "Lost contact with the window manager. Restart RustWorkspace."
                                    .into(),
                            ),
                            ..Default::default()
                        };
                        cx.notify();
                    });
                })
                .detach();
                if std::env::var_os("RUSTWORKSPACE_NO_UPDATE").is_none() {
                    if !matches!(
                        std::env::args().nth(1).as_deref(),
                        Some("--updated" | "--rollback")
                    ) {
                        shell.check(false, cx);
                    }
                    let background = cx.background_executor().clone();
                    cx.spawn(async move |weak, cx| {
                        loop {
                            background
                                .timer(std::time::Duration::from_secs(6 * 3600))
                                .await;
                            if weak.update(cx, |s, cx| s.check(false, cx)).is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                }
                shell
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
