mod panes;
use crate::protocol::layout::{Axis, Divider, DropAt, Frame, HALF, Pane, STRIP};
use crate::{
    bridge::Bridge,
    language::Language,
    native,
    protocol::{BAR, Item, Mode, Request, View},
    update,
};
use gpui_kit::{prelude::*, *};
use panes::Resizing;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;

gpui_kit::assets::icon_assets!(
    Icons,
    [
        AppWindow,
        ArrowUpRight,
        Check,
        Columns2,
        Rows2,
        Combine,
        FoldHorizontal,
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
    choices: WindowList,
    scroll: UniformListScrollHandle,
    tabs: HashMap<usize, ScrollHandle>,
    resizing: Option<Resizing>,
    ready: Option<update::Ready>,
    checking: bool,
    progress: Option<u8>,
    status: String,
}

fn tab_to_reveal(previous: Option<&Pane>, pane: &Pane) -> Option<usize> {
    if previous == Some(pane) {
        return None;
    }
    let active = pane.selected?;
    pane.ids.iter().position(|id| *id == active)
}

#[derive(Default)]
struct WindowList {
    query: String,
    rows: Vec<usize>,
    cursor: usize,
}

impl WindowList {
    fn item<'a>(&self, view: &'a View, row: usize) -> Option<&'a Item> {
        view.picker.as_ref()?.get(*self.rows.get(row)?)
    }

    fn filter(&mut self, view: &View) {
        let query = self.query.to_lowercase();
        self.cursor = 0;
        self.rows.clear();
        for (i, item) in view.picker.iter().flatten().enumerate() {
            if query.is_empty()
                || item.title.to_lowercase().contains(&query)
                || item.app.to_lowercase().contains(&query)
            {
                self.rows.push(i);
            }
        }
    }

    fn refresh(&mut self, previous: &View, view: &View) {
        let cursor = self.cursor;
        let selected = self.item(previous, cursor);
        self.filter(view);
        if let Some(selected) = selected {
            self.cursor = (0..self.rows.len())
                .find(|&i| {
                    self.item(view, i)
                        .is_some_and(|item| item.id == selected.id && item.pid == selected.pid)
                })
                .unwrap_or_else(|| cursor.min(self.rows.len().saturating_sub(1)));
        }
    }

    fn step(&mut self, forward: bool) {
        let count = self.rows.len().max(1);
        self.cursor = (self.cursor + if forward { 1 } else { count - 1 }) % count;
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
struct Hint(SharedString);
impl Render for Hint {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(0x41525b))
            .bg(rgb(BAR_BG))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .max_w(px(360.).min(w.viewport_size().width - px(24.)))
            .max_h(px(115.))
            .overflow_hidden()
            .child(self.0.clone())
    }
}
fn tooltip_view(text: impl Into<SharedString>, cx: &mut App) -> AnyView {
    cx.new(|_| Hint(text.into())).into()
}
#[derive(gpui_kit::IntoElement)]
struct Glyph(Svg);
impl RenderOnce for Glyph {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        self.0.text_color(w.text_style().color)
    }
}
fn icon(name: &str, size: f32) -> Glyph {
    Glyph(
        svg()
            .flex_shrink_0()
            .path(format!("icons/{name}.svg"))
            .size(px(size)),
    )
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
        .tooltip(move |_, cx| tooltip_view(label.clone(), cx))
}

#[derive(Clone)]
struct Drag {
    id: usize,
    title: String,
    index: usize,
    pane: usize,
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

    fn accept(&mut self, mut view: View, cx: &mut Cx) {
        if let Some(r) = &self.resizing {
            view.layout.resize(r.bar.id, r.ratio);
        }
        self.tabs.retain(|id, _| view.layout.pane(*id).is_some());
        for (pane, _) in view.layout.geometry(Frame::default()).panes {
            let scroll = self.tabs.entry(pane.id).or_default();
            if let Some(i) = tab_to_reveal(self.view.layout.pane(pane.id), pane) {
                scroll.scroll_to_item(i);
            }
        }
        if self.view.picker.is_some() && view.picker.is_some() {
            let cursor = self.choices.cursor;
            self.choices.refresh(&self.view, &view);
            if cursor != self.choices.cursor {
                self.reveal_choice();
            }
        } else if self.view.picker.is_some() || view.picker.is_some() {
            self.choices = WindowList::default();
            self.choices.filter(&view);
            self.scroll = UniformListScrollHandle::new();
        }
        self.view = view;
        cx.notify();
    }

