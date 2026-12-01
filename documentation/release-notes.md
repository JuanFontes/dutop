**dutop 0.2.0 adds saved observations and incremental refresh.**

- Save complete directory trees and reuse them for the same directory or a
  subfolder, independently of the selected top count.
- Use `--cached` for immediate saved output, `--refresh` for a full scan, and
  `--no-cache` to bypass storage. Inspect or remove observations with
  `--cache-info` and `--cache-clear`.
- Preview saved rows and scan progress in terminals, then leave one final report.
  Piped output remains plain and terminal updates respect cancellation and resize.
- Reconcile changed subtrees on supported macOS volumes using persistent FSEvents
  history. Missing or uncertain history falls back to scanning; Linux uses full
  scans. No background service is installed or kept running.
- Keep cache storage private and bounded. Partial scans, cancellation and cache
  write failures preserve the previous complete observation. SQLite is bundled;
  installed packages need neither Python nor a separate database.

### Performance and freshness

`--cached` skips revalidation and can show stale data. In one 12,880-file macOS
fixture it took about **10 ms**, compared with **68 ms without cache**. Automatic
validation traversed fewer entries but was slower in that fixture because of
event replay and index updates. This release does **not** promise that automatic
mode is faster than a full scan. See the
[measurements and limitations](https://github.com/JuanFontes/dutop/blob/v0.2.0/docs/cache-d2-verification.md).

### Install or upgrade

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

Native macOS and Linux archives are available for ARM64 and x86_64, plus Debian
packages for ARM64 and AMD64. Verify manual downloads against `SHA256SUMS`.
For Debian, use `sudo apt install ./dutop_0.2.0_amd64.deb` (or the `arm64` package).

macOS binaries target macOS 13+ and are tested on macOS 15. Linux binaries are
statically linked with musl and tested on Ubuntu 24.04. Windows is not supported.
Allocated disk space does not guarantee the space freed by deletion.
