**dutop 0.4.0 shows which folders inside a project take up the space.**

### What changed

- **Nested folder paths by default.** See `crates/desktop/target/` and
  `crates/cli/target/` on separate lines. Each row measures its own subtree.
  A parent never appears alongside its descendants.
- **Choose the depth.** The CLI considers up to three levels by default.
  Use `dutop --depth 1` for the previous view or `dutop --depth 5` to go deeper.
  A complete folder with allocated space gives way to selected subfolders
  covering at least 90% of its size, before the top limit applies.
- **Same full total.** Files and links stay at the first level. Changing the
  depth or top count leaves the scan total and percentage denominator intact.
  The folder count now describes ranked paths at the selected depth.
- **Reuse existing scans.** Try `dutop --cached --depth 5` with a saved
  observation. No cache reset is required. The Windows explorer is unchanged.

### Upgrade

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.4.0_amd64.deb`, or select the ARM64
package. Windows users can run the matching MSI or extract the portable ZIP.
Verify manual downloads against the attached `SHA256SUMS`.

### Platforms and limits

- **macOS:** Apple Silicon and Intel archives; macOS 13+ deployment target.
- **Linux:** ARM64 and x64 static musl archives and Debian packages.
- **Windows:** ARM64 and x64 installers and portable ZIPs. Installers remain
  unsigned, and the desktop remains a preview with an in-memory scan tree.

Source-build requirements remain Rust 1.89 for the CLI, Rust 1.85 for the shared
core and native adapters, and Rust 1.100 for the Windows desktop. Installed
packages do not require Rust, Python or an external SQLite library.

Linux revalidates with a full scan. Incremental refresh requires supported macOS
event history. Windows does not gain persistent scan caching in this release.
Default mode still validates filesystem history before reuse; `--cached` remains
an explicit, potentially stale read. Allocated disk space is not a guarantee of
bytes freed by deletion.

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.4.0/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.4.0/documentation/cache.md).
