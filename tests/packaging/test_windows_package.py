import hashlib
from pathlib import Path
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
from windows_package import TARGETS, archive, bundle


class WindowsPackagingTests(unittest.TestCase):
    def fixture(self, root):
        for target in TARGETS:
            folder = root / target
            folder.mkdir()
            lines = []
            for ext in ('msi', 'zip'):
                name = f'dutop-desktop-0.2.0-{target}.{ext}'
                path = folder / name
                path.write_bytes(name.encode())
                lines.append(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}')
            (folder / 'SHA256SUMS').write_text('\n'.join(lines) + '\n')

    def test_bundle_checks_both_architectures_and_preserves_cli_checksums(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'input'
            source.mkdir()
            self.fixture(source)
            dest = root / 'release'
            dest.mkdir()
            (dest / 'SHA256SUMS').write_text('existing-cli-checksum\n')
            bundle(source, '0.2.0', dest)
            self.assertEqual(len(list(dest.glob('*.msi'))), 2)
            self.assertEqual(len(list(dest.glob('*.zip'))), 2)
            self.assertTrue((dest / 'SHA256SUMS').read_text().startswith('existing-cli-checksum\n'))

    def test_modified_missing_or_unlisted_artifacts_fail_closed(self):
        for mode in ('modified', 'missing', 'unlisted'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                source = root / 'input'
                source.mkdir()
                self.fixture(source)
                artifact = next(source.rglob('*.msi'))
                if mode == 'modified':
                    artifact.write_bytes(b'modified')
                elif mode == 'missing':
                    artifact.unlink()
                else:
                    (source / 'unexpected.msi').write_bytes(b'extra')
                with self.assertRaises(ValueError):
                    bundle(source, '0.2.0', root / 'output')
                self.assertFalse((root / 'output').exists())

    def test_portable_zip_contains_executable_and_notices_only(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = root / 'stage'
            stage.mkdir()
            expected = {'dutop-desktop.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.txt', 'README.txt'}
            for name in expected:
                (stage / name).write_bytes(name.encode())
            path = root / 'portable.zip'
            archive(stage, path)
            with zipfile.ZipFile(path) as zipped:
                self.assertEqual(set(zipped.namelist()), expected)
