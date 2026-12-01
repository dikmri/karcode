//! A real integrated terminal: a PTY running the user's shell, parsed by `vt100`.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Instant;

use kargui::{Surface, Waker};
use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use vt100::Parser;

pub struct Terminal {
    pub id: u64,
    pub title: String,
    pub cwd: PathBuf,
    /// A transparent surface laid over the rendered rows; it takes the keys and the wheel.
    pub surface: Surface,
    pub rows: u16,
    pub cols: u16,
    /// Whether the surface had the keyboard focus in the last frame.
    pub focused: bool,
    /// The moment the cursor's blink cycle started.
    pub blink_epoch: Instant,
    /// The last size the view had, in logical pixels.
    pub view_size: Option<(f32, f32)>,
    parser: Parser,
    master: Option<Box<dyn MasterPty + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    rx: Option<Receiver<Vec<u8>>>,
    exited: bool,
    scrollback: usize,
}

impl Terminal {
    pub fn new(id: u64, title: impl Into<String>, cwd: PathBuf, waker: Waker) -> Self {
        let (rows, cols) = (24, 80);
        let mut term = Self {
            id,
            title: title.into(),
            cwd,
            surface: Surface::new(),
            rows,
            cols,
            focused: false,
            blink_epoch: Instant::now(),
            view_size: None,
            parser: Parser::new(
                NonZeroU16::new(rows).unwrap(),
                NonZeroU16::new(cols).unwrap(),
                2000,
            ),
            master: None,
            writer: None,
            child: None,
            killer: None,
            rx: None,
            exited: false,
            scrollback: 0,
        };
        term.spawn(waker);
        term
    }

    fn spawn(&mut self, waker: Waker) {
        let pty_system = native_pty_system();
        let pair = match pty_system.openpty(PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: 0,
            pixel_height: 0,
        }) {
            Ok(p) => p,
            Err(e) => {
                self.feed(format!("PTY を開けませんでした: {e}\r\n").as_bytes());
                self.exited = true;
                return;
            }
        };
        let shell = std::env::var("SHELL").unwrap_or_else(|_| {
            if cfg!(windows) {
                "cmd.exe".to_string()
            } else {
                "/bin/bash".to_string()
            }
        });
        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(&self.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("CLICOLOR", "1");
        cmd.env("CARGO_TERM_COLOR", "always");
        let child = match pair.slave.spawn_command(cmd) {
            Ok(c) => c,
            Err(e) => {
                self.feed(format!("シェルを起動できませんでした: {e}\r\n").as_bytes());
                self.exited = true;
                return;
            }
        };
        drop(pair.slave);
        let reader = match pair.master.try_clone_reader() {
            Ok(r) => r,
            Err(e) => {
                self.feed(format!("ターミナルを読めませんでした: {e}\r\n").as_bytes());
                self.exited = true;
                return;
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(w) => w,
            Err(e) => {
                self.feed(format!("ターミナルに書けませんでした: {e}\r\n").as_bytes());
                self.exited = true;
                return;
            }
        };
        self.killer = Some(child.clone_killer());
        self.child = Some(child);
        self.writer = Some(writer);
        self.master = Some(pair.master);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::Builder::new()
            .name(format!("karcode-terminal-{}", self.id))
            .spawn(move || {
                let mut reader = reader;
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                            waker.wake();
                        }
                        Err(_) => break,
                    }
                }
                let _ = tx.send(Vec::new());
                waker.wake();
            })
            .ok();
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        loop {
            let chunk = match self.rx.as_ref() {
                Some(rx) => match rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Vec::new()),
                },
                None => None,
            };
            let Some(chunk) = chunk else { break };
            if chunk.is_empty() {
                if !self.exited {
                    self.exited = true;
                    self.feed("[プロセスは終了しました]\r\n".as_bytes());
                    changed = true;
                }
                self.rx = None;
                break;
            }
            self.feed(&chunk);
            changed = true;
        }
        changed
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
        let max = self.parser.screen().scrollback_len();
        if self.scrollback > max {
            self.scrollback = max;
            self.parser.screen_mut().set_scrollback(self.scrollback);
        }
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn cursor(&self) -> (u16, u16) {
        self.parser.screen().cursor_position()
    }

    pub fn is_running(&self) -> bool {
        !self.exited
    }

    pub fn stop(&mut self) {
        if let Some(killer) = &mut self.killer {
            let _ = killer.kill();
        }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let Some(w) = &mut self.writer else { return };
        if w.write_all(bytes).is_err() || w.flush().is_err() {
            self.exited = true;
        }
    }

    pub fn send_text(&mut self, text: &str) {
        if self.parser.screen().bracketed_paste() {
            self.write(b"\x1b[200~");
            self.write(text.as_bytes());
            self.write(b"\x1b[201~");
        } else {
            self.write(text.as_bytes());
        }
    }

    /// Resizes the screen and the PTY to the size that fits the view.
    pub fn fit(&mut self, width: f32, height: f32, cell_w: f32, cell_h: f32) {
        self.view_size = Some((width, height));
        let cols = ((width - 8.0) / cell_w).floor().max(20.0) as u16;
        let rows = ((height - 4.0) / cell_h).floor().max(4.0) as u16;
        if (rows, cols) == (self.rows, self.cols) {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.set_size(
            NonZeroU16::new(rows).unwrap_or(NonZeroU16::new(4).unwrap()),
            NonZeroU16::new(cols).unwrap_or(NonZeroU16::new(20).unwrap()),
        );
        if let Some(master) = &self.master {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        self.scrollback = 0;
        self.parser.screen_mut().set_scrollback(0);
    }

    pub fn scroll(&mut self, lines: i32) {
        let max = self.parser.screen().scrollback_len();
        let next = (self.scrollback as i32 + lines).clamp(0, max as i32) as usize;
        if next != self.scrollback {
            self.scrollback = next;
            self.parser.screen_mut().set_scrollback(next);
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(killer) = &mut self.killer {
            let _ = killer.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dummy {
        waker: Option<Waker>,
    }
    impl kargui::App for Dummy {
        fn view(&mut self, ui: &mut kargui::Ui) {
            self.waker = Some(ui.waker());
        }
    }

    fn waker() -> Waker {
        let h = kargui::test::Harness::new(Dummy { waker: None });
        h.app().waker.clone().unwrap()
    }

    #[test]
    fn a_shell_prints_and_the_screen_shows_it() {
        let mut t = Terminal::new(1, "test", std::env::temp_dir(), waker());
        t.write(b"printf 'from-terminal\\n'\r");
        for _ in 0..300 {
            t.poll();
            if t.screen().contents().contains("from-terminal") {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(t.screen().contents().contains("from-terminal"));
    }

    #[test]
    fn ansi_colors_reach_the_cells() {
        let mut t = Terminal::new(1, "test", std::env::temp_dir(), waker());
        t.feed(b"\x1b[31mred\x1b[0m plain");
        let screen = t.screen();
        let cell = screen.cell(0, 0).unwrap();
        assert_eq!(cell.contents(), "r");
        assert_eq!(cell.fgcolor(), vt100::Color::Idx(1));
    }

    #[test]
    fn fitting_changes_the_grid() {
        let mut t = Terminal::new(1, "test", std::env::temp_dir(), waker());
        t.fit(640.0, 300.0, 8.0, 18.0);
        assert!(t.cols >= 20 && t.rows >= 4);
        assert_eq!(t.screen().size().0.get(), t.rows);
        assert_eq!(t.screen().size().1.get(), t.cols);
    }
}
