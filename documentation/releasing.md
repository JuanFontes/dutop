# Releasing dutop

Release executables do not require Rust or Python. Rust 1.100.0 builds the
packages; Python 3.12+ is used only for packaging and terminal checks. The CLI
requires Rust 1.89; the shared core and native adapters retain Rust 1.85. The
desktop requires Rust 1.100.0.

## CI by stage

| Stage | Jobs | Distribution artifacts |
| --- | --- | --- |
| Draft pull request | None; jobs are skipped before allocating a runner | None |
| Ready Dependabot pull request | Lint, minimum Rust version and native tests | None |
| Other ready pull request | Formatting, Clippy and CLI dependency isolation | None |
| Push to `main` | Lint, minimum Rust version and native tests | None |
| Release | Native package builds, install checks and release assembly | Archives, Debian packages, MSI/ZIP and checksums |

[CI](../.github/workflows/ci.yml) handles `opened`, `synchronize`, `reopened`,
`ready_for_review` and `converted_to_draft`. Returning a PR to draft cancels an
older run for that PR. GitHub can retain a workflow record with skipped jobs;
no draft job executes. Pushes to `main` and ready Dependabot PRs run the native test matrix.
Dependabot PRs are identified by their author, so maintainer-triggered runs keep
the same checks. The Dependabot update service runs separately to check
dependencies and open PRs; merging an update runs the usual main-branch checks.
Each main commit has its own concurrency group, so consecutive merges retain
their checks. New PR runs still replace outdated runs for the same PR.

The reusable [Windows workflow](../.github/workflows/windows.yml) runs tests on
main and ready Dependabot PRs, and packaging only when called by [release packages](../.github/workflows/packages.yml).
It has no independent dispatch trigger. Tests may compile local binaries, but
main creates no distribution packages and uploads no artifacts.

