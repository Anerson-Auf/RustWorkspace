//! Run the real helper and guest code with in-memory windows and a scripted message queue.
#![allow(dead_code, unused_unsafe)]

mod model;
#[path = "../src/protocol.rs"]
mod protocol;

// The model omits unused return values. The same source is linted against
// the real Win32 signatures in the binary target.
#[expect(clippy::let_unit_value, reason = "Win32 stubs return unit")]
mod native {
    use crate::model as windows;
    include!("../src/native.rs");
}

#[expect(clippy::let_unit_value, reason = "Win32 stubs return unit")]
mod host {
    use crate::model as windows;
    use crate::model::{candidate, list, title};
    include!("../src/host.rs");

    use crate::model::{self, SHELL, Window, desktop, visible, window};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Pipe {
        views: Vec<u8>,
        fail_after: Option<usize>,
    }

    impl Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.fail_after == Some(self.views.lines().count()) {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            self.views.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum End {
        Exit,
        Close,
        InputEof,
        BrokenOutput,
    }

    fn run_until(end: End) {
        let initial = model::setup();
        let (tx, rx) = std::sync::mpsc::channel();
        let enqueue = |message, w, l| {
            desktop(|d| {
                d.queue.push_back(MSG {
                    message,
                    wParam: WPARAM(w),
                    lParam: LPARAM(l),
                    ..Default::default()
                })
            })
        };
        let mut input = Vec::new();
        for (id, mode) in [(1, Mode::Managed), (2, Mode::Embedded), (3, Mode::Auto)] {
            let request = Request::Attach(id, initial[&id].pid, mode);
            writeln!(input, "{}", serde_json::to_string(&request).unwrap()).unwrap();
        }
        let mut notifications = Vec::new();
        read_input(input.as_slice(), tx.clone(), |message| {
            notifications.push(message)
        });
        assert_eq!(notifications.pop(), Some(WM_QUIT));
        for message in notifications {
            enqueue(message, 0, 0);
        }
        enqueue(WM_HOTKEY, 1, 0);
        enqueue(WM_HOTKEY, 2, 0);
        let cmd = |request| {
            tx.send(request).unwrap();
            enqueue(INPUT, 0, 0);
        };
        match end {
            End::Exit => cmd(Request::Exit),
            End::Close => enqueue(DESTROY, 10, SHELL as _),
            End::BrokenOutput => cmd(Request::Pick),
            End::InputEof => enqueue(WM_QUIT, 0, 0),
        }
        let mut output = Pipe {
            fail_after: matches!(end, End::BrokenOutput).then_some(6),
            ..Default::default()
        };
        let result = serve(hwnd(SHELL), true, rx, &mut output);
        if matches!(end, End::BrokenOutput) {
            assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
        } else {
            result.unwrap();
        }
        let views: Vec<View> = output
            .views
            .lines()
            .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
            .collect();
        assert_eq!(views.len(), 6);
        assert_eq!(views[3].layout.current(), Some(3));
        assert_eq!(views[4].layout.current(), Some(1));
        assert_eq!(views[5].layout.current(), Some(3));
        desktop(|d| assert_eq!(d.windows, initial, "{end:?}"));
    }

    #[test]
    fn exit_and_shell_close_restore_every_window() {
        run_until(End::Exit);
        run_until(End::Close);
    }

    #[test]
    fn input_eof_restores_every_window() {
        run_until(End::InputEof);
    }

    #[test]
    fn broken_output_restores_every_window_without_waiting_for_more_input() {
        run_until(End::BrokenOutput);
    }

    #[test]
    fn picker_rejects_stale_processes_and_duplicates() {
        let mut group = Group::new();
        group.send(Request::Pick);
        assert_eq!(group.host.picker.as_ref().unwrap().len(), 3);
        let id = group.host.picker.as_ref().unwrap()[0].id;
        let pid = group.initial[&id].pid;
        assert!(
            group
                .host
                .command(Request::Attach(id, pid + 1, Mode::Auto))
                .is_err()
        );
        group.assert_restored(id);
        group.attach(id, Mode::Managed);
        assert!(group.host.picker.is_none());
        assert!(
            group
                .host
                .command(Request::Attach(id, pid, Mode::Embedded))
                .is_err()
        );
        group.assert_tabs(&[id], Some(id));
        group.send(Request::Pick);
        let picker = group.host.picker.as_ref().unwrap();
        assert_eq!(picker.len(), 2);
        assert!(picker.iter().all(|item| item.id != id));
        group.send(Request::Cancel);
        group.assert_tabs(&[id], Some(id));
    }

