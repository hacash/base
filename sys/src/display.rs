//! Serialize complete messages and keep active progress lines below them.
//! No background task, terminal control codes in pipes, or panics on a closed output.
use std::{
    fmt,
    io::{self, Write},
    sync::{Arc, Mutex},
};

static CONSOLE: Mutex<Console> = Mutex::new(Console {
    replaceable: None,
    rows: Vec::new(),
    shown: 0,
});

struct Console {
    replaceable: Option<(Arc<()>, String)>,
    rows: Vec<(Arc<()>, String)>,
    shown: usize,
}

impl Console {
    // When another message breaks the run, make the latest value permanent.
    fn commit_line(&mut self, out: &mut dyn Write) {
        if let Some((_, text)) = self.replaceable.take() {
            let _ = writeln!(out, "{text}");
        }
    }

    fn replace(&mut self, out: &mut dyn Write, owner: &Arc<()>, text: String) {
        if let Some((current, row)) = &mut self.replaceable {
            if Arc::ptr_eq(current, owner) {
                *row = text;
                return;
            }
            self.commit_line(out);
        }
        self.replaceable = Some((Arc::clone(owner), text));
    }
}

fn dimensions() -> Option<(usize, usize)> {
    #[cfg(all(unix, feature = "terminal"))]
    {
        if std::env::var_os("TERM").as_deref() == Some("dumb".as_ref()) {
            return None;
        }
        let size = rustix::termios::tcgetwinsize(io::stdout()).ok()?;
        if size.ws_col > 1 && size.ws_row > 1 {
            return Some((size.ws_col as usize - 1, size.ws_row as usize - 1));
        }
    }
    None
}

fn render(progress: bool, change: impl FnOnce(&mut Console, &mut dyn Write, bool)) {
    let mut console = CONSOLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = io::stdout().lock();
    let size = if !progress && console.rows.is_empty() && console.shown == 0 {
        None
    } else {
        dimensions()
    };
    if console.shown != 0 {
        let _ = std::write!(out, "\x1b[{}A\r\x1b[J", console.shown);
    }
    change(&mut console, &mut out, size.is_some());
    console.shown = 0;
    if let Some((width, height)) = size {
        let rows = console.replaceable.iter().chain(&console.rows);
        for (_, row) in rows.take(height) {
            // A wide peer name can consume more columns than its character
            // count. Bound by UTF-8 bytes so a redraw still erases one row.
            let _ = writeln!(out, "{}", &row[..row.floor_char_boundary(width)]);
        }
        console.shown = height.min(console.replaceable.iter().len() + console.rows.len());
    }
    let _ = out.flush();
}

pub fn error(args: fmt::Arguments<'_>) {
    let message = args.to_string();
    render(false, |console, out, _| {
        console.commit_line(out);
        // Finish clearing a transient row before writing on the other stream.
        let _ = out.flush();
        let _ = writeln!(io::stderr().lock(), "{message}");
    });
}

pub fn line(message: &str) {
    render(false, |console, out, _| {
        console.commit_line(out);
        let _ = writeln!(out, "{message}");
    });
}

/// Rate-limit identical recoverable diagnostics. Fatal errors bypass this path.
pub fn warning(args: fmt::Arguments<'_>) {
    use std::time::{Duration, Instant};
    static RECENT: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
    let mut message = args.to_string();
    message.retain(|c| !c.is_control());
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    recent.retain(|(_, at)| at.elapsed() < Duration::from_secs(60));
    if recent.iter().any(|(text, _)| text == &message) {
        return;
    }
    if recent.len() == 64 {
        recent.remove(0);
    }
    recent.push((message.clone(), Instant::now()));
    drop(recent);
    error(format_args!("{message}"));
}

