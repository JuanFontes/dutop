use crate::refresh::CacheMode;
use clap::{Arg, ArgAction, Command, value_parser};
use std::{num::NonZeroUsize, path::PathBuf};

pub enum Action {
    Scan {
        directory: PathBuf,
        top: usize,
        depth: usize,
        mode: CacheMode,
    },
    CacheInfo,
    CacheClear,
}
pub fn parse(matches: &clap::ArgMatches) -> Action {
    if matches.get_flag("cache-info") {
        return Action::CacheInfo;
    }
    if matches.get_flag("cache-clear") {
        return Action::CacheClear;
    }
    Action::Scan {
        directory: matches.get_one::<PathBuf>("directory").unwrap().clone(),
        top: matches.get_one::<NonZeroUsize>("top").unwrap().get(),
        depth: matches.get_one::<NonZeroUsize>("depth").unwrap().get(),
        mode: if matches.get_flag("cached") {
            CacheMode::CachedOnly
        } else if matches.get_flag("refresh") {
            CacheMode::Refresh
        } else if matches.get_flag("no-cache") {
            CacheMode::Disabled
        } else {
            CacheMode::Auto
        },
    }
}

pub fn command() -> Command {
    Command::new("dutop")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Rank non-overlapping folder paths and immediate files by allocated space")
        .arg(
            Arg::new("directory")
                .value_name("DIRECTORY")
                .default_value(".")
                .value_parser(value_parser!(PathBuf))
                .help("Directory to scan; defaults to the current directory"),
        )
        .arg(
            Arg::new("top")
                .long("top")
                .short('n')
                .value_name("N")
                .default_value("10")
                .value_parser(parse_top)
                .help("Number of entries per panel (1–99)"),
        )
        .arg(
            Arg::new("depth")
                .long("depth")
                .value_name("N")
                .default_value("1")
                .value_parser(value_parser!(NonZeroUsize))
                .conflicts_with_all(["cache-info", "cache-clear"])
                .help("Maximum folder path depth in the ranking (1 shows immediate folders)"),
        )
        .arg(Arg::new("cached").long("cached").action(ArgAction::SetTrue).conflicts_with_all(["refresh","no-cache"]).help("Show a saved observation and exit without revalidating descendants"))
        .arg(Arg::new("refresh").long("refresh").action(ArgAction::SetTrue).conflicts_with("no-cache").help("Force a full scan and replace the saved observation"))
        .arg(Arg::new("no-cache").long("no-cache").action(ArgAction::SetTrue).help("Scan without reading or writing cache data"))
        .arg(Arg::new("cache-info").long("cache-info").action(ArgAction::SetTrue).conflicts_with_all(["directory","top","cached","refresh","no-cache","cache-clear"]).help("Show cache location, size and observation count"))
        .arg(Arg::new("cache-clear").long("cache-clear").action(ArgAction::SetTrue).conflicts_with_all(["directory","top","cached","refresh","no-cache"]).help("Remove dutop-managed cached observations"))
        .after_help(
            "Examples:\n  dutop\n  dutop --top 4 ~/Downloads\n  dutop --depth 3\n  dutop --cached --depth 5 ~/projects\n\
By default, preview saved data, then validate changes (macOS history or a full scan).\n\
--cached uses an older observation, labeled with its age; it can be stale.\n\
Sizes measure allocated disk space, not file length. Hidden entries are included.\n\
By default, each immediate folder has one row including all its descendants.\n\
With --depth 2 or higher, selected subfolders replace a parent when they cover\n\
at least 90% of its space. Files and links stay at the first level.\n\
The total includes every level and excludes child symlink targets.\n\
Percentages use the complete directory total; partial scans use the known total.\n\
Hard links count once in the total, so row sizes may not add up to it. Shared\n\
storage and snapshots mean totals do not predict space freed by deletion.\n\
Mounted filesystems are included. Ctrl+C cancels. Partial scans exit with status 1.\n\
With --top above 3, size and percentage colors scale from green through yellow\n\
to red relative to the largest entry in each panel. Small entries keep their\n\
normal colors. Displayed percentages still use the complete directory total.\n\
Colors respect NO_COLOR and TERM=dumb, and are disabled when output is piped.",
        )
}

fn parse_top(value: &str) -> Result<NonZeroUsize, String> {
    value
        .parse::<NonZeroUsize>()
        .ok()
        .filter(|n| n.get() <= crate::MAX_TOP)
        .ok_or_else(|| format!("must be a whole number between 1 and {}", crate::MAX_TOP))
}
