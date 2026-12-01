use dutop::{
    render::{
        live::{LiveOutput, TerminalCaps},
        render_progress,
    },
    report::{
        Entry, EntryKind,
        progress::{Phase, ProgressRow, ProgressView, RowState},
    },
};
use std::{
    cell::RefCell,
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};
#[derive(Clone, Default)]
struct Bytes(Rc<RefCell<Vec<u8>>>);
impl Write for Bytes {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn view() -> ProgressView {
    ProgressView {
        path: "/sample".into(),
        directories: vec![],
        files: (0..100)
            .map(|i| ProgressRow {
                entry: Entry {
                    name: format!("file-{i}").into(),
                    size: (100 - i) * 1024,
                    kind: EntryKind::File,
                },
                state: RowState::Measured,
            })
            .collect(),
        known_total: 102400,
        skipped: 0,
        cached_at: None,
        phase: Phase::Scanning,
    }
}
fn caps() -> TerminalCaps {
    TerminalCaps {
        width: 120,
        height: 24,
        same_tty: true,
        color: false,
        dumb: false,
    }
}
#[test]
fn live_throttles_to_four_updates_and_skips_equal_frames() {
    let bytes = Bytes::default();
    let mut output = LiveOutput::new(bytes.clone(), caps(), 10);
    let start = Instant::now();
    let mut v = view();
    output.draw(&v, start).unwrap();
    let initial = bytes.0.borrow().len();
    v.known_total += 1024;
    output.draw(&v, start + Duration::from_millis(100)).unwrap();
    assert_eq!(bytes.0.borrow().len(), initial);
    output.draw(&v, start + Duration::from_millis(250)).unwrap();
    let changed = bytes.0.borrow().len();
    assert!(changed > initial);
    output.draw(&v, start + Duration::from_millis(500)).unwrap();
    assert_eq!(bytes.0.borrow().len(), changed);
    output.clear().unwrap();
    drop(output);
    assert!(!String::from_utf8_lossy(&bytes.0.borrow()).contains("?1049"));
}
#[test]
fn live_caps_preview_to_terminal_height_and_hides_percentages() {
    for (width, height) in [(120, 20), (48, 20), (30, 5), (1, 1)] {
        let c = TerminalCaps {
            width,
            height,
            ..caps()
        };
        let text = render_progress(&view(), c, 99);
        assert!(
            text.lines().count() <= usize::from(height.saturating_sub(1).max(1)),
            "{text}"
        );
        assert!(!text.contains('%'));
        assert!(
            text.lines()
                .all(|l| unicode_width::UnicodeWidthStr::width(l) <= usize::from(width)),
            "{text}"
        );
    }
}
#[test]
fn resize_never_rewinds_scrolled_content() {
    let bytes = Bytes::default();
    let mut output = LiveOutput::new(bytes.clone(), caps(), 99);
    let start = Instant::now();
    output.draw(&view(), start).unwrap();
    let before = bytes.0.borrow().len();
    output.resize(TerminalCaps {
        width: 40,
        height: 4,
        ..caps()
    });
    output
        .draw(&view(), start + Duration::from_secs(1))
        .unwrap();
    let tail = bytes.0.borrow()[before..].to_vec();
    assert!(!tail.windows(4).any(|b| b == b"\x1b[1A"));
}
#[test]
fn cached_and_scanning_rows_are_distinct() {
    let mut v = view();
    v.files.truncate(3);
    v.files[0].state = RowState::Cached;
    v.files[1].state = RowState::Scanning;
    let text = render_progress(&v, caps(), 10);
    assert!(text.contains("[cached]"));
    assert!(text.contains("[scan]"));
    assert!(text.contains("file-2"));
}

#[test]
fn short_preview_keeps_requested_top_heat_colors() {
    let text = render_progress(
        &view(),
        TerminalCaps {
            height: 9,
            color: true,
            ..caps()
        },
        4,
    );
    assert!(text.contains("FILES 2 / 100"));
    assert!(text.contains("\x1b[38;2;255;64;64m"), "{text}");
}

#[test]
fn partial_preview_write_failure_never_rewinds_unpainted_rows() {
    struct Fails {
        bytes: Bytes,
        writes: usize,
    }
    impl Write for Fails {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            match self.writes {
                1 => self.bytes.write(&bytes[..1]),
                2 => Err(io::Error::other("transient output failure")),
                _ => self.bytes.write(bytes),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let bytes = Bytes::default();
    let mut output = LiveOutput::new(
        Fails {
            bytes: bytes.clone(),
            writes: 0,
        },
        caps(),
        10,
    );
    assert!(output.draw(&view(), Instant::now()).is_err());
    let before = bytes.0.borrow().len();
    output.clear().unwrap();
    drop(output);
    let tail = bytes.0.borrow()[before..].to_vec();
    assert!(!tail.windows(4).any(|w| w == b"\x1b[1A"));
}
