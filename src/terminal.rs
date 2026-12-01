//! An integrated terminal: command history, a real shell process, and enough of ANSI SGR to
//! show colored build output.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use kargui::{Color, Waker, rgb};

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub text: String,
    /// Byte ranges of `text` that are drawn in a color.
    pub spans: Vec<(std::ops::Range<usize>, Color)>,
}

impl Line {
    fn push(&mut self, text: &str, color: Option<Color>) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(color) = color {
            self.spans.push((start..self.text.len(), color));
        }
    }

    fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
    }

    fn pop_char(&mut self) {
        if let Some((i, _)) = self.text.char_indices().next_back() {
            self.text.truncate(i);
            let end = self.text.len();
            while let Some((r, _)) = self.spans.last_mut() {
                if r.start >= end {
                    self.spans.pop();
                } else {
                    r.end = r.end.min(end);
                    break;
                }
            }
        }
    }
}

enum Msg {
    Chunk(String),
    Done(Option<i32>),
}

struct Running {
    rx: Receiver<Msg>,
    stop: Arc<Mutex<Child>>,
}

pub struct Terminal {
    pub id: u64,
    pub title: String,
    pub cwd: PathBuf,
    pub lines: Vec<Line>,
    pub input: String,
    pub history: Vec<String>,
    pub history_at: Option<usize>,
    running: Option<Running>,
    fg: Option<Color>,
    bold: bool,
    /// Ask the view to scroll to the newest line after new output.
    pub scroll_to_end: bool,
    /// Frames still to keep the newest line in view (a scroll takes a frame to apply).
    pub scroll_frames: u8,
}

impl Terminal {
    pub fn new(id: u64, title: impl Into<String>, cwd: PathBuf) -> Self {
        let mut t = Self {
            id,
            title: title.into(),
            cwd,
            lines: vec![Line::default()],
            input: String::new(),
            history: Vec::new(),
            history_at: None,
            running: None,
            fg: None,
            bold: false,
            scroll_to_end: true,
            scroll_frames: 2,
        };
        t.banner();
        t
    }

