---
layout: ../../layouts/Doc.astro
title: Everyday examples
description: Practical commands for downloads, projects, saved scans and plain-text reports.
slug: examples
section: Usage
---

## Find the largest entries here

```sh
dutop
```

The default is ten entries per panel. Folder paths can reach three levels
deep. A parent and its descendants never appear in the same ranking.

## Find which build is taking the space

```sh
dutop --top 4 ./workspace
dutop --depth 1 ./workspace
dutop --cached --depth 5 ./workspace
```

If builds account for nearly all of `crates/`, the first command can show
`crates/desktop/target/` and `crates/cli/target/` on separate lines. The
second groups them under `crates/`. The third reuses the saved observation
and considers paths up to five levels deep. The files panel stays at the root.
See [how folder paths are selected](../size-accounting/).

## Inspect a specific directory

```sh
dutop --top 4 ~/Downloads
dutop -n 20 ./projects
dutop --top=99 "/path/with spaces"
```

Use quotes for paths with spaces. Top controls the displayed ranking, not the
depth or cost of the scan. The full total does not change when you request fewer rows.

## Go deeper using a saved observation

```sh
dutop ~/projects
dutop --cached ~/projects/my-app
dutop --cached --top 20 ~/projects/my-app
```

A complete parent scan saves descendants as well. If that observation is still
available and compatible, the child report can be produced without traversing
the child's filesystem tree. It is explicitly **not revalidated** and can be stale.
If there is no usable saved observation, `--cached` exits with code 1.

## Get a new reading

```sh
dutop --refresh ~/Downloads
```

This forces a complete scan. Default mode also checks the filesystem, but may
use supported macOS change history to refresh only affected subtrees.
[Read the cache tradeoffs](../cache/).

## Leave the cache out of it

```sh
dutop --no-cache ./project
```

This command neither reads nor writes dutop cache data. It still measures the
directory and includes hidden entries.

## Save a readable report

```sh
dutop --top 20 ~/Downloads > disk-usage.txt
NO_COLOR=1 dutop ./projects
```

Redirected output has no ANSI colors and contains the final report, not live
progress frames. Errors go to stderr. If you write the report inside the scanned
directory, it is itself part of that changing directory; choose an output path
outside the scan for a cleaner comparison.

## Inspect or clear local storage

```sh
dutop --cache-info
dutop --cache-clear
```

These commands operate on saved observations, not your source files. Do not
combine them with a directory, scan flags or an explicit top count.