    #[test]
    fn selection_does_not_focus_or_restore_a_reused_handle() {
        let mut group = Group::new();
        group.attach(1, Mode::Managed);
        group.attach(2, Mode::Managed);
        let mut replacement = group.initial[&1].clone();
        replacement.pid += 1;
        window(1, |w| *w = replacement.clone());
        group.send(Request::Select(1));
        assert_eq!(desktop(|d| d.focused), Some(hwnd(2)));
        group.assert_tabs(&[2], Some(2));
        drop(group);
        assert_eq!(window(1, |w| w.clone()), replacement);
    }

    #[test]
    fn a_recreated_window_can_be_added_before_the_old_destroy_event() {
        let mut group = Group::new();
        group.attach(1, Mode::Managed);
        group.attach(2, Mode::Managed);
        let mut replacement = group.initial[&1].clone();
        replacement.placement.rcNormalPosition.left = 90;
        window(1, |w| *w = replacement.clone());
        desktop(|d| d.tick = 20);
        group.attach(1, Mode::Embedded);
        group.assert_tabs(&[2, 1], Some(1));
        group.host.destroyed(hwnd(1), 19, &mut Vec::new()).unwrap();
        group.assert_tabs(&[2, 1], Some(1));
        group.send(Request::Detach(1));
        assert_eq!(window(1, |w| w.clone()), replacement);
    }

    #[test]
    fn destroy_can_arrive_before_the_handle_becomes_invalid() {
        let mut group = Group::new();
        desktop(|d| d.tick = u32::MAX - 2);
        group.attach(1, Mode::Managed);
        let original = window(1, |w| w.clone());
        let mut output = Vec::new();
        group.host.destroyed(hwnd(1), 1, &mut output).unwrap();
        assert!(
            serde_json::from_slice::<View>(&output)
                .unwrap()
                .tabs
                .is_empty()
        );
        group.assert_tabs(&[], None);
        assert_eq!(window(1, |w| w.clone()), original);
    }

    #[test]
    fn closed_guest_is_removed_and_survivors_are_restored() {
        let mut group = Group::new();
        let initial = group.initial.clone();
        group.attach(1, Mode::Managed);
        group.attach(2, Mode::Embedded);
        group.send(Request::Drag(2));
        window(2, |w| *w = Window::default());
        group.host.destroyed(hwnd(2), 1, &mut Vec::new()).unwrap();
        group.assert_tabs(&[1], Some(1));
        assert!(desktop(|d| d.timer.is_none()));
        drop(group);
        assert_eq!(window(2, |w| w.clone()), Window::default());
        assert_eq!(window(1, |w| w.clone()), initial[&1]);
        assert_eq!(desktop(|d| d.windows.len()), initial.len());
    }

    #[test]
    fn auto_checks_dpi_and_rolls_back_before_falling_back_to_managed() {
        let mut group = Group::new();
        desktop(|d| d.classic = true);
        let pid = group.initial[&1].pid;
        group.send(Request::Attach(1, pid, Mode::Auto));
        assert_eq!(group.host.tabs[0].guest.item.mode, Mode::Embedded);
        group.send(Request::Detach(1));
        group.assert_restored(1);
        for incompatible in [true, false] {
            desktop(|d| {
                d.different_dpi = incompatible;
                d.reject_embed = !incompatible;
            });
            assert!(
                group
                    .host
                    .command(Request::Attach(1, pid, Mode::Embedded))
                    .is_err()
            );
            group.assert_tabs(&[], None);
            desktop(|d| assert_eq!(d.windows, group.initial));
            group.attach(1, Mode::Auto);
            group.send(Request::Detach(1));
            desktop(|d| assert_eq!(d.windows, group.initial));
        }
    }

    #[test]
    fn step_skips_closed_windows_while_their_destroy_event_is_pending() {
        let mut group = Group::new();
        for id in 1..=3 {
            group.attach(id, Mode::Managed);
        }
        window(1, |w| *w = Window::default());
        group.send(Request::Step(1));
        group.assert_tabs(&[2, 3], Some(2));
    }

    #[test]
    fn closing_the_destination_cancels_the_picker_and_queued_selection() {
        for split in [true, false] {
            let mut group = Group::new();
            group.attach(1, Mode::Managed);
            group.attach(2, Mode::Managed);
            group.send(Request::Split(Axis::Columns));
            let target = group.host.layout.focused;
            group.send(if split {
                Request::Split(Axis::Rows)
            } else {
                Request::PickIn(target)
            });
            let item = group.host.picker.as_ref().unwrap()[0].clone();
            window(2, |w| *w = Window::default());
            group.host.destroyed(hwnd(2), 1, &mut Vec::new()).unwrap();
            assert!(group.host.splitting.is_none() && group.host.picker.is_none());
            group.send(Request::Choose(target, item.id, item.pid, Mode::Auto));
            group.assert_restored(item.id);
            group.assert_tabs(&[1], Some(1));
        }
    }

