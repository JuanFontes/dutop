//! A bounded normal-screen preview. Never rewinds after terminal reflow.
use super::{
    panel::Panel,
    text::{Line, Tone, human},
};
use crate::{
    refresh::UiSink,
    report::{
        Entry,
        progress::{Phase, ProgressView, RowState},
    },
};
use std::{
    io::{self, IsTerminal, Write},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCaps {
    pub width: u16,
    pub height: u16,
    pub same_tty: bool,
    pub color: bool,
    pub dumb: bool,
}
impl TerminalCaps {
    pub fn detect() -> Self {
        let stdout = io::stdout();
        let stderr = io::stderr();
        let same_tty = stdout.is_terminal()
            && stderr.is_terminal()
            && rustix::fs::fstat(&stdout)
                .ok()
                .zip(rustix::fs::fstat(&stderr).ok())
                .is_some_and(|(a, b)| {
                    a.st_dev == b.st_dev && a.st_ino == b.st_ino && a.st_rdev == b.st_rdev
                });
        let size = rustix::termios::tcgetwinsize(&stderr).ok();
        let dumb = std::env::var_os("TERM").is_some_and(|s| s == "dumb");
        Self {
            width: size.as_ref().map_or(80, |s| s.ws_col).max(1),
            height: size.map_or(24, |s| s.ws_row).max(1),
            same_tty,
            color: std::env::var_os("NO_COLOR").is_none() && !dumb,
            dumb,
        }
    }
}

pub fn render_progress(view: &ProgressView, caps: TerminalCaps, top: usize) -> String {
    let width = usize::from(caps.width.max(1));
    let height = usize::from(caps.height.saturating_sub(1).max(1));
    let phase = match view.phase {
        Phase::Scanning => "SCANNING",
        Phase::Refreshing => "REFRESHING",
    };
    let age = view
        .cached_at
        .map(|t| {
            format!(
                " · cache {}s old",
                t.elapsed().unwrap_or_default().as_secs()
            )
        })
        .unwrap_or_default();
    let status = format!("{phase}{age} · Ctrl+C cancels");
    let columns = width >= 90;
    let available = if columns {
        height.saturating_sub(6)
    } else {
        height.saturating_sub(11) / 2
    };
    if width < 30 || available == 0 {
        return Line::new(
            format!(
                "{phase} · {} known · Ctrl+C cancels",
                human(view.known_total)
            ),
            Tone::Muted,
        )
        .finish(width, caps.color);
    }
    let rows = top.clamp(1, crate::MAX_TOP).min(available);
    let entries = |values: &[crate::report::progress::ProgressRow]| {
        values
            .iter()
            .map(|r| {
                let mut name = std::ffi::OsString::from(match r.state {
                    RowState::Cached => "[cached] ",
                    RowState::Scanning => "[scan] ",
                    RowState::Measured => "",
                });
                name.push(&r.entry.name);
                Entry {
                    name,
                    size: r.entry.size,
                    kind: r.entry.kind,
                }
            })
            .collect::<Vec<_>>()
    };
    let directories = entries(&view.directories);
    let files = entries(&view.files);
    let box_width = if columns { (width - 3) / 2 } else { width };
    let panel = |title, entries| {
        Panel {
            title,
            entries,
            total: 0,
            partial: true,
            top: top.clamp(1, crate::MAX_TOP),
            show_share: false,
        }
        .draw(box_width, rows)
    };
    let left = panel("FOLDERS", &directories);
    let right = panel("FILES", &files);
    let mut lines = vec![Line::new(status, Tone::Title)];
    if columns {
        lines.extend(left.into_iter().zip(right).map(|(mut a, b)| {
            a.push("   ", Tone::Muted);
            a.append(b);
            a
        }));
    } else {
        lines.extend(left);
        lines.push(Line::default());
        lines.extend(right);
    }
    lines.push(Line::new(
        format!(
            "KNOWN TOTAL {} · pending rows marked · preview",
            human(view.known_total)
        ),
        Tone::Muted,
    ));
    lines
        .into_iter()
        .map(|line| line.finish(width, caps.color))
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct LiveOutput<W: Write> {
    writer: W,
    caps: TerminalCaps,
    top: usize,
    owned_lines: usize,
    last_attempt: Option<Instant>,
    last_frame: Option<String>,
    reflowed: bool,
    error: Option<io::Error>,
}
impl<W: Write> LiveOutput<W> {
    pub fn new(writer: W, caps: TerminalCaps, top: usize) -> Self {
        Self {
            writer,
            caps,
            top,
            owned_lines: 0,
            last_attempt: None,
            last_frame: None,
            reflowed: false,
            error: None,
        }
    }
    pub fn is_enabled(&self) -> bool {
        self.caps.same_tty && !self.caps.dumb && self.error.is_none()
    }
    pub fn is_due(&self, now: Instant) -> bool {
        self.last_attempt
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(250))
    }
    pub fn resize(&mut self, caps: TerminalCaps) {
        if self.caps.width != caps.width || self.caps.height != caps.height {
            // The terminal may have reflowed/scrolled previous rows. Their coordinates
            // no longer belong to us; never rewind into the user's prior output.
            self.reflowed = self.owned_lines != 0;
            self.owned_lines = 0;
            self.last_frame = None;
            self.last_attempt = None;
        }
        self.caps = caps;
    }
    pub fn draw(&mut self, view: &ProgressView, now: Instant) -> io::Result<()> {
        if !self.is_enabled() || !self.is_due(now) {
            return Ok(());
        }
        self.last_attempt = Some(now);
        let frame = render_progress(view, self.caps, self.top);
        if self.last_frame.as_ref() == Some(&frame) {
            return Ok(());
        }
        self.clear()?;
        if self.reflowed {
            writeln!(self.writer)?;
            self.reflowed = false;
        }
        write!(self.writer, "\r{}", frame.replace('\n', "\r\n"))?;
        self.writer.flush()?;
        self.owned_lines = frame.lines().count();
        self.last_frame = Some(frame);
        Ok(())
    }
    pub fn clear(&mut self) -> io::Result<()> {
        if self.owned_lines == 0 {
            return Ok(());
        }
        // If a clear itself fails, never retry cursor movement with stale ownership.
        let owned = std::mem::take(&mut self.owned_lines);
        write!(self.writer, "\r\x1b[2K")?;
        for _ in 1..owned {
            write!(self.writer, "\x1b[1A\r\x1b[2K")?;
        }
        self.writer.flush()
    }
    pub fn take_error(&mut self) -> Option<io::Error> {
        self.error.take()
    }
}
impl<W: Write> Drop for LiveOutput<W> {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}
impl<W: Write> UiSink for LiveOutput<W> {
    fn update(&mut self, view: &ProgressView) {
        self.resize(TerminalCaps::detect());
        if let Err(error) = self.draw(view, Instant::now()) {
            self.error = Some(error);
        }
    }
    fn wants_update(&mut self) -> bool {
        self.is_due(Instant::now()) && self.is_enabled()
    }
    fn enabled(&self) -> bool {
        self.is_enabled()
    }
}
