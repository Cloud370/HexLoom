import hashlib
import json
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

from build_plugins import publish


class Publisher(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / 'plugins'
        self.out = Path(tmp.name) / 'published'
        self.root.mkdir()
        self.script = self.root / 'example.js'
        self.script.write_text('// @version 1.0.0\nthrow Error("never run")')

    def test_immutable_versions(self):
        publish(self.root, self.out)
        first = (self.out / 'index.json').read_bytes()
        self.script.touch()
        publish(self.root, self.out)
        self.assertEqual(first, (self.out / 'index.json').read_bytes())
        self.script.write_text('// @version 1.0.0\nchanged')
        with self.assertRaisesRegex(ValueError, 'bump'):
            publish(self.root, self.out)
        self.script.write_text('// @version 1.1.0')
        publish(self.root, self.out)
        self.script.unlink()
        publish(self.root, self.out)
        self.script.write_text('// @version 1.0.0')
        with self.assertRaisesRegex(ValueError, 'downgrade'):
            publish(self.root, self.out)

    def test_single_file_and_project(self):
        project = self.root / 'demo'
        project.mkdir()
        (project / 'theme.css').write_text('/* @name Theme */\n/* @version 1.0.2 */')
        publish(self.root, self.out)
        projects = json.loads((self.out / 'index.json').read_bytes())['plugins']
        self.assertEqual(projects[0]['name'], 'Theme')
        for item, name in zip(projects, ['demo/theme.css', 'example.js'], strict=True):
            path = self.out / item['file']
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), item['sha256'])
            with zipfile.ZipFile(path) as z:
                self.assertEqual(z.namelist(), [name])

    def test_bad_input(self):
        for text in ('', '// @version 01.0.0', '// @version ../outside'):
            self.script.write_text(text)
            with self.assertRaises(ValueError):
                publish(self.root, self.out)
        self.script.unlink()
        self.script.symlink_to(__file__)
        with self.assertRaises(ValueError):
            publish(self.root, self.out)

    def test_ed25519(self):
        key = subprocess.check_output(['openssl', 'genpkey', '-algorithm', 'Ed25519'])
        publish(self.root, self.out, key.decode())
        index = self.out / 'index.json'
        sig = self.out / 'signatures' / (hashlib.sha256(index.read_bytes()).hexdigest() + '.sig')
        pub = self.out / 'test.pub'
        subprocess.run(['openssl', 'pkey', '-pubout', '-out', pub], input=key, check=True)
        verify = ['openssl', 'pkeyutl', '-verify', '-rawin', '-pubin', '-inkey', pub,
                  '-sigfile', sig, '-in', index]
        subprocess.run(verify, check=True, stdout=subprocess.DEVNULL)
        index.write_bytes(b'{}')
        self.assertNotEqual(subprocess.call(verify, stdout=subprocess.DEVNULL), 0)


if __name__ == '__main__':
    unittest.main()