    fn banner(&mut self) {
        let shell = if cfg!(windows) { "cmd" } else { "bash" };
        self.push_colored(
            &format!("karcode ターミナル — {shell}\n"),
            Some(rgb(0x6a9955)),
        );
        self.push_colored(
            "cd で移動、clear で消去、Ctrl+J でパネルを開閉します。\n\n",
            Some(rgb(0x6a9955)),
        );
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        loop {
            let msg = match self.running.as_ref() {
                Some(r) => match r.rx.try_recv() {
                    Ok(m) => Some(m),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Msg::Done(None)),
                },
                None => None,
            };
            let Some(msg) = msg else { break };
            match msg {
                Msg::Chunk(s) => {
                    self.feed(&s);
                    changed = true;
                }
                Msg::Done(code) => {
                    self.running = None;
                    if let Some(code) = code.filter(|c| *c != 0) {
                        self.feed("\n");
                        self.push_colored(&format!("[終了コード {code}]\n"), Some(rgb(0xcd3131)));
                    } else {
                        self.feed("\n");
                    }
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.scroll_to_end = true;
            self.scroll_frames = 8;
        }
        changed
    }

    pub fn stop(&mut self) {
        if let Some(run) = &self.running {
            if let Ok(mut child) = run.stop.lock() {
                let _ = child.kill();
            }
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push(Line::default());
        self.scroll_to_end = true;
        self.scroll_frames = 8;
    }

    pub fn history_previous(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let at = match self.history_at {
            Some(0) => 0,
            Some(i) => i - 1,
            None => self.history.len() - 1,
        };
        self.history_at = Some(at);
        self.input = self.history[at].clone();
    }

    pub fn history_next(&mut self) {
        let Some(at) = self.history_at else { return };
        if at + 1 >= self.history.len() {
            self.history_at = None;
            self.input.clear();
        } else {
            self.history_at = Some(at + 1);
            self.input = self.history[at + 1].clone();
        }
    }

    /// The text of the prompt, before the command line.
    pub fn prompt(&self) -> String {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut dir = self.cwd.clone();
        if let Some(home) = home {
            if let Ok(rest) = dir.strip_prefix(&home) {
                dir = PathBuf::from("~").join(rest);
            }
        }
        format!("{} $ ", dir.display())
    }

    /// Runs `command` in the shell. The output arrives on later frames; `waker` wakes the window.
    pub fn run(&mut self, command: String, waker: Waker) {
        let command = command.trim().to_string();
        if command.is_empty() || self.running.is_some() {
            return;
        }
        if command == "cd" || command.starts_with("cd ") {
            let rest = command[2..].trim();
            if !rest.contains("&&") && !rest.contains(';') && !rest.contains('|') {
                self.echo_command(&command);
                self.change_dir(if rest.is_empty() { None } else { Some(rest) });
                return;
            }
        }
        if command == "clear" {
            self.echo_command(&command);
            self.clear();
            return;
        }
        if command == "exit" {
            self.echo_command(&command);
            self.push_colored(
                "exit はこのターミナルではウィンドウを閉じません。\n",
                Some(rgb(0x858585)),
            );
            return;
        }
        self.history.push(command.clone());
        self.history_at = None;
        self.echo_command(&command);

        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&command);
            c
        } else {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        cmd.current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("TERM", "xterm-256color")
            .env("CLICOLOR", "1")
            .env("CARGO_TERM_COLOR", "always");
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.push_colored(&format!("起動できませんでした: {e}\n"), Some(rgb(0xcd3131)));
                return;
            }
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (tx, rx) = mpsc::channel();
        if let Some(out) = stdout {
            let tx = tx.clone();
            let waker = waker.clone();
            thread::spawn(move || pump(out, tx, waker));
        }
        if let Some(err) = stderr {
            let tx = tx.clone();
            let waker = waker.clone();
            thread::spawn(move || pump(err, tx, waker));
        }
        let child = Arc::new(Mutex::new(child));
        let stop = child.clone();
        thread::spawn(move || {
            loop {
                let status = {
                    let mut c = match stop.lock() {
                        Ok(c) => c,
                        Err(_) => break,
                    };
                    match c.try_wait() {
                        Ok(s) => s,
                        Err(_) => None,
                    }
                };
                if let Some(status) = status {
                    let _ = tx.send(Msg::Done(status.code()));
                    waker.wake();
                    break;
                }
                thread::sleep(Duration::from_millis(60));
            }
        });
        self.running = Some(Running { rx, stop: child });
    }

    fn echo_command(&mut self, command: &str) {
        let prompt = self.prompt();
        self.push_colored(&prompt, Some(rgb(0x4ec9b0)));
        self.push_colored(command, None);
        self.feed("\n");
        self.scroll_to_end = true;
        self.scroll_frames = 8;
    }

