**dutop 0.4.1 restores one row per immediate folder by default.**

### What changed

- **Compare projects at a glance.** Running `dutop` or `dutop --top 20` now
  ranks the folders directly inside the scanned directory. Each size includes
  the complete subtree. Files, links and the full total are unchanged.
- **Explore on demand.** Run `dutop ./project` to inspect a project, or
  `dutop --depth 3` to reproduce the 0.4.0 ranking. Use `dutop --cached`
  to regroup an existing observation without a new scan.
- **Shell pipelines.** Help and version output now exit cleanly when a reader
  such as `head` closes the pipe early.

No cache reset is required. The Windows explorer is unchanged.

### Upgrade

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.4.1_amd64.deb`, or select the ARM64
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

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.4.1/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.4.1/documentation/cache.md).
