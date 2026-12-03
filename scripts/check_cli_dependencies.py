#!/usr/bin/env python3
"""Guard existing release binaries against desktop dependency leakage."""
import subprocess

FORBIDDEN = {'dutop-desktop', 'dutop-windows-fs', 'eframe', 'egui', 'egui-wgpu', 'wgpu', 'rfd', 'winit', 'egui-phosphor'}
for target in ('aarch64-apple-darwin', 'x86_64-apple-darwin', 'aarch64-unknown-linux-musl', 'x86_64-unknown-linux-musl'):
    tree = subprocess.check_output([
        'cargo', 'tree', '--locked', '--offline', '-p', 'dutop', '--target', target,
        '--edges', 'normal,build', '--prefix', 'none', '--format', '{p}',
    ], text=True)
    names = {line.split()[0] for line in tree.splitlines()}
    leaked = names & FORBIDDEN
    if leaked:
        raise SystemExit(f'{target}: desktop dependency leak: {sorted(leaked)}')
    print(f'{target}: CLI dependency graph contains no desktop libraries')