#[macro_export]
macro_rules! notice {
    ($($arg:tt)*) => { $crate::display::error(format_args!($($arg)*)) };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __display_write {
    ($msg:expr, $($arg:tt)+) => {{
        use ::std::fmt::Write as _;
        ::std::write!($msg, $($arg)+).expect("failed to format display message");
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __display_flush {
    ($msg:expr $(,)?) => { ($msg).commit() };
    ($msg:expr, $($arg:tt)+) => {{
        let mut message = $msg;
        $crate::display::write!(message, $($arg)+);
        message.commit();
    }};
}

/// Optionally append one last fragment and commit the entire message.
pub use crate::__display_flush as flush;
/// Append formatted text to a local message.
pub use crate::__display_write as write;

/// Local formatting buffer. Can be moved across threads without holding the console.
/// Dropping an unfinished message discards it.
#[must_use]
#[derive(Default)]
pub struct Message(String);

impl fmt::Write for Message {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.push_str(text);
        Ok(())
    }
}

impl Message {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn commit(self) {
        line(&self.0);
    }
}

/// Consecutive writes through the same handle keep only the latest line.
/// Terminals show it immediately. Files and pipes get one line when another
/// message is printed or the handle is dropped. Use one handle per producer.
#[derive(Default)]
pub struct ReplaceableLine(Arc<()>);

impl ReplaceableLine {
    pub fn update(&self, args: fmt::Arguments<'_>) {
        let mut text = args.to_string();
        text.retain(|c| !c.is_control());
        render(true, |console, out, _| console.replace(out, &self.0, text));
    }
}

impl Drop for ReplaceableLine {
    fn drop(&mut self) {
        if Arc::strong_count(&self.0) > 1 {
            render(true, |console, out, _| {
                if console
                    .replaceable
                    .as_ref()
                    .is_some_and(|(owner, _)| Arc::ptr_eq(owner, &self.0))
                {
                    console.commit_line(out);
                }
            });
        }
    }
}

/// Shared handle for one transient row. Only complete frames enter the console.
#[derive(Default)]
pub struct Progress(Arc<()>);
impl Progress {
    pub fn update(&self, done: bool, args: fmt::Arguments<'_>) {
        self.render(done, false, args);
    }

    /// Show a temporary row only on interactive terminals. Pipes receive
    /// the completed message via update(true, ...) instead.
    pub fn preview(&self, args: fmt::Arguments<'_>) {
        self.render(false, true, args);
    }

    fn render(&self, done: bool, terminal_only: bool, args: fmt::Arguments<'_>) {
        let mut text = args.to_string();
        text.retain(|c| !c.is_control());
        render(true, |console, out, tty| {
            if done || !tty {
                self.remove(console);
                if !terminal_only {
                    console.commit_line(out);
                    let _ = writeln!(out, "{text}");
                }
            } else if let Some((_, row)) = console
                .rows
                .iter_mut()
                .find(|(owner, _)| Arc::ptr_eq(owner, &self.0))
            {
                *row = text;
            } else {
                console.rows.push((self.0.clone(), text));
            }
        });
    }
    fn remove(&self, console: &mut Console) {
        console
            .rows
            .retain(|(owner, _)| !Arc::ptr_eq(owner, &self.0));
    }
}
impl Drop for Progress {
    fn drop(&mut self) {
        if Arc::strong_count(&self.0) > 1 {
            render(false, |console, _, _| self.remove(console));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_consecutive_updates_from_the_same_handle_collapse() {
        let mut console = Console {
            replaceable: None,
            rows: Vec::new(),
            shown: 0,
        };
        let mut out = Vec::new();
        let p2p = Arc::new(());
        let index = Arc::new(());
        for text in ["7 peers", "7 peers", "8 peers"] {
            console.replace(&mut out, &p2p, text.into());
        }
        assert!(out.is_empty());
        console.commit_line(&mut out);
        writeln!(out, "block").unwrap();
        console.replace(&mut out, &p2p, "8 peers".into());
        console.replace(&mut out, &index, "indexed 1".into());
        console.replace(&mut out, &index, "indexed 2".into());
        console.replace(&mut out, &p2p, "9 peers".into());
        console.commit_line(&mut out);
        console.commit_line(&mut out);
        assert_eq!(out, b"8 peers\nblock\n8 peers\nindexed 2\n9 peers\n");
    }
}
