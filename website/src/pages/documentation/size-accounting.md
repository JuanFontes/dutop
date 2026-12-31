---
layout: ../../layouts/Doc.astro
title: How sizes work
description: Allocated storage, recursion, hidden entries, links and the complete total.
slug: size-accounting
section: Under the hood
---

## Allocated space, not file length

dutop reads filesystem metadata and uses binary units: KiB, MiB and GiB.
A sparse file may have a very large logical length while occupying much less
allocated storage. File contents are not read to calculate these sizes.

On Unix, the scanner uses allocated block metadata. Windows uses native file
allocation information, including sparse and compressed allocation. Results can
differ across filesystems even for files with identical contents.

## How the CLI selects folder paths

The default (`--depth 1`) shows one row per immediate folder, including all
the space used by its descendants. Use `--depth 3` for the 0.4.0 view.

At higher depths, each folder at the limit represents its entire subtree. Moving
back up, dutop keeps the selected descendants when they account for at least
**90%** of a complete folder's allocated space. Otherwise it keeps the parent
instead. Empty and incomplete branches keep their own row.

For example, run `dutop --depth 2` where `projects/` uses 10 GiB. If `projects/web/` uses 6 GiB
and `projects/api/` uses 3 GiB, these two rows cover 90%. The other 1 GiB
still counts in the total. If the two paths cover only 8 GiB, the report
shows `projects/` at 10 GiB. The selection happens before `--top`.

Files and links in the right panel always come from the scan root.

The total includes entries beyond the top list, hidden paths, mounted filesystems
and directory metadata. A smaller top count does not reduce scan depth.

## Symbolic links and reparse points

Child symbolic links are listed but their targets are not followed. A symlink
explicitly supplied as the root can resolve to its target. Windows junctions and
other child reparse points are also excluded from traversal; cloud placeholders
are not downloaded.

This is why `/Volumes/Macintosh HD` can appear as a link with little or no own
allocation when its parent is scanned. To measure the target, pass that path
explicitly as the root.

## Hard links

Hard-linked data counts once in the full total. Individual file rows can each
show the same allocation. Folder totals attribute shared data to the first entry
reached in deterministic traversal order.

Consequently, visible row sizes need not add up to the total. Scanning a subfolder
as a new root can change attribution. Cached subfolder reports apply root-scoped
accounting from the stored entries; they do not simply reuse a parent's printed row.

## An observation, not a promise

Files can change during a scan. Snapshots, filesystem clones and shared storage
affect actual reclaimable bytes. **Allocated space is not a guarantee of the
space freed by deleting an entry.** dutop does not delete anything for you.

If entries cannot be read, the result is explicitly partial. See
[the report guide](../reading-the-report/) and [troubleshooting](../troubleshooting/).