    #[test]
    fn picker_survives_an_unrelated_close_but_accepts_only_one_choice() {
        let mut group = Group::new();
        group.attach(1, Mode::Managed);
        group.attach(2, Mode::Managed);
        group.send(Request::Split(Axis::Columns));
        group.send(Request::Split(Axis::Rows));
        let target = group.host.layout.focused;
        let item = group.host.picker.as_ref().unwrap()[0].clone();
        let choose = || Request::Choose(target, item.id, item.pid, Mode::Auto);
        window(1, |w| *w = Window::default());
        group.send(choose());
        group.send(choose());
        assert!(group.host.layout.divided());
        assert_eq!(group.host.layout.current(), Some(item.id));
        assert_eq!(group.host.tabs.len(), 2);
        assert!(visible(2) && visible(item.id));
    }

    #[test]
    fn stale_scroll_cannot_switch_tabs_in_another_pane() {
        let mut group = Group::new();
        for id in 1..=3 {
            group.attach(id, Mode::Managed);
        }
        group.send(Request::Split(Axis::Columns));
        let closed = group.host.layout.focused;
        window(3, |w| *w = Window::default());
        group.send(Request::StepIn(closed, 1));
        group.assert_tabs(&[1, 2], Some(2));
    }

    #[test]
    fn stale_drop_cannot_move_a_tab_after_its_target_closed() {
        let mut group = Group::new();
        for id in 1..=3 {
            group.attach(id, Mode::Managed);
        }
        group.send(Request::Split(Axis::Columns));
        let source = group.host.layout.focused;
        group.send(Request::Drag(3));
        window(2, |w| *w = Window::default());
        group.send(Request::Dock(3, 0, DropAt::Tab(2)));
        assert_eq!(group.host.layout.owner(3).unwrap().id, source);
        assert!(visible(1) && visible(3));
        assert!(desktop(|d| d.timer.is_none()));
    }

    #[test]
    fn detaching_skips_a_closed_neighbor() {
        let mut group = Group::new();
        for id in 1..=3 {
            group.attach(id, Mode::Managed);
        }
        window(2, |w| *w = Window::default());
        group.send(Request::Detach(3));
        group.assert_tabs(&[1], Some(1));
        group.assert_restored(3);
    }

    pub struct Group {
        host: Host,
        initial: BTreeMap<usize, Window>,
    }

    impl Group {
        pub fn new() -> Self {
            Self {
                initial: model::setup(),
                host: Host::new(hwnd(SHELL), true),
            }
        }

        pub fn send(&mut self, cmd: Request) {
            self.host.command(cmd).unwrap();
        }

        pub fn attach(&mut self, id: usize, mode: Mode) {
            self.send(Request::Attach(id, self.initial[&id].pid, mode));
            assert_eq!(self.host.layout.current(), Some(id));
            let guest = &self.host.tabs[self.host.index(id).unwrap()].guest;
            assert_eq!(guest.item.id, id);
            assert_eq!(
                guest.item.mode,
                if mode == Mode::Auto {
                    Mode::Managed
                } else {
                    mode
                }
            );
            assert_eq!(window(id, |w| w.parent.is_some()), mode == Mode::Embedded);
            assert!(visible(id));
        }

        pub fn release(&mut self, timer: usize, x: i32, y: i32) {
            desktop(|d| d.cursor = POINT { x, y });
            if let Some(cmd) = self.host.drag_end(timer, &mut Vec::new()).unwrap() {
                self.send(cmd)
            }
        }

        pub fn event(&mut self, event: u32, id: usize) {
            self.host.event(event, hwnd(id), &mut Vec::new()).unwrap();
        }

        pub fn assert_tabs(&self, ids: &[usize], active: Option<usize>) {
            assert_eq!(self.host.tabs.len(), ids.len());
            assert_eq!(self.host.layout.pane(0).unwrap().ids, ids);
            assert_eq!(self.host.layout.current(), active);
            for id in ids {
                assert_eq!(visible(*id), active == Some(*id));
            }
        }

