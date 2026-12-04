**dutop 0.3.1 updates the native platform dependencies while preserving existing scans and cache behavior.**

### What changed

- **macOS:** replaced the deprecated `fsevent-sys` crate with maintained
  `objc2-core-services` and `objc2-core-foundation` bindings. Saved volume UUIDs,
  event cursors, cancellation and conservative full-scan fallbacks are preserved.
- **Windows:** updated the isolated filesystem adapter for `windows-sys` 0.101.
  ARM64 and x64 MSI installers and portable ZIPs remain separate from CLI packages.
- **Native dependencies:** updated signal handling and compatible Rust dependencies.
  The CLI and shared core still support Rust 1.85; the desktop requires Rust 1.100.
- **Documentation:** the [dutop website](https://juanfontes.github.io/dutop/)
  includes installation, examples, CLI reference, cache behavior and Windows guides.
- **CI:** ready Dependabot PRs run lint, minimum-Rust checks and native tests;
  other ready PRs run lint. Draft PRs execute no jobs. Main runs lint and native
  tests, website checks are scoped to their inputs, and only releases create
  application distribution packages.

### Upgrade

Existing 0.3.0 cache observations and macOS event cursors remain compatible.
There is no need to clear the cache. Default mode still validates filesystem
history before reuse; `--cached` remains an explicit, potentially stale read.

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.3.1_amd64.deb`, or select the ARM64
package. Windows users can run the matching MSI or extract the portable ZIP.
Verify manual downloads against the attached `SHA256SUMS`.

### Platforms and limits

- **macOS:** Apple Silicon and Intel archives; macOS 13+ deployment target.
- **Linux:** ARM64 and x64 static musl archives and Debian packages.
- **Windows:** ARM64 and x64 installers and portable ZIPs. Installers remain
  unsigned, and the desktop remains a preview with an in-memory scan tree.

Linux revalidates with a full scan. Incremental refresh requires supported macOS
event history. Windows does not gain persistent scan caching in this release.
GUI and Apple framework dependencies remain isolated to their own platforms.
Allocated disk space is not a guarantee of bytes freed by deletion.

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.3.1/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.3.1/documentation/cache.md).