    fn reveal_choice(&self) {
        if !self.choices.rows.is_empty() {
            self.scroll
                .scroll_to_item(self.choices.cursor, ScrollStrategy::Nearest);
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let key = &e.keystroke;
        if key.key == "escape" && cx.stop_active_drag(w) {
            self.send(Request::CancelDrag);
            cx.notify();
            return;
        }
        if key.key == "escape" && self.resizing.is_some() {
            self.finish_resize(true, cx);
            return;
        }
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
                    if let Some(id) = self.view.layout.current() {
                        self.send(Request::Detach(id))
                    }
                }
                _ => {}
            }
            return;
        }
        match key.key.as_str() {
            "escape" => self.send(Request::Cancel),
            "up" | "down" => {
                self.choices.step(key.key == "down");
                self.reveal_choice();
            }
            "tab" => {
                self.mode = match self.mode {
                    Mode::Auto => Mode::Managed,
                    Mode::Managed => Mode::Embedded,
                    Mode::Embedded => Mode::Auto,
                }
            }
            "enter" => {
                if let Some(v) = self.choices.item(&self.view, self.choices.cursor) {
                    self.send(Request::Choose(
                        self.view.layout.focused,
                        v.id,
                        v.pid,
                        self.mode,
                    ))
                }
            }
            "backspace" => {
                self.choices.query.pop();
                self.choices.filter(&self.view);
                self.reveal_choice();
            }
            "f5" => self.send(Request::Pick),
            _ => {
                if !key.modifiers.control
                    && !key.modifiers.alt
                    && self.choices.query.len() < 100
                    && let Some(ch) = key.key_char.as_ref()
                {
                    self.choices.query.push_str(ch);
                    self.choices.filter(&self.view);
                    self.reveal_choice();
                }
            }
        }
        cx.notify();
    }

    fn tab_strip(&self, pane: &Pane, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let open = self.view.picker.is_some() || self.view.settings;
        let group = pane.id;
        let tab_width = (width / pane.ids.len().max(1) as f32).clamp(width.clamp(78., 125.), 205.);
        let mut tabs = row()
            .id(("tabs", group))
            .min_w_0()
            .max_w(px(width))
            .h_full()
            .overflow_x_scroll()
            .track_scroll(&self.tabs[&group])
            .on_scroll(cx.listener(move |s, e: &ScrollEvent, _, _| {
                let y = e.delta.pixel_delta(px(20.)).y;
                if y != px(0.) {
                    s.send(Request::StepIn(group, if y > px(0.) { -1 } else { 1 }));
                }
            }));
        for (i, tab) in pane.ids.iter().enumerate() {
            let Some(item) = self.view.tabs.iter().find(|t| t.id == *tab) else {
                continue;
            };
            let id = item.id;
            let active = pane.selected == Some(id) && !open;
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
                pane: group,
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
                            .border_color(rgb(if self.view.layout.focused == group {
                                GREEN
                            } else {
                                0x678982
                            }))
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
                    .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
                    .on_click(cx.listener(move |s, _, _, _| s.send(Request::Select(id))))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |s, _, _, _| s.send(Request::Detach(id))),
                    )
                    .on_drag(drag, move |drag, _, _, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            s.send(Request::Drag(drag.id));
                            cx.notify();
                        });
                        cx.new(|_| drag.clone())
                    })
                    .drag_over::<Drag>(move |b, d, _, _| {
                        let b = b.border_color(rgb(GREEN));
                        if d.pane != group || d.index > i {
                            b.border_l_2()
                        } else {
                            b.border_r_2()
                        }
                    })
                    .on_drop(cx.listener(move |s, d: &Drag, _, _| {
                        s.send(Request::Dock(d.id, group, DropAt::Tab(id)))
                    })),
            );
        }
        tabs
    }

    fn bar(&self, w: &Window, cx: &mut Cx) -> impl IntoElement {
        let divided = self.view.layout.divided();
        let empty = self.view.tabs.is_empty();
        let open = self.view.picker.is_some() || self.view.settings;
        let width = (f32::from(w.viewport_size().width) - 330.).max(95.);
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
            .when(empty || divided, |b| {
                b.child(
                    row()
                        .h_full()
                        .pr_3()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("RustWorkspace")
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .when(!empty && !divided, |b| {
                b.child(self.tab_strip(
                    self.view.layout.pane(self.view.layout.focused).unwrap(),
                    width,
                    cx,
                ))
            })
            .when(!empty && !divided, |b| {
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
            .when(!empty && !open, |b| {
                b.child(
                    tool(
                        "split-right",
                        "columns-2",
                        self.t("Split right · Ctrl+Alt+Right"),
                    )
                    .on_click(cx.listener(|s, _, _, _| s.send(Request::Split(Axis::Columns)))),
                )
                .child(
                    tool("split-down", "rows-2", self.t("Split down · Ctrl+Alt+Down"))
                        .on_click(cx.listener(|s, _, _, _| s.send(Request::Split(Axis::Rows)))),
                )
                .when(divided, |b| {
                    b.child(
                        tool("unify", "combine", self.t("Merge all panes · Ctrl+Alt+M"))
                            .on_click(cx.listener(|s, _, _, _| s.send(Request::Flatten))),
                    )
                })
            })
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
                    .tooltip(move |_, cx| tooltip_view(hint.clone(), cx)),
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
        let list = if self.choices.rows.is_empty() {
            div()
                .py_4()
                .text_color(rgb(MUTED))
                .child(self.t("No matching windows. Refresh or try a different search."))
                .into_any_element()
        } else {
            uniform_list(
                "list",
                self.choices.rows.len(),
                cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| s.choice_row(i, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .w_full()
            .min_h_0()
            .track_scroll(&self.scroll)
            .into_any_element()
        };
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
                                .child(self.t(match self.view.splitting {
                                    Some(Axis::Columns) => "Add window on the right",
                                    Some(Axis::Rows) => "Add window below",
                                    None => "Add window",
                                })),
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
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(if self.choices.query.is_empty() {
                                    self.t("Type a window or app name…").into()
                                } else {
                                    self.choices.query.clone()
                                }),
                        ),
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

    fn choice_row(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let item = self.choices.item(&self.view, i)?;
        let (id, pid) = (item.id, item.pid);
        let title = item.title.clone();
        let target = self.view.layout.focused;
        Some(
            div().w_full().h(px(48.)).child(
                row()
                    .id(SharedString::from(format!("window-{pid}-{id}")))
                    .w_full()
                    .px_3()
                    .h(px(44.))
                    .gap_3()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|b| b.bg(rgb(LIFT)))
                    .when(i == self.choices.cursor, |b| {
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
                    .tooltip(move |_, cx| tooltip_view(title.clone(), cx))
                    .on_click(cx.listener(move |s, _, _, _| {
                        s.send(Request::Choose(target, id, pid, s.mode))
                    })),
            ),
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
            .when(self.resizing.is_some(), |b| {
                b.on_mouse_move(cx.listener(Self::resize_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::resize_end))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::resize_end))
            })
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
                    .when(!pick && !idle && !self.view.settings, |b| {
                        b.child(self.workspace(w, cx))
                    })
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
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: None,
            }),
            app_owns_titlebar_drag: true,
            ..Default::default()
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
                    choices: WindowList::default(),
                    scroll: UniformListScrollHandle::new(),
                    tabs: HashMap::new(),
                    resizing: None,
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

#[cfg(test)]
mod tests {
    use super::{Item, Mode, Pane, View, WindowList, tab_to_reveal};

    #[test]
    fn reveal_selected_tab_when_its_index_changes() {
        let previous = Pane {
            id: 0,
            ids: vec![1, 2, 3],
            selected: Some(2),
        };
        let mut next = previous.clone();
        assert_eq!(tab_to_reveal(Some(&previous), &next), None);
        next.ids.swap(1, 2);
        assert_eq!(tab_to_reveal(Some(&previous), &next), Some(2));
        next.selected = Some(3);
        assert_eq!(tab_to_reveal(Some(&previous), &next), Some(1));
        next.selected = None;
        assert_eq!(tab_to_reveal(Some(&previous), &next), None);
    }

    #[test]
    fn picker_refresh_keeps_the_highlighted_window_after_reordering() {
        let view = |ids: &[usize]| View {
            picker: Some(
                ids.iter()
                    .map(|&id| Item {
                        id,
                        pid: 7,
                        title: format!("Document {id}"),
                        app: "Editor".into(),
                        mode: Mode::Auto,
                    })
                    .collect(),
            ),
            ..View::default()
        };
        let initial = view(&[1, 21, 22, 23]);
        let mut refreshed = view(&[22, 1, 23, 21]);
        let mut choices = WindowList {
            query: "2".into(),
            ..Default::default()
        };
        choices.filter(&initial);
        choices.step(true);
        choices.refresh(&initial, &refreshed);
        assert_eq!(choices.cursor, 0);
        choices.refresh(&refreshed, &initial);
        assert_eq!(choices.cursor, 1);
        refreshed.picker.as_mut().unwrap()[0].pid = 8;
        choices.refresh(&initial, &refreshed);
        assert_eq!(choices.cursor, 1);
        choices.refresh(&refreshed, &view(&[]));
        assert_eq!(choices.cursor, 0);
    }

    #[test]
    fn picker_navigation_wraps_and_tracks_rows_in_large_lists() {
        let view = View {
            picker: Some(
                (0..10_000)
                    .map(|id| Item {
                        id,
                        pid: 1,
                        title: format!("Window {id}"),
                        app: "Editor".into(),
                        mode: Mode::Auto,
                    })
                    .collect(),
            ),
            ..View::default()
        };
        let mut choices = WindowList::default();
        choices.filter(&view);
        choices.step(false);
        assert_eq!(choices.item(&view, choices.cursor).unwrap().id, 9999);
        choices.step(true);
        assert_eq!(choices.cursor, 0);
        choices.query = "window 99".into();
        choices.filter(&view);
        assert_eq!(choices.rows.len(), 111);
        for range in [0..5, 65..85, 100..111] {
            let rows = range
                .clone()
                .map(|i| choices.item(&view, i).unwrap().id)
                .collect::<Vec<_>>();
            assert_eq!(rows, choices.rows[range]);
        }
        choices.query.push('x');
        choices.filter(&view);
        choices.step(false);
        assert!(choices.item(&view, choices.cursor).is_none());
    }

    #[test]
    fn picker_filters_by_title_or_app_without_changing_identity() {
        let item = |id| Item {
            id,
            pid: 10,
            title: format!("Заметки {id}"),
            app: "Editor".into(),
            mode: Mode::Auto,
        };
        let mut view = View {
            picker: Some(vec![item(1), item(2)]),
            ..View::default()
        };
        let mut choices = WindowList {
            query: "EDITOR".into(),
            ..Default::default()
        };
        choices.filter(&view);
        assert_eq!(choices.rows.len(), 2);
        choices.query = "замЕТки 2".into();
        choices.filter(&view);
        let found = choices.item(&view, 0).unwrap();
        assert_eq!((found.id, found.pid), (2, 10));
        choices.query = "unknown".into();
        choices.filter(&view);
        assert!(choices.rows.is_empty());
        view.picker = None;
        choices.query.clear();
        choices.filter(&view);
        assert!(choices.rows.is_empty());
    }
}
