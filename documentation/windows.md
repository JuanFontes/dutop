# dutop Desktop for Windows

Choose a root folder, expand the folders that take up space, and select one to
inspect its immediate files. No terminal or Git repository is required.

**Status: desktop preview, distributed starting with 0.3.0.** The Windows
application is separate from the macOS/Linux CLI. Native MSI and ZIP packages
are available for x64 and ARM64. Installation, desktop shortcut launch and
folder navigation have been checked in Windows ARM64 on UTM.

![dutop Windows ARM64 preview: light explorer with UTM Guest Tools selected under Program Files (x86)](images/dutop-windows.png)

*Actual application running in Windows ARM64 on UTM.*

## Download

1. Open [Releases](https://github.com/JuanFontes/dutop/releases/latest).
2. Choose `dutop-desktop-VERSION-x86_64-pc-windows-msvc.msi` for Intel/AMD Windows
   or `dutop-desktop-VERSION-aarch64-pc-windows-msvc.msi` for Windows ARM64.
3. For a portable installation, download the matching `.zip` instead.
4. Download `SHA256SUMS` and compare the package hash before installing.

Use ARM64 for Windows in UTM on an Apple Silicon Mac. PR/main CI does not produce
installer downloads; packages are generated only by the release workflow.

The MSI installs for the current user under `%LOCALAPPDATA%\Programs\dutop`, adds
a **dutop** Start menu shortcut and a **Dutop** desktop shortcut, and supports
removal through **Settings → Apps**. Uninstall removes both shortcuts.
It does not add a service, scheduled task, global PATH entry or administrator requirement.
The ZIP runs directly after extraction. Both include licenses and dependency notices.

Builds are currently **unsigned**. Windows may display an unknown-publisher or
SmartScreen prompt. Download from this repository and compare the package hash
with `SHA256SUMS`, for example:

```powershell
Get-FileHash .\dutop-desktop-0.3.5-aarch64-pc-windows-msvc.msi -Algorithm SHA256
```

## Explore a folder

The desktop uses its own light palette, independently of the Windows theme.
Compact folder rows keep names, allocation and percentages aligned. Wide windows
also show inline size bars; narrow windows retain the numeric columns. The file
list scrolls independently so the selected-folder summary remains visible.

- **Choose folder / Add folder:** pick a root, or drop a folder into the window.
- **Arrow beside a folder:** expand its immediate subfolders, ranked by size.
- **Folder name:** show its immediate files and allocation in the details panel.
- **Root row:** return the details panel to the root.
- **Top:** show 1–99 entries per category/level; default 10. Totals include every entry.
- **Rescan:** replace the observation with a fresh reading of the root.
- **Cancel:** stop between filesystem operations and retain the previous observation.
- **Open in Explorer:** open the selected folder in Windows Explorer.
- **Saved folders:** reopen roots; right-click a saved entry to forget it.

The tree is retained in memory: expanding and selecting do not rescan the disk.
Readings are observations, not a live filesystem view. Rescan after changing files.
Preferences contain only saved root paths and the top count, in
`%LOCALAPPDATA%\dutop-desktop\settings.json`. The Windows preview does not yet
persist scan results or provide USN-journal incremental refresh.

## Accounting and limits

The shared Rust scanner measures allocation, including sparse/compressed file
allocation on Windows. Hidden entries are included. It does not read file contents.
Child symlinks, junctions and other reparse points are shown as links and are not
followed. Cloud placeholders are not downloaded. Inaccessible entries mark a
result as partial instead of silently reporting a complete total.

Hard-linked data contributes once to the root total. A folder's total retains
the attribution from that root scan; choosing a different root can change that
attribution. File rows show their own allocation and can therefore sum to more
than the folder total.

Windows CI targets native x64 and ARM64 runners. Windows 10/11 with DirectX 12
support is the intended desktop baseline; NTFS is the primary tested filesystem.
Other filesystems, network shares, cloud providers and GPU drivers can behave
differently. A large tree uses memory proportional to its entry count. Scanning
may wait on OS I/O; cancellation is cooperative, not a forced thread kill.

## Build and test

Install Rust **1.100.0**, the MSVC C++ build tools and Windows SDK. The shared core
and native adapters retain a Rust 1.85 floor. The separate macOS/Linux CLI requires
Rust 1.89; the graphical package has its own newer toolchain floor.

Update the graphics dependencies together: `eframe`/`egui` 0.38 uses
`egui-phosphor` 0.15 and `wgpu` 30. The direct Windows `wgpu` dependency enables
DX12 on the same major version used by `eframe`; a separate major can introduce
incompatible renderer and Windows types. Check both Windows architectures and
refresh the bundled notices when changing this set.

```powershell
cargo test --locked -p dutop-core
cargo test --locked --manifest-path crates/dutop-desktop/Cargo.toml --no-default-features
cargo run --locked --manifest-path crates/dutop-desktop/Cargo.toml
```

For a distributable native build:

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked --manifest-path crates/dutop-desktop/Cargo.toml --target-dir target --target aarch64-pc-windows-msvc
./scripts/windows_package.ps1 -Target aarch64-pc-windows-msvc
```

Use `x86_64-pc-windows-msvc` on x64. Packaging also requires Python 3.12+ and
the .NET SDK; the script installs pinned WiX 4.0.6 in `.wix`. These are build tools,
not application runtime dependencies. Each packaging run uses a new temporary staging directory.

Main-branch CI tests allocation, hard links, sparse files, junction exclusion,
tree navigation, worker replacement, preference persistence and GUI layout on
native Windows x64 and ARM64 runners. It runs Clippy but does not create installers
or upload artifacts. Ready Dependabot PRs run the same native tests to detect
dependency regressions before merge. Draft PRs execute no CI jobs; other ready
PRs run lint only.

During a release, the [Windows workflow](../.github/workflows/windows.yml) builds
the executable, creates MSI/ZIP packages and checks installation, the Desktop
shortcut target, window launch, normal exit and uninstall. The
[Release workflow](../.github/workflows/release.yml) verifies packages and checksums
before creating a release draft. See the [release guide](releasing.md#ci-by-stage).

Cargo downloads/build outputs are cached by toolchain, architecture and lockfiles.
Windows MSI checks run on native runners; the Docker builder only produces Linux
packages. Automated checks do not replace manual visual review. The tested ARM64
VM does not certify every display scale, GPU, accessibility tool or filesystem.

## Why the other downloads stay small

`dutop-core` contains filesystem/report code. `dutop-desktop` owns egui, wgpu and
the folder picker. The desktop has its own workspace and lockfile. The root `dutop` package remains
the default build and has no
dependency on the desktop crate. Homebrew and Debian packaging select only the
CLI. CI rejects GUI dependencies in all four existing CLI target graphs.
