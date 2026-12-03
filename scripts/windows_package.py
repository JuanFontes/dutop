#!/usr/bin/env python3
"""Stage native Windows binaries/notices and verify release bundles."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import tomllib
import zipfile
from package import ROOT, notices

TARGETS = ('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')


def stage(binary, target, destination):
    if target not in TARGETS:
        raise ValueError('unsupported Windows target')
    destination.mkdir(parents=True, exist_ok=False)
    shutil.copy2(binary, destination / 'dutop-desktop.exe')
    shutil.copy2(ROOT / 'LICENSE', destination / 'LICENSE')
    notices(destination / 'licenses', target, 'dutop-desktop')
    with (destination / 'THIRD-PARTY-NOTICES.txt').open('w', encoding='utf-8') as output:
        for path in sorted((destination / 'licenses').rglob('*')):
            if path.is_file():
                output.write(f'\n\n===== {path.relative_to(destination)} =====\n\n')
                output.write(path.read_text(encoding='utf-8', errors='replace'))
    license_text = (ROOT / 'LICENSE').read_text()
    escaped = license_text.replace('\\', '\\\\').replace('{', '\\{').replace('}', '\\}').replace('\n', '\\par\n')
    (destination / 'LICENSE.rtf').write_text(r'{\rtf1\ansi\deff0 ' + escaped + '}', encoding='ascii')
    (destination / 'README.txt').write_text(
        'dutop Desktop for Windows\n\n'
        'Run dutop-desktop.exe, choose a root folder, and expand folders by size.\n'
        'Select a folder to see its immediate files. Top accepts 1-99.\n'
        'Rescan refreshes the observation; Cancel preserves the previous one.\n'
        'Hidden entries included. Junction/reparse targets excluded.\n'
        'Snapshots stay in memory; saved root paths are stored under LOCALAPPDATA.\n'
        'No telemetry, file deletion, or background daemon.\n\n'
        'This build is unsigned. Verify SHA256SUMS and download only from the project.\n'
        'https://github.com/JuanFontes/dutop\n', encoding='utf-8')


def archive(stage_dir, output):
    with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED) as package:
        for name in ('dutop-desktop.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.txt', 'README.txt'):
            package.write(stage_dir / name, arcname=name)


def bundle(artifacts, version, destination):
    """Fail closed on missing, duplicate, unlisted or modified Windows assets."""
    expected = {f'dutop-desktop-{version}-{target}.{ext}' for target in TARGETS for ext in ('zip', 'msi')}
    found = {}
    for manifest in artifacts.rglob('SHA256SUMS'):
        for line in manifest.read_text().splitlines():
            match = re.fullmatch(r'([0-9a-f]{64})  ([^/\\\s]+)', line)
            if not match:
                raise ValueError('invalid Windows checksum manifest')
            digest, name = match.groups()
            path = manifest.parent / name
            if name not in expected or name in found or path.is_symlink() or not path.is_file():
                raise ValueError('unexpected, duplicate or missing Windows artifact')
            if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
                raise ValueError('Windows checksum mismatch')
            found[name] = path
    if set(found) != expected:
        raise ValueError('Windows release needs x64 and ARM64 ZIP and MSI files')
    actual = {p.resolve() for p in artifacts.rglob('*') if p.suffix in ('.zip', '.msi')}
    if actual != {p.resolve() for p in found.values()}:
        raise ValueError('unlisted Windows artifact')
    destination.mkdir(parents=True, exist_ok=True)
    for name, path in found.items():
        shutil.copy2(path, destination / name)
    with (destination / 'SHA256SUMS').open('a', encoding='utf-8') as manifest:
        for name, path in sorted(found.items()):
            manifest.write(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    s = sub.add_parser('stage')
    s.add_argument('--binary', type=Path, required=True)
    s.add_argument('--target', choices=TARGETS, required=True)
    s.add_argument('--output', type=Path, required=True)
    z = sub.add_parser('zip')
    z.add_argument('--stage', type=Path, required=True)
    z.add_argument('--output', type=Path, required=True)
    b = sub.add_parser('bundle')
    b.add_argument('--artifacts', type=Path, required=True)
    b.add_argument('--version', required=True)
    b.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.command == 'stage':
        desktop = tomllib.loads((ROOT / 'crates/dutop-desktop/Cargo.toml').read_text())['package']['version']
        cli = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
        if desktop != cli:
            raise ValueError('desktop and release versions must match')
        stage(args.binary, args.target, args.output)
    elif args.command == 'zip':
        archive(args.stage, args.output)
    else:
        bundle(args.artifacts, args.version, args.output)
