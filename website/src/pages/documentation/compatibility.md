---
layout: ../../layouts/Doc.astro
title: Compatibility & limits
description: Native platforms, Windows preview status and the boundaries of filesystem observations.
slug: compatibility
section: Under the hood
---

## Published platforms

| Platform                | Architecture         | Packages and baseline                                      |
| ----------------------- | -------------------- | ---------------------------------------------------------- |
| macOS                   | Apple Silicon, Intel | Native archives and Homebrew; macOS 13+ deployment target. |
| Linux                   | ARM64, x86_64        | Static musl archives, Debian packages and Homebrew.        |
| Windows desktop preview | ARM64, x64           | MSI and portable ZIP; DirectX 12 graphics.                 |

Unix native CI runs on macOS 15 and Ubuntu 24.04. Windows runs native ARM64 and
x64 checks. Installation and folder navigation have also been checked manually
on Windows ARM64 in UTM. Deployment targets are not a claim that every older
system, GPU, filesystem or network share has been tested.

## CLI and desktop are separate packages

The shared Rust scanner is used by both interfaces. GUI dependencies remain in
the separate desktop workspace and do not enter CLI, Homebrew or Debian binaries.
Installed packages do not need a Rust or Python runtime.

Windows has saved root-folder preferences and an in-memory scan tree. It does not
yet persist scan results or provide journal-based incremental refresh. Use Rescan
to replace the observation after files change.

## Filesystem limits

Scanning is read-only, but the filesystem can change while it is being read.
Snapshots, clones, hard links and shared allocations complicate the relationship
between totals and reclaimable space. Unreadable entries produce explicit partial
results. Network mounts can be slow; cancellation may have to wait for an OS I/O
operation.

Linux default mode revalidates with a full scan. macOS incremental refresh requires
usable persistent event history and falls back to a full scan when that history
is insufficient. `--cached` skips revalidation on both systems and can be stale.
[Read the full cache limits](../cache/#incremental-refresh).

## What dutop does not do

- Delete or move your files.
- Provide a live filesystem watcher or permanent background daemon.
- Turn the report into a capacity/free-space display for an entire disk.
- Follow child symlink targets or Windows junctions.
- Guarantee that deleting an entry frees its reported allocation.

See [installation](../installation/) for downloads and [size accounting](../size-accounting/)
for the meaning of the report.
