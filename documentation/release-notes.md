**dutop 0.3.2 updates the bundled SQLite cache dependencies while preserving existing saved scans.**

### What changed

- **Cache dependencies:** updated `rusqlite` from 0.37 to 0.43 and its bundled
  SQLite library. Checked unsigned integer conversions remain enabled; invalid
  negative values are rejected and out-of-range writes preserve the previous
  cache generation. The cache schema is unchanged.
- **Build requirements:** the CLI now requires Rust 1.89. The shared core and
  native adapters retain Rust 1.85; the Windows desktop requires Rust 1.100.
  Installed packages do not require Rust, Python or an external SQLite library.
- **CI:** verifies the CLI and shared core on their separate minimum Rust
  versions. Native tests still cover both architectures on macOS, Linux and Windows.
- **Website publishing:** releases refresh download links through a deployment
  from `main`, avoiding stale pages after a tag-based deployment. Build guides
  document the updated toolchain requirements.

### Upgrade

Existing 0.3.0 and 0.3.1 cache observations and macOS event cursors remain
compatible. There is no need to clear the cache. A cache created with the previous
SQLite integration was checked for reuse and incremental updates after file
growth, addition and removal. Default mode still validates filesystem history
before reuse; `--cached` remains an explicit, potentially stale read.

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.3.2_amd64.deb`, or select the ARM64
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

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.3.2/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.3.2/documentation/cache.md).
