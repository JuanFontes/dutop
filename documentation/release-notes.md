**dutop 0.3.0 brings a native folder explorer to Windows.**

Choose a root folder, expand the largest folders and inspect the files behind
their totals. The Windows application has a light interface, saved root folders,
Top 1–99, background scanning, cancellation and a per-user MSI installer that
creates a **Dutop** desktop shortcut. A portable ZIP is also available.

![dutop on Windows](https://raw.githubusercontent.com/JuanFontes/dutop/v0.3.0/documentation/images/dutop-windows.png)

### Downloads

- **Windows:** ARM64 and x64 MSI installers and portable ZIPs. Use ARM64 for
  Windows on Apple Silicon UTM and x64 for Intel/AMD Windows.
- **macOS:** Apple Silicon and Intel native archives, targeting macOS 13+.
- **Linux:** ARM64 and x64 static musl archives and Debian packages.
- **Integrity:** verify manual downloads against the included `SHA256SUMS`.

Windows installers are unsigned. The Windows desktop remains a preview: its
scanned tree stays in memory and is refreshed explicitly with Rescan. Persistent cache remains available in the
macOS/Linux CLI, with incremental refresh on supported macOS volumes. Linux
revalidates with a full scan. This release does not add those cache modes to Windows. GUI dependencies stay
out of CLI, Debian and Homebrew packages.

### Install or upgrade the CLI

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian: `sudo apt install ./dutop_0.3.0_amd64.deb`, or select the ARM64 package.
Windows users can run the matching MSI or extract the portable ZIP.

### CI and packaging

Draft PRs execute no jobs. Ready PRs run lint only. Main runs lint and native
tests; only the release workflow creates distribution packages. Release jobs
verify native packages, Windows desktop shortcuts, and installation/removal.

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.3.0/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.3.0/documentation/cache.md).
Allocated disk space is not a guarantee of bytes freed by deletion.
