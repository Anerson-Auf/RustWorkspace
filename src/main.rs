#![windows_subsystem = "windows"]
mod bridge;
mod desktop;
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
                let isolated = std::env::var_os(desktop::TEST_DESKTOP);
                if let Some(name) = &isolated {
                    desktop::enter(&name.to_string_lossy()).expect("private test desktop");
                }
                host::run(native::hwnd(id), isolated.is_none());
            }
        }
        Some("--apply") => {
            if let Some(pid) = args.next().and_then(|s| s.parse().ok()) {
                let _ = update::apply(pid);
            }
        }
        _ => {
            let _running = update::running();
            ui::run();
        }
    }
}
