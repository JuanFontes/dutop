---
layout: ../../layouts/Doc.astro
title: Build & contribute
description: Build the CLI or Windows app, run focused checks and contribute to dutop.
slug: building
section: Under the hood
---

## Build the macOS/Linux CLI

Install Rust and Cargo, clone the repository, then build with the committed lockfile:

```sh
git clone https://github.com/JuanFontes/dutop.git
cd dutop
cargo build --release --locked
./target/release/dutop --top 4 ~/Downloads
```

To install from that checkout, use `cargo install --locked --path .`.
Cargo normally installs into `~/.cargo/bin`; that directory must be in PATH.
The CLI requires Rust 1.89. The shared core and native adapters retain Rust 1.85.
Release builds use the pinned toolchain specified in the repository workflows.

The isolated macOS event adapter uses `objc2-core-services` and
`objc2-core-foundation` with only the required features enabled. Apple framework
bindings stay out of Linux and Windows packages. The adapter still supports Rust
1.85; its ownership and cancellation rules are documented in
[CONTRIBUTING.md](https://github.com/JuanFontes/dutop/blob/main/CONTRIBUTING.md#macos-event-adapter-contributions).

## Build the Windows desktop

Use native Windows with the MSVC C++ build tools, Windows SDK and Rust 1.100.0:

```powershell
cargo run --locked --manifest-path crates/dutop-desktop/Cargo.toml
```

The desktop owns its workspace and lockfile. It does not become a dependency of
the default CLI build. See the [Windows guide](../windows/#build-and-test).

## Optional Linux package builder

The first Docker build downloads the release compiler and musl target inside
the image. You do not need Rust on the host. This command exports a Linux
archive, a Debian package and checksums to `dist/docker`.

```sh
docker buildx build --platform linux/arm64 --target artifacts \
  --output type=local,dest=dist/docker .
```

Use `linux/amd64` for x86_64. Cross-platform builds may require emulation and take
longer. Windows MSI packages are built on native Windows runners, not in this Linux image.

## Focused development checks

Run formatting and the tests relevant to the files you change. A small documentation
change does not need the entire Rust suite. For code changes, the
[contributor guide](https://github.com/JuanFontes/dutop/blob/main/CONTRIBUTING.md)
maps the modules and checks; use `--locked` for builds and tests.

Draft PRs execute no application CI jobs. Ready Dependabot PRs run lint, minimum
Rust version checks and native tests; other ready PRs run lint. Main runs lint and
native tests. Release workflows create native packages. Website checks run only
for related changes; Dependabot website PRs also build and validate the pages.
Only main and release events deploy the site.

## Improve this website

The site lives in `website/`. With Node 24 and Python 3 available:

```sh
cd website
npm ci
npm run dev
```

Before submitting a site change, run `npm run format:check`, `npm run build`
and `npm run check`. Cache and Windows pages are generated from the public guides
in `documentation/`; edit those original guides instead of generated pages.

Open a focused pull request with the behavior, reason and relevant validation.
See [CONTRIBUTING.md](https://github.com/JuanFontes/dutop/blob/main/CONTRIBUTING.md)
and the [release guide](https://github.com/JuanFontes/dutop/blob/main/documentation/releasing.md).
