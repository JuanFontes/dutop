# dutop-macos-events

Private macOS bridge with a safe `Client` API. The main dutop crate still forbids
unsafe code. `fsevent-sys` supplies declarations; this crate owns their lifecycle.

- A temporary child of the same executable owns one thread-confined stream.
  It starts before scanning, replays per-device FullHistory and checks the
  event-store UUID. It never purges system history.
- `HistoryDone` precedes a synchronous flush. Async flush alone raced with recent
  changes in native tests. Calls that macOS cannot cancel stay in the child;
  its parent reads a nonblocking private pipe with a deadline and kills/reaps it
  on error, timeout, cancellation or Drop. There is no resident worker.
- Context memory outlives stop, unschedule, invalidate and release. The native
  context owns a raw allocation from `Box::into_raw`; it is reclaimed once after
  stream shutdown. Rust accesses it only between native calls. The native stream
  is not Send/Sync. Callback panics and unknown/lost events invalidate
  coverage. The callback retains at most 65,536 paths / 8 MiB of path bytes;
  the parent rejects frames above 16 MiB.
- Volume-wide observation catches relevant ancestor, outside-root hard-link and
  mount activity. Only root-relative paths leave the child. Historical ancestor
  creation alone does not invalidate an already identified root; rename, removal
  and recursive uncertainty do. The caller still validates the root identity.
- Paths remain raw Unix bytes. No file contents are read or scanned files changed.

The executable's private worker argument is an internal versioned pipe protocol,
not a supported user command. Worker failure must select a full scan, never an
empty trusted change batch. Native tests use disposable fixtures and treat
unavailable FSEvents as unavailable/failing evidence, not a successful replay.
