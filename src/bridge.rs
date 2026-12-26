use crate::protocol::{Request, View};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

pub struct Bridge {
    tx: std::sync::mpsc::Sender<Request>,
    pid: u32,
}

impl Bridge {
    pub fn start(shell: usize) -> std::io::Result<(Self, async_channel::Receiver<View>)> {
        let mut process = Command::new(std::env::current_exe()?)
            .args(["--host", &shell.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let pid = process.id();
        let mut input = process.stdin.take().unwrap();
        let output = process.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<Request>();
        let (send, recv) = async_channel::bounded(8);
        std::thread::spawn(move || {
            for cmd in rx {
                if serde_json::to_writer(&mut input, &cmd).is_err() || writeln!(input).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(view) = serde_json::from_str(&line)
                    && send.send_blocking(view).is_err()
                {
                    break;
                }
            }
            let _ = process.wait();
        });
        Ok((Self { tx, pid }, recv))
    }

    pub fn send(&self, cmd: Request) {
        unsafe {
            let _ = AllowSetForegroundWindow(self.pid);
        }
        let _ = self.tx.send(cmd);
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.tx.send(Request::Exit);
    }
}
