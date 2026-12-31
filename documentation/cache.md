# Cached observations

These options are available starting with dutop 0.2.0.

`dutop` can save a complete scan, including the entries below the folders shown
in the report. A later command can reuse that observation for the same directory
or one of its descendants. Use `--cached` to change `--top` or `--depth`
without another filesystem scan. The depth option requires 0.4.0 or newer.
Starting with 0.4.1, `dutop --cached` groups the saved entries by immediate
folder, even for a scan saved by 0.4.0. Use `--cached --depth 3` to see
the previous ranking.

## Choose how to read

| Command | Behavior |
| --- | --- |
| `dutop [DIRECTORY]` | Preview a compatible observation in a terminal, then validate with supported macOS history or a full scan. |
| `dutop --cached [DIRECTORY]` | Show the saved observation and its age, with **not revalidated**. Do not traverse descendants. Fail with code 1 if no compatible observation exists. |
| `dutop --refresh [DIRECTORY]` | Skip the saved preview, scan the entire tree and replace the observation after success. |
| `dutop --no-cache [DIRECTORY]` | Scan without discovering, opening, reading or writing the cache. |
| `dutop --cache-info` | Show cache location, snapshot count and managed storage sizes. |
| `dutop --cache-clear` | Remove managed observations. Leave unrelated files and symlink targets alone. |

The three scan flags conflict with each other. Maintenance flags cannot be
combined with a directory, scan flags, `--depth` or an explicit `--top`.

```sh
dutop ~/projects
dutop --cached --top 20 ~/projects
dutop --cached --depth 3 ~/projects
dutop --cached --depth 5 ~/projects
dutop --cached ~/projects/app
dutop --refresh ~/projects/app
```

**dutop does not infer freshness from a directory's modification time.**
A write deep in a tree need not change the root's timestamp. Default mode validates
change history and candidate metadata on supported macOS volumes; otherwise it
scans. `--refresh` always scans. `--cached` skips validation and can return entries
that have since changed or disappeared. The explicit
root must still exist and match the recorded directory identity.

## During a scan

The largest entries stay first. `[cached]` marks an old row that has not been
visited. `[scan]` marks a folder still being measured. An unmarked row has been
measured in this pass. Percentages appear only in the final report.

When the scanner reaches a folder, one `[scan]` row replaces its saved paths.
After that branch finishes, the preview shows the selected paths together.
This keeps the parent and its descendants out of the same ranking.

The preview updates at most four times per second, skips identical frames, and
fits the current terminal height. A short terminal may show fewer rows than
`--top`; the full requested report prints once at the end. A resize abandons the
old cursor coordinates rather than erasing earlier shell output; one previous
preview can remain in scrollback after reflow.

Live panels require stdout and stderr to reference the same terminal. Piped
stdout and `TERM=dumb` get one final report. `NO_COLOR` disables colors. `Ctrl+C`
returns 130; there is no alternate screen, raw keyboard mode or resident background service.

## Storage and accounting

| System | Default location |
| --- | --- |
| macOS | `~/Library/Caches/dutop` |
| Linux | `$XDG_CACHE_HOME/dutop` when XDG_CACHE_HOME is absolute, otherwise `~/.cache/dutop` |

Each complete observation is an immutable SQLite file. SQLite is bundled into
the executable: no external database, Python runtime or service is required.
The cache directory is private to its owner. Names are stored as raw bytes and
escaped only for display.

Committed observations have a 256 MiB budget and least-recently-used eviction.
A separate 256 MiB allowance bounds staging. Publication makes the new file
durable before evicting old files; during promotion that allowance also covers
the new file until eviction finishes. A crashed promotion can leave extra old
generations for cleanup. Total managed storage remains bounded by both allowances.
An observation larger than the budget is not saved; the filesystem report still
works. A writer waits at most 200 ms for the cache lock. Readers can use completed
observations while another command scans.

Partial, cancelled and failed scans do not replace the previous complete
observation. An unusable, unwritable or busy cache produces a warning, not a
failed otherwise-complete filesystem scan. `--cached` requires a usable cache.
Cache metadata is disposable; clear it to rebuild after a format change.

Cached subdirectory totals follow the same root-scoped hard-link accounting as
a standalone scan. Where necessary, dutop recomputes ownership from stored
entries. It does not just copy a parent report's displayed row. If the cache
directory is itself under the scanned root, its allocated space is included.

Version 0.4.0 can read existing 0.3.x observations. New observations index
folder children for faster path selection. The index is optional for reads.
No cache reset is needed. A deeper view can read more of the local cache.

Both fresh and saved reports are observations of a changing filesystem, not an
atomic filesystem snapshot or a guarantee of bytes freed by deletion. Mount
changes and inode reuse can invalidate old observations; use `--refresh` when
the underlying storage changes.

## Incremental refresh

Starting with 0.3.1, the macOS adapter uses maintained `objc2` framework bindings.
Existing 0.3.0 observations and event cursors remain compatible: upgrading does
not require `--cache-clear` or a forced rescan. The usual history and filesystem
validation still applies before reusing a saved observation.

On macOS, a saved generation can use persistent per-volume FSEvents history.
Observation starts before scanning. Changed paths identify subtrees to reread;
events are not treated as byte deltas. Repeated historical events are compared
with indexed identity, allocation, link counts and modification/change times.
Coalesced recursive events always require a subtree scan. A small change can
still require scanning its containing directory and recalculating the stored
index's aggregates and hard-link attribution.

A temporary child of the same executable owns the Apple event API. It performs
a synchronous flush after historical delivery, while the parent enforces a
checkpoint deadline and terminates/reaps the child on timeout or cancellation.
No extra binary, permanent daemon, network service or system-history purge is
installed. Only paths inside the requested root are returned or persisted;
volume events outside it are used conservatively for hard-link/mount coverage.

Full scans are required after 24 hours, loss/unknown events, unavailable history,
volume/root replacement, multiple-volume coverage, or uncertain outside-root
hard-link changes. At most three catch-up batches are attempted. A busy tree then
gets one final full observation without a trusted incremental cursor. An
unchanged validated query leaves the old generation/cursor intact, so its
`--cached` timestamp remains the time of the saved observation.

If the cache directory lies under the requested root, its usage is included and
Auto uses one full scan without event catch-up. This avoids chasing the command's
own database writes. Linux also uses full scans in Auto; `--cached` and ancestor
snapshot reuse remain available. There is no Linux watcher or performance-parity
claim.

FSEvents is advisory, not an atomic filesystem snapshot. There is no guaranteed
speedup in Auto: historical overlap, volume activity, child startup and index
updates add overhead. Whether incremental validation is faster depends on the
filesystem and workload. `--cached` is the explicit option for reading a saved
observation without revalidating it; use `--refresh` when freshness matters.
