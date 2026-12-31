---
layout: ../../layouts/Doc.astro
title: CLI reference
description: All public command-line options, output behavior and exit codes.
slug: cli-reference
section: Usage
---

```text
dutop [OPTIONS] [DIRECTORY]
```

The CLI is distributed for macOS and Linux. The [Windows application](../windows/)
provides a separate graphical interface.

## Arguments and options

| Option          | Default / accepted value | Behavior                                                           |
| --------------- | ------------------------ | ------------------------------------------------------------------ |
| `DIRECTORY`     | Current directory (`.`)  | Root to measure.                                                   |
| `-n, --top <N>` | `10`; integer `1`–`99`   | Maximum entries in each panel.                                     |
| `--depth <N>`   | `1`, positive integer    | Maximum folder path depth. Use `3` for the 0.4.0 view.             |
| `--cached`      | Off                      | Read a saved observation without revalidating descendants.         |
| `--refresh`     | Off                      | Force a full scan and replace the saved observation after success. |
| `--no-cache`    | Off                      | Scan without reading or writing cache data.                        |
| `--cache-info`  | —                        | Show the cache location, sizes and observation count.              |
| `--cache-clear` | —                        | Remove managed cached observations.                                |
| `-h, --help`    | —                        | Print help and examples.                                           |
| `-V, --version` | —                        | Print the installed version.                                       |

`--cached`, `--refresh` and `--no-cache` are mutually exclusive. Maintenance
commands cannot be combined with a directory, scan flags, `--depth` or an explicit `--top`.
An invalid combination is an argument error, not an implicit fallback.

Starting in 0.4.1 the CLI ranks immediate folders by default. With `--depth 2`
or higher, it selects [non-overlapping folder paths](../size-accounting/)
before applying `--top`. The complete tree contributes to the total at any
depth. Files and links stay at the first level.

Without a scan flag, dutop previews a compatible saved observation in a terminal,
then validates using macOS change history where supported or a full scan.

## Environment and output

| Setting                            | Effect                                         |
| ---------------------------------- | ---------------------------------------------- |
| `NO_COLOR` is set                  | Disable colors, even if the value is empty.    |
| `TERM=dumb`                        | Disable colors and live progress.              |
| Stdout is redirected               | Emit a single, plain-text final report.        |
| Absolute `XDG_CACHE_HOME` on Linux | Store observations in `$XDG_CACHE_HOME/dutop`. |

macOS uses `~/Library/Caches/dutop`; Linux otherwise uses `~/.cache/dutop`.
Reports go to stdout. Progress and diagnostics go to stderr. There is no JSON
output mode, delete command or permanent watcher.

## Exit codes

| Code  | Meaning                                                                                   |
| ----- | ----------------------------------------------------------------------------------------- |
| `0`   | Complete result; also used when a downstream consumer closes its pipe.                    |
| `1`   | Partial scan or runtime error, including an invalid root or missing cache for `--cached`. |
| `2`   | Invalid arguments.                                                                        |
| `130` | Cancelled with Ctrl+C.                                                                    |

```sh
dutop --top 4 ~/Downloads > disk-usage.txt
status=$?
printf 'dutop exit status: %s\n' "$status"
```

The total is an observation of a changing filesystem. See
[how sizes work](../size-accounting/) before interpreting it as reclaimable space.