The [website workflow](../.github/workflows/pages.yml) is separate and path-filtered:
changes to website sources, public guide/image inputs, `Cargo.toml` or the Pages
workflow trigger it. Ready PRs check formatting; Dependabot PRs also build and
validate the pages. PRs never upload Pages artifacts or deploy. Matching pushes
to main and manual dispatches on main build and deploy the site. A published
release dispatches this same workflow on main, so the deployment uses a branch
reference instead of a tag. The `github-pages` environment should allow main;
release tags do not need deployment permission. This avoids the
[Pages deployment issue](https://github.com/actions/deploy-pages/issues/383)
where a successful tag deployment can leave an older site visible for the same
commit. Its temporary artifact contains only website files, never native
application packages. Download links use the latest published stable version.

## Native targets and artifacts

| Platform | Target | Native runner | Release packages |
| --- | --- | --- | --- |
| macOS ARM64 | `aarch64-apple-darwin` | `macos-15` | `.tar.gz` |
| macOS Intel | `x86_64-apple-darwin` | `macos-15-intel` | `.tar.gz` |
| Linux ARM64 | `aarch64-unknown-linux-musl` | `ubuntu-24.04-arm` | `.tar.gz`, `arm64.deb` |
| Linux AMD64 | `x86_64-unknown-linux-musl` | `ubuntu-24.04` | `.tar.gz`, `amd64.deb` |
| Windows ARM64 | `aarch64-pc-windows-msvc` | `windows-11-arm` | `.msi`, portable `.zip` |
| Windows x64 | `x86_64-pc-windows-msvc` | `windows-2025` | `.msi`, portable `.zip` |

macOS binaries target macOS 13+; native tests run on macOS 15. Linux binaries use
static musl linking, avoiding a host glibc dependency. Filesystem and kernel
compatibility still matter. Windows uses the static MSVC runtime; its per-user
installers are currently unsigned. See [Windows](windows.md) for compatibility
and desktop limits.

The desktop owns its workspace and lockfile. Its GUI dependencies do not enter
CLI archives, Debian packages or Homebrew downloads.

## Publish a version

1. Update the root, core and desktop versions together, refresh both lockfiles,
   and update [release notes](release-notes.md) and install examples.
2. Open a PR. Drafts execute no checks; mark ready to run lint. Run focused local
   tests appropriate to the change and inspect visible UI changes on Windows.
3. Merge the reviewed PR. Wait for the exact main commit's lint and native tests
   to pass. Main does not generate packages to reuse for a release.
4. Create a version tag at that successful commit, for example `v0.4.0`.
   Do not move a published tag or overwrite existing release assets.
5. Dispatch **Release** at that tag, with the same tag as input. The workflow
   requires matching root/core/desktop versions, a commit on main and successful
   push/main CI for that exact commit. It does not rerun the application test matrix.
6. Release jobs build all six targets, smoke-test archives and installers, and
   verify Homebrew install/test/uninstall for the four Unix targets. Windows
   checks MSI installation, shortcut target, window launch/exit and removal;
   Linux checks Debian installation/removal. These checks run on disposable runners.
7. The workflow verifies checksums and uploads `release-bundle-<tag>` with ten
   native packages, `SHA256SUMS` and `dutop.rb`. It has read-only repository
   permissions and does not create a GitHub release.
8. Download that bundle from the successful Release run, verify its checksums,
   and create a draft with `gh` authenticated as the publishing maintainer.
   Check the account with `gh api user --jq .login`. For example:

   ```sh
   gh run download RUN_ID --name release-bundle-v0.4.0 --dir release
   gh release create v0.4.0 release/* --verify-tag --draft \
     --title "dutop v0.4.0" --notes-file documentation/release-notes.md
   ```

   Use `--prerelease` for a prerelease tag. Inspect the draft assets and author,
   then publish it with `gh release edit v0.4.0 --draft=false`. The release event
   refreshes the website's stable download links.
9. Update `Formula/dutop.rb` in `JuanFontes/homebrew-tap` from the verified release
   formula. Check its diff and run `brew style` and `brew test dutop` after installing
   the new version. Confirm `dutop --version` and check `type -a dutop` for a manual
   installation that may shadow Homebrew.

The [Release workflow](../.github/workflows/release.yml) is the only automated
entry point for distribution artifacts. Download them from the completed release,
not from PR/main CI. The formula installs native archives, not Homebrew bottles.

## Local packaging

On a matching native host, build with Rust 1.100.0, then:

```sh
python3 scripts/package.py build \
  --target aarch64-apple-darwin \
  --binary target/aarch64-apple-darwin/release/dutop
```

Use `MACOSX_DEPLOYMENT_TARGET=13.0` for macOS builds. Linux needs `dpkg-deb`,
`musl-tools` and the corresponding Rust musl target. Package generation checks
versions and includes dependency and Rust-standard-library notices. See
[Windows packaging](windows.md#build-and-test) for the native MSI toolchain.

To validate downloaded Unix artifacts and generate a formula:

```sh
python3 scripts/prepare_tap.py --artifacts artifacts --version 0.4.0 > dutop.rb
```

`--bundle DIRECTORY` also creates a new release directory. `--local` generates
local file URLs for disposable package checks; never publish that formula.
`windows_package.py bundle` verifies both Windows architectures and appends their
packages and checksums to an existing release bundle.

## Optional Docker build

Docker produces Linux packages; it is not needed to run dutop. No daemon, Compose
service or Docker socket mount is required by the installed application.

```sh
docker build --target artifacts --output type=local,dest=dist/linux-arm64 \
  --platform linux/arm64 .
docker build --target artifacts --output type=local,dest=dist/linux-amd64 \
  --platform linux/amd64 .
```

The Dockerfile pins the base image by digest and installs Rust 1.100.0 with
the selected musl target. Keep `RUSTUP_TOOLCHAIN` aligned with the release
workflow and the compiler check in `scripts/package.py`. The first build needs
network access to download that toolchain. Cargo.lock pins Rust dependencies. OS
build tools still follow their upstream repositories, so this is not a claim of
bit-for-bit reproducibility. Builds and filesystem checks run unprivileged.
Emulation does not replace native platform tests. Docker cannot produce macOS
packages or validate Windows installers; those use native runners. The Linux
build context excludes desktop sources and Windows installer material.
