**dutop 0.3.3 refreshes the Windows desktop and bundled SQLite cache dependencies.**

### What changed

- **Windows desktop:** updated eframe/egui to 0.38.1, icon fonts to 0.15 and
  native folder dialogs to rfd 0.18. The light theme and compact folder explorer
  are preserved. DirectX 12 uses the compatible wgpu 30 renderer. The updated
  UI libraries include text-rendering and screenshot fixes.
- **Cache dependencies:** updated rusqlite to 0.44 and bundled SQLite to 3.55.0.
  Checked unsigned integer conversions remain enabled, and the cache schema
  is unchanged. Existing saved observations and macOS event cursors remain
  compatible; no cache reset is required.
- **Other dependencies:** refreshed Unicode segmentation and desktop
  serialization libraries. GUI dependencies remain outside the macOS/Linux CLI.
- **Distribution:** refreshed exact upstream license snapshots for Windows.
  The release workflow prepares and verifies the packages; a maintainer
  publishes the verified bundle through their own GitHub account.
- **Website and CI:** updated documentation-site dependencies, including fixes
  for security advisories in the SVG selector libraries, and Pages upload.
  Corrected the documented Dependabot checks and preserved pending main checks
  when several changes merge in succession.

### Upgrade

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.3.3_amd64.deb`, or select the ARM64
package. Windows users can run the matching MSI or extract the portable ZIP.
Verify manual downloads against the attached `SHA256SUMS`.

### Platforms and limits

- **macOS:** Apple Silicon and Intel archives; macOS 13+ deployment target.
- **Linux:** ARM64 and x64 static musl archives and Debian packages.
- **Windows:** ARM64 and x64 installers and portable ZIPs. Installers remain
  unsigned, and the desktop remains a preview with an in-memory scan tree.

Source-build requirements are unchanged: Rust 1.89 for the CLI, Rust 1.85 for
its shared core and native adapters, and Rust 1.100 for the Windows desktop.
Installed packages do not require Rust, Python or an external SQLite library.

Linux revalidates with a full scan. Incremental refresh requires supported macOS
event history. Windows does not gain persistent scan caching in this release.
Default mode still validates filesystem history before reuse; `--cached` remains
an explicit, potentially stale read. Allocated disk space is not a guarantee of
bytes freed by deletion.

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.3.3/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.3.3/documentation/cache.md).
