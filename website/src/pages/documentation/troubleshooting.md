---
layout: ../../layouts/Doc.astro
title: Troubleshooting
description: Slow scans, permissions, stale observations, terminal output and Windows startup.
slug: troubleshooting
section: Usage
---

## A scan takes a while

dutop visits metadata throughout the selected tree. Entry count, storage latency,
network mounts and permissions affect the time. `--top 4` scans the same tree as
`--top 99`; only the displayed list is smaller. `[scan]` means a folder is still
being measured. Cancel with Ctrl+C if needed.

To read an earlier observation immediately, use `--cached`. It is not a fresh
filesystem check. Default-mode incremental validation is available only under
the documented macOS conditions and does not guarantee a speedup.

## A parent folder disappeared from the ranking

Check `dutop --version` and the `--depth` option. Version 0.4.0 defaulted to
three levels. Starting in 0.4.1, `dutop` defaults to one. At higher depths,
nested folders can replace a parent when they cover at least 90% of its
allocation. Use `dutop --depth 1` for immediate folders on either version.

## The total says PARTIAL

Read the diagnostics on stderr. Permission failures and unreadable entries mean
the full total is not known. Run against a directory your account can access.
On macOS, privacy controls can restrict protected locations independently of
ordinary Unix permissions. Changing the top count does not resolve permissions.

## A link in /Volumes is 0 B

Child symlink targets are deliberately excluded. Pass the volume link itself as
the scan root if you intend to measure its target:

```sh
dutop "/Volumes/Macintosh HD"
```

That can cover a very large tree and still encounter protected paths. It is not
equivalent to reading the whole disk's capacity/free-space meter.

## A cached report is missing or old

`--cached` needs a compatible complete observation. It can be missing after
eviction, cache cleanup or changes to directory identity. Scan normally to create
a new observation, or use `--refresh` for a full scan. Cancelled and partial scans
do not replace an earlier complete observation.

```sh
dutop --cache-info
dutop --refresh ~/Downloads
```

## Colors or progress are missing

Colors are disabled for redirected stdout, `NO_COLOR` and `TERM=dumb`. Live panels
require stdout and stderr to reference the same terminal. Narrow terminals stack
the panels and prioritize names and sizes. These are intentional output modes.

## The wrong installed version runs

```sh
type -a dutop
dutop --version
brew update
brew upgrade dutop
```

A manually installed executable may appear before Homebrew's executable in PATH.
Use the matching installation method to update or remove it.

## Windows reports an unknown publisher or cannot start

Current installers are unsigned. Verify the package against the release's
`SHA256SUMS`. Choose the correct architecture: ARM64 for Windows on Apple Silicon
UTM, x64 for Intel/AMD. The preview requires a working DirectX 12 graphics path.
See [Windows compatibility](../windows/#accounting-and-limits) for current limits.

## Report a reproducible issue

Include the dutop version, OS, architecture, command and expected/actual result
in a [GitHub issue](https://github.com/JuanFontes/dutop/issues). Use sample paths
and remove private filenames before sharing output. For a partial report, include
the diagnostic text as well as the panels.
