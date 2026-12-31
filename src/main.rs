use dutop::{
    cache::{Cache, CacheConfig},
    cli,
    refresh::{self, CacheMode, RunRequest},
    render::live::{LiveOutput, TerminalCaps},
    render::terminal::{TerminalWriter, cancellation_message},
    render::{render, safe},
};
use std::{
    ffi::OsStr,
    io::{self, IsTerminal, Write},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

struct Progress(bool);

impl Progress {
    fn start() -> Self {
        let active = io::stderr().is_terminal()
            && std::env::var_os("TERM").as_deref() != Some(OsStr::new("dumb"));
        if active {
            let _ = write!(io::stderr(), "Scanning disk usage… (Ctrl+C cancels)");
            let _ = io::stderr().flush();
        }
        Self(active)
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if self.0 {
            let _ = write!(io::stderr(), "\r\x1b[K");
        }
    }
}

fn run() -> io::Result<u8> {
    let raw: Vec<_> = std::env::args_os().collect();
    #[cfg(target_os = "macos")]
    if raw.len() == 2 && raw[1] == dutop_macos_events::WORKER_ARG {
        return dutop_macos_events::worker_main().map(|()| 0);
    }
    let args = match cli::command().try_get_matches_from(&raw) {
        Ok(args) => args,
        Err(error) => {
            use clap::error::ErrorKind::{DisplayHelp, DisplayVersion};
            if matches!(error.kind(), DisplayHelp | DisplayVersion) {
                write!(io::stdout().lock(), "{error}")?;
                return Ok(0);
            }
            // Escape copies only for error presentation; successful paths keep their bytes.
            let escaped = raw.iter().map(|arg| safe(arg));
            match cli::command()
                .color(clap::ColorChoice::Never)
                .try_get_matches_from(escaped)
            {
                Err(display) => eprint!("{display}"),
                Ok(_) => eprintln!("Invalid arguments; run dutop --help."),
            }
            return Ok(2);
        }
    };
    let (path, top, depth, mode) = match cli::parse(&args) {
        cli::Action::Scan {
            directory,
            top,
            depth,
            mode,
        } => (directory, top, depth, mode),
        action => {
            let mut cache = Cache::open(CacheConfig::discover()?).map_err(io::Error::other)?;
            match action {
                cli::Action::CacheInfo => {
                    let info = cache.info().map_err(io::Error::other)?;
                    println!(
                        "Cache: {}\n{} snapshot(s) · {} bytes committed · {} bytes staging",
                        safe(info.directory.as_os_str()),
                        info.snapshots,
                        info.committed_bytes,
                        info.staging_bytes
                    );
                }
                cli::Action::CacheClear => {
                    cache.clear().map_err(io::Error::other)?;
                    println!("Cached observations cleared.");
                }
                _ => unreachable!(),
            }
            return Ok(0);
        }
    };
    let cancelled = Arc::new(AtomicBool::new(false));
    let output_phase = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        Arc::clone(&output_phase),
    )?;
    signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&cancelled))?;
    let mut caps = TerminalCaps::detect();
    let preview_writer: Box<dyn Write> = if caps.same_tty {
        match TerminalWriter::open(Arc::clone(&cancelled)) {
            Ok(writer) => Box::new(writer),
            Err(_) => {
                caps.same_tty = false;
                Box::new(io::stderr())
            }
        }
    } else {
        Box::new(io::stderr())
    };
    let mut live = LiveOutput::new(preview_writer, caps, top);
    let progress = if !live.is_enabled() && mode != CacheMode::CachedOnly {
        Some(Progress::start())
    } else {
        None
    };
    let config = if mode == CacheMode::Disabled {
        None
    } else {
        CacheConfig::discover().ok()
    };
    let result = refresh::run_native(
        &RunRequest {
            directory: path.clone(),
            depth,
            mode,
        },
        config.as_ref(),
        &cancelled,
        &mut live,
    );
    live.resize(TerminalCaps::detect());
    let preview_error = live.clear().err().or_else(|| live.take_error());
    drop(progress);
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    // From this point a blocked diagnostic/final write must also be cancellable.
    output_phase.store(true, Ordering::Relaxed);
    if let Some(error) = preview_error {
        // A partial paint has unknown coordinates; start a fresh output line.
        writeln!(io::stderr())?;
        eprintln!(
            "dutop: preview unavailable: {}",
            safe(OsStr::new(&error.to_string()))
        );
    }
    let outcome = result.map_err(|error| {
        io::Error::new(error.kind(), format!("{}: {error}", safe(path.as_os_str())))
    })?;
    let report = outcome.report;
    if let Some(warning) = outcome.cache_warning {
        eprintln!("dutop: {}", safe(OsStr::new(&warning)));
    }
    let stdout = io::stdout();
    let width = rustix::termios::tcgetwinsize(&stdout)
        .ok()
        .map(|size| usize::from(size.ws_col))
        .filter(|width| *width > 0)
        .or_else(|| {
            std::env::var("COLUMNS")
                .ok()?
                .parse::<u16>()
                .ok()
                .filter(|n| *n > 0)
                .map(usize::from)
        })
        .unwrap_or(100);
    let color = stdout.is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var_os("TERM").as_deref() != Some(OsStr::new("dumb"));
    // Output has no external state to unwind. SIGINT must also stop a blocked pipe.
    output_phase.store(true, Ordering::Relaxed);
    let output = render(&report, width, top, color);
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if let Some(observed) = outcome.cached_at {
        let age = observed.elapsed().unwrap_or_default().as_secs();
        writeln!(
            stdout.lock(),
            "CACHED · observed {age}s ago · not revalidated"
        )?;
    }
    writeln!(stdout.lock(), "{output}")?;
    Ok(u8::from(report.partial))
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {
            cancellation_message();
            ExitCode::from(130)
        }
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("dutop: {}", safe(OsStr::new(&error.to_string())));
            ExitCode::FAILURE
        }
    }
}
