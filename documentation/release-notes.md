**dutop 0.3.5 updates system interfaces, release tooling and the documentation website.**

### What changed

- **System interfaces:** updated `rustix` from 1.1.6 to 1.1.7 in the CLI and
  desktop dependency lockfiles, including its compatible Windows bindings.
- **Homebrew packaging:** updated the pinned setup action used to test release
  archives on macOS and Linux. Installation commands remain the same.
- **Website:** updated Astro to 7.5.3 and Tabler icons to 3.61.0, along with
  their resolved build dependencies. Existing scoped SVG security overrides
  remain in place.
- **Upgrade compatibility:** the cache schema is unchanged. Existing saved
  observations and macOS event cursors remain compatible; no cache reset is
  required. Command options, size accounting and the Windows layout are unchanged.

### Upgrade

```sh
brew update
brew install juanfontes/tap/dutop   # New installation
brew upgrade dutop                # Existing installation
dutop --version
```

For Debian, use `sudo apt install ./dutop_0.3.5_amd64.deb`, or select the ARM64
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

Read the [Windows guide](https://github.com/JuanFontes/dutop/blob/v0.3.5/documentation/windows.md)
and [cache guide](https://github.com/JuanFontes/dutop/blob/v0.3.5/documentation/cache.md).
