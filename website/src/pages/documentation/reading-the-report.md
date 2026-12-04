---
layout: ../../layouts/Doc.astro
title: Read the report
description: Understand the rankings, percentages, colors and progress markers.
slug: reading-the-report
section: Usage
---

![Actual top-four report from dutop, with folder and file rankings and a complete total.](/dutop/images/dutop-preview.png)

## Two independent rankings

| Field            | Meaning                                                                       |
| ---------------- | ----------------------------------------------------------------------------- |
| `FOLDERS 4 / 61` | Four folders displayed out of 61 immediate folders found.                     |
| `FILES 4 / 282`  | Four non-directory entries displayed out of 282, including links.             |
| `SIZE`           | Allocated disk space. A folder includes its descendants.                      |
| `% TOTAL`        | The entry's allocation divided by the complete scanned directory total.       |
| `[LINK]`         | A symbolic link whose target is excluded.                                     |
| `TOTAL`          | Every scanned entry, including hidden paths and entries outside the rankings. |

Rows are sorted from largest to smallest. Scanning a child directory produces a
new view at that level. Hard links and directory metadata mean displayed rows do
not necessarily add up to the total.

## Colors compare entries within a panel

With `--top` above three, the largest entry is strong red. Intermediate entries
transition through yellow. Entries at or below 20% of that panel's largest entry
keep the normal green size and cyan percentage. Top counts of one, two or three
use the normal colors throughout.

**The printed percentage and the color scale are different.** A red folder is
the largest in its panel; its printed percentage is still its share of the full
directory. Asking for 99 rows instead of ten does not change either value for
the same scan.

## While scanning

| Marker     | Meaning                                                    |
| ---------- | ---------------------------------------------------------- |
| `[cached]` | An older saved row that has not been visited in this pass. |
| `[scan]`   | A folder still being measured.                             |
| No marker  | Measured in the current pass.                              |

Percentages appear in the final report. Live output fits the current terminal
height and updates at most four times per second. Redirected output receives a
single final report.

## Partial totals are explicit

If some entries cannot be read, the report says **PARTIAL TOTAL** and uses
**% KNOWN** for percentages. It reports the error count and exits with code 1.
Do not treat that number as the entire directory's usage.

See [troubleshooting](../troubleshooting/) for permissions and
[size accounting](../size-accounting/) for links, sparse files and shared storage.
