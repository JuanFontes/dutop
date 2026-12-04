# Bundled native-library notices

`musl-COPYRIGHT` is the unmodified musl 1.2.5 notice from:
https://git.musl-libc.org/cgit/musl/plain/COPYRIGHT?h=v1.2.5

The release compiler is Rust 1.100.0. Its musl target libraries use musl 1.2.5
with upstream security patches; see the pinned compiler's build scripts:
https://github.com/rust-lang/rust/blob/1.100.0/src/ci/docker/scripts/musl.sh
https://github.com/rust-lang/rust/blob/1.100.0/src/ci/docker/scripts/musl-toolchain.sh

The notice is copied into every Linux archive and Debian package. Crate notices
come from the locked dependency sources; Rust standard library attribution comes
from the release compiler distribution. Review these sources when upgrading the
compiler. The package builder deliberately rejects a different release compiler.

## Windows desktop

`windows/dutop.wxs` defines the per-user MSI. The standalone executable is built
with the static MSVC runtime. `scripts/windows_package.ps1` builds MSI/ZIP artifacts
and their checksums; `tests/windows_installer.ps1` checks install, startup and removal.

`windows/upstream-licenses/sources.json` records exact upstream revisions, source
URLs and SHA256 hashes for dependencies whose published crates omit root license
files. The package builder validates those revisions against `.cargo_vcs_info.json`.
The CC0 text for hexf comes from the SPDX license list; its upstream Cargo manifest
records the license declaration. Nested font licenses are also retained.
These notices are included only in desktop artifacts. When changing a desktop
dependency, update its notices deliberately; missing notices fail packaging.

The existing CLI archive/Debian/Homebrew artifact set remains independent.
The release workflow verifies Windows artifacts separately and appends their
checksums to the release bundle only after both native installer checks pass.
Main CI runs tests; installer generation and uploads occur only during releases.
