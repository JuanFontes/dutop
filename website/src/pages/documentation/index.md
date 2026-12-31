---
layout: ../../layouts/Doc.astro
title: Introduction
description: Find large nested folders and files, with the complete disk usage below.
slug: ''
---

`dutop` helps you answer a simple question: **what is taking up space in this folder?**
It measures the tree, ranks folder paths separately from files in the scanned directory,
and includes the entire scan in the total.

## Choose your way in

| You want to…                           | Start here                             |
| -------------------------------------- | -------------------------------------- |
| Run your first command                 | [Quick start](quick-start/)            |
| Install on macOS or Linux              | [Installation](installation/)          |
| Explore folders in a Windows app       | [Windows desktop](windows/)            |
| See practical commands                 | [Everyday examples](examples/)         |
| Reopen an earlier scan quickly         | [Cache & refresh](cache/)              |
| Understand a number or a partial total | [Read the report](reading-the-report/) |

## A small command with a complete total

```sh
dutop --top 4 ~/Downloads
```

This shows up to four folder paths and four immediate files or links.
The CLI considers three folder levels by default. Use `--depth 1` to see only
immediate folders. The total includes hidden entries and everything beyond
those eight displayed rows.

The macOS/Linux CLI prints a report and exits. It does not start a permanent
background service or delete your files. Saved observations live in a local cache;
use `--no-cache` when you do not want to use or write it.

## The Windows application

The separate Windows preview uses the same Rust scanner. Choose a root folder,
expand its tree and select folders to inspect their files. It provides MSI and
portable ZIP packages for x64 and ARM64. Its scan stays in memory until you close
the app; use **Rescan** after files change.

## Know what the numbers mean

Sizes describe **allocated storage**, not file length or guaranteed space you
can reclaim. Hard links, sparse files, snapshots and shared blocks matter.
[How sizes work](size-accounting/) explains the accounting before you act on it.
