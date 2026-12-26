#![windows_subsystem = "windows"]
mod bridge;
mod host;
mod language;
mod native;
mod protocol;
mod ui;
mod update;

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--host") => {
            if let Some(id) = args.next().and_then(|s| s.parse().ok()) {
                host::run(native::hwnd(id));
            }
        }
        Some("--apply") => {
            if let Some(pid) = args.next().and_then(|s| s.parse().ok()) {
                let _ = update::apply(pid);
            }
        }
        arg => {
            if arg == Some("--updated") {
                update::cleanup();
            }
            ui::run();
        }
    }
}