        pub fn assert_restored(&self, id: usize) {
            assert_eq!(window(id, |w| w.clone()), self.initial[&id]);
        }
    }
}

use host::Group;
use model::*;
use protocol::{layout::DropAt, *};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

#[test]
fn reorder_finishes_the_drag_before_a_late_timer() {
    let mut group = Group::new();
    group.attach(1, Mode::Auto);
    group.attach(2, Mode::Embedded);
    group.attach(3, Mode::Managed);
    group.send(Request::Select(2));
    group.send(Request::Drag(1));
    let timer = desktop(|d| d.timer.unwrap());
    group.send(Request::Dock(1, 0, DropAt::Tab(3)));
    group.assert_tabs(&[2, 3, 1], Some(2));
    group.release(timer, -1, 100);
    group.assert_tabs(&[2, 3, 1], Some(2));
    group.send(Request::Dock(1, 0, DropAt::Tab(2)));
    group.assert_tabs(&[1, 2, 3], Some(2));
    group.send(Request::Step(1));
    group.assert_tabs(&[1, 2, 3], Some(3));
    group.send(Request::Step(1));
    group.assert_tabs(&[1, 2, 3], Some(1));
    group.send(Request::Step(-1));
    group.assert_tabs(&[1, 2, 3], Some(3));
}

#[test]
fn detached_drag_source_does_not_capture_the_next_drag() {
    let mut group = Group::new();
    group.attach(1, Mode::Managed);
    group.attach(2, Mode::Embedded);
    group.send(Request::Drag(1));
    group.send(Request::Detach(1));
    group.assert_restored(1);
    group.send(Request::Drag(2));
    let timer = desktop(|d| d.timer.unwrap());
    group.release(timer, 800, 200);
    group.assert_tabs(&[], None);
    group.assert_restored(2);
}

#[test]
fn new_drag_before_the_first_timer_uses_the_new_source() {
    let mut group = Group::new();
    group.attach(1, Mode::Managed);
    group.attach(2, Mode::Managed);
    group.send(Request::Drag(1));
    group.send(Request::Drag(2));
    let timer = desktop(|d| d.timer.unwrap());
    group.release(timer, 10, 600);
    group.assert_tabs(&[1], Some(1));
    group.assert_restored(2);
}

#[test]
fn inside_release_and_escape_cancel_detach() {
    let mut group = Group::new();
    group.attach(1, Mode::Managed);
    group.send(Request::Drag(1));
    let timer = desktop(|d| d.timer.unwrap());
    desktop(|d| d.held = true);
    group.release(timer, 800, 600);
    assert_eq!(desktop(|d| d.timer), Some(timer));
    desktop(|d| d.held = false);
    group.release(timer, 799, 599);
    group.assert_tabs(&[1], Some(1));
    assert!(desktop(|d| d.timer.is_none()));
    group.send(Request::Drag(1));
    desktop(|d| d.escape = true);
    group.release(desktop(|d| d.timer.unwrap()), -5, -2);
    group.assert_tabs(&[1], Some(1));
    assert!(desktop(|d| d.timer.is_none()));
}

#[test]
fn removing_the_selected_tab_chooses_next_then_previous_then_none() {
    let mut group = Group::new();
    for (id, mode) in [(1, Mode::Auto), (2, Mode::Embedded), (3, Mode::Managed)] {
        group.attach(id, mode);
    }
    group.send(Request::Select(2));
    group.send(Request::Detach(2));
    group.assert_restored(2);
    group.assert_tabs(&[1, 3], Some(3));
    group.send(Request::Detach(3));
    group.assert_restored(3);
    group.assert_tabs(&[1], Some(1));
    group.send(Request::Detach(1));
    group.assert_restored(1);
    group.send(Request::Step(1));
    group.assert_tabs(&[], None);
}

#[test]
fn ctrl_drop_uses_the_same_rounded_bar_as_the_guest() {
    let mut group = Group::new();
    group.event(EVENT_SYSTEM_MOVESIZEEND, 1);
    group.assert_tabs(&[], None);
    for (dpi, height) in [(96, 42), (120, 53), (144, 63), (168, 74)] {
        desktop(|d| {
            d.dpi = dpi;
            d.ctrl = true;
        });
        for (x, y, accepted) in [
            (0, 0, true),
            (799, height - 1, true),
            (100, height, false),
            (-1, 0, false),
            (100, -1, false),
            (800, 0, false),
        ] {
            desktop(|d| d.cursor = POINT { x, y });
            group.event(EVENT_SYSTEM_MOVESIZEEND, 1);
            if accepted {
                group.assert_tabs(&[1], Some(1));
                assert_eq!(window(1, |w| w.placement.rcNormalPosition.top), height);
                group.send(Request::Detach(1));
                group.assert_restored(1);
            } else {
                group.assert_tabs(&[], None);
            }
        }
    }
}

#[test]
fn a_late_show_respects_minimization_and_overlays() {
    let mut group = Group::new();
    group.attach(1, Mode::Managed);
    desktop(|d| d.minimized = true);
    group.event(EVENT_SYSTEM_MINIMIZESTART, SHELL);
    window(1, |w| w.visible = true);
    group.event(EVENT_OBJECT_SHOW, 1);
    assert!(!visible(1));
    desktop(|d| d.minimized = false);
    group.event(EVENT_SYSTEM_MINIMIZEEND, SHELL);
    assert!(visible(1));
    for command in [Request::Pick, Request::Settings] {
        group.send(command);
        window(1, |w| w.visible = true);
        group.event(EVENT_OBJECT_SHOW, 1);
        assert!(!visible(1));
        group.send(Request::Cancel);
        assert!(visible(1));
    }
}