    fn change_dir(&mut self, to: Option<&str>) {
        let target = match to {
            None => std::env::var_os("HOME").map(PathBuf::from),
            Some(s) => {
                let s = s
                    .trim_matches(|c| c == '"' || c == '\'' || c == ' ')
                    .trim_end_matches('/');
                if s == "~" {
                    std::env::var_os("HOME").map(PathBuf::from)
                } else if let Some(rest) = s.strip_prefix("~/") {
                    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest))
                } else if Path::new(s).is_absolute() {
                    Some(PathBuf::from(s))
                } else {
                    Some(self.cwd.join(s))
                }
            }
        };
        match target {
            Some(dir) if dir.is_dir() => {
                self.cwd = dir.canonicalize().unwrap_or(dir);
            }
            Some(dir) => self.push_colored(
                &format!("cd: {} はフォルダーではありません\n", dir.display()),
                Some(rgb(0xcd3131)),
            ),
            None => self.push_colored("cd: ホームフォルダーが分かりません\n", Some(rgb(0xcd3131))),
        }
    }

    fn push_colored(&mut self, text: &str, color: Option<Color>) {
        for (k, part) in text.split('\n').enumerate() {
            if k > 0 {
                self.lines.push(Line::default());
            }
            if let Some(line) = self.lines.last_mut() {
                line.push(part, color);
            }
        }
        if self.lines.len() > 4000 {
            self.lines.drain(..1000);
        }
    }

    /// Feeds output through a small ANSI parser. Unknown escape sequences are dropped.
    fn feed(&mut self, chunk: &str) {
        let mut pending = String::new();
        let mut i = 0;
        let bytes = chunk.as_bytes();
        while i < bytes.len() {
            let c = chunk[i..].chars().next().unwrap_or(' ');
            if c == '\x1b' {
                self.flush(&mut pending);
                i += self.escape(&chunk[i..]);
                continue;
            }
            match c {
                '\n' => {
                    self.flush(&mut pending);
                    self.lines.push(Line::default());
                    if self.lines.len() > 4000 {
                        self.lines.drain(..1000);
                    }
                    i += 1;
                }
                '\r' => {
                    self.flush(&mut pending);
                    if let Some(line) = self.lines.last_mut() {
                        line.clear();
                    }
                    i += 1;
                }
                '\t' => {
                    pending.push_str("    ");
                    i += 1;
                }
                '\x08' => {
                    if pending.pop().is_none() {
                        if let Some(line) = self.lines.last_mut() {
                            line.pop_char();
                        }
                    }
                    i += 1;
                }
                _ => {
                    pending.push(c);
                    i += c.len_utf8();
                }
            }
        }
        self.flush(&mut pending);
    }

    fn flush(&mut self, pending: &mut String) {
        if pending.is_empty() {
            return;
        }
        let color = self.fg;
        if let Some(line) = self.lines.last_mut() {
            line.push(pending, color);
        }
        pending.clear();
    }

    /// Handles one escape sequence at the start of `s`; returns its byte length.
    fn escape(&mut self, s: &str) -> usize {
        let b = s.as_bytes();
        if b.len() < 2 {
            return b.len();
        }
        match b[1] {
            b'[' => {
                let mut j = 2;
                while j < b.len() && !(0x40..=0x7e).contains(&b[j]) {
                    j += 1;
                }
                if j >= b.len() {
                    return b.len();
                }
                let final_byte = b[j];
                let params = &s[2..j];
                match final_byte {
                    b'm' => self.sgr(params),
                    b'J' if params.trim() == "2" || params.trim() == "3" => self.clear(),
                    _ => {}
                }
                j + 1
            }
            b']' => {
                // OSC: title, hyperlink; ends with BEL or ST.
                let mut j = 2;
                while j < b.len() {
                    if b[j] == 0x07 {
                        return j + 1;
                    }
                    if b[j] == 0x1b && b.get(j + 1) == Some(&b'\\') {
                        return j + 2;
                    }
                    j += 1;
                }
                b.len()
            }
            b'(' | b')' | b'*' | b'+' => 3.min(b.len()),
            _ => 2,
        }
    }

    fn sgr(&mut self, params: &str) {
        let mut it = params
            .split(';')
            .filter_map(|p| p.parse::<u16>().ok())
            .peekable();
        if params.is_empty() {
            self.fg = None;
            self.bold = false;
            return;
        }
        while let Some(p) = it.next() {
            match p {
                0 => {
                    self.fg = None;
                    self.bold = false;
                }
                1 => self.bold = true,
                22 => self.bold = false,
                30..=37 => self.fg = Some(base_color((p - 30) as u8, self.bold)),
                39 => self.fg = None,
                90..=97 => self.fg = Some(base_color((p - 90 + 8) as u8, false)),
                38 => match it.next() {
                    Some(5) => {
                        if let Some(n) = it.next() {
                            self.fg = Some(xterm_color(n as u8));
                        }
                    }
                    Some(2) => {
                        let r = it.next().unwrap_or(255) as f32 / 255.0;
                        let g = it.next().unwrap_or(255) as f32 / 255.0;
                        let b = it.next().unwrap_or(255) as f32 / 255.0;
                        self.fg = Some([r, g, b, 1.0]);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

fn pump(mut stream: impl Read + Send + 'static, tx: mpsc::Sender<Msg>, waker: Waker) {
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                if tx.send(Msg::Chunk(text)).is_err() {
                    break;
                }
                waker.wake();
            }
            Err(_) => break,
        }
    }
}

fn base_color(n: u8, bold: bool) -> Color {
    let n = if bold && n < 8 { n + 8 } else { n };
    match n {
        0 => rgb(0x000000),
        1 => rgb(0xcd3131),
        2 => rgb(0x0dbc79),
        3 => rgb(0xe5e510),
        4 => rgb(0x2472c8),
        5 => rgb(0xbc3fbc),
        6 => rgb(0x11a8cd),
        7 => rgb(0xe5e5e5),
        8 => rgb(0x666666),
        9 => rgb(0xf14c4c),
        10 => rgb(0x23d18b),
        11 => rgb(0xf5f543),
        12 => rgb(0x3b8eea),
        13 => rgb(0xd670d6),
        14 => rgb(0x29b8db),
        _ => rgb(0xffffff),
    }
}

fn xterm_color(n: u8) -> Color {
    match n {
        0..=15 => base_color(n, false),
        16..=231 => {
            let n = n - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let c = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            [
                c(r) as f32 / 255.0,
                c(g) as f32 / 255.0,
                c(b) as f32 / 255.0,
                1.0,
            ]
        }
        232..=255 => {
            let v = 8 + (n - 232) * 10;
            [v as f32 / 255.0, v as f32 / 255.0, v as f32 / 255.0, 1.0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term() -> Terminal {
        let mut t = Terminal::new(1, "test", std::env::temp_dir());
        t.lines.clear();
        t.lines.push(Line::default());
        t
    }

    fn text(t: &Terminal) -> String {
        t.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn ansi_colors_are_ranges_in_the_line() {
        let mut t = term();
        t.feed("\x1b[31mred\x1b[0m plain\n");
        assert_eq!(text(&t), "red plain\n");
        assert_eq!(t.lines[0].spans.len(), 1);
        assert_eq!(&t.lines[0].text[t.lines[0].spans[0].0.clone()], "red");
    }

    #[test]
    fn carriage_return_overwrites_and_backspace_removes() {
        let mut t = term();
        t.feed("abc\rxy\n");
        assert_eq!(text(&t), "xy\n");
        t.feed("ab\x08c");
        assert_eq!(t.lines.last().unwrap().text, "ac");
    }

    #[test]
    fn cd_changes_the_directory() {
        let mut t = term();
        let dir = std::env::temp_dir();
        t.change_dir(Some(dir.to_str().unwrap()));
        assert_eq!(t.cwd, dir.canonicalize().unwrap_or(dir));
    }

    #[test]
    fn a_command_runs_and_finishes() {
        // The harness waker does nothing; poll until the process is done.
        struct Dummy {
            waker: Option<kargui::Waker>,
        }
        impl kargui::App for Dummy {
            fn view(&mut self, ui: &mut kargui::Ui) {
                self.waker = Some(ui.waker());
            }
        }
        let h = kargui::test::Harness::new(Dummy { waker: None });
        let waker = h.app().waker.clone().unwrap();
        let mut t = term();
        t.run("printf 'hello\\n'".into(), waker);
        for _ in 0..200 {
            if !t.is_running() && t.poll() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(text(&t).contains("hello"));
    }
}
