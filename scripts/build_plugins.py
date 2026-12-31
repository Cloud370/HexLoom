"""Build an immutable, static HexLoom feed. Never import or run plugin code."""
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path

ENTRIES = ('preload.js', 'index.js', 'theme.css', 'style.css', 'index.css')
MAX_BYTES = 128 * 1024 * 1024
VERSION = re.compile(r'(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}')


def version(text):
    if not VERSION.fullmatch(text):
        raise ValueError(f'Expected @version X.Y.Z, got {text!r}')
    return tuple(map(int, text.split('.')))


def header(entry):
    attrs = {}
    with entry.open('rb') as f:
        text = f.read(4096).decode('utf-8-sig', 'replace')
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        if not line.startswith(('//', '/*')):
            break
        match = re.fullmatch(r'@(name|description|version|author)\s+(.+)', line[2:].removesuffix('*/').strip())
        if match:
            attrs[match[1]] = match[2][:200]
    return attrs


def archive(root, plugin):
    files = sorted(plugin.rglob('*')) if plugin.is_dir() else [plugin]
    output = io.BytesIO()
    total = 0
    seen = set()
    with zipfile.ZipFile(output, 'w') as z:
        for file in files:
            name = file.relative_to(root)
            if (file.is_symlink() or len(name.parts) > 24 or name.as_posix().lower() in seen
                    or any(re.search(r'[\\:*?"<>|\x00-\x1f]|[ .]$', part)
                           or re.match(r'(?i)^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$) *(\.|$)', part)
                           for part in name.parts)):
                raise ValueError(f'Unsafe path: {name}')
            seen.add(name.as_posix().lower())
            if file.is_dir():
                continue
            total += file.stat().st_size
            if total > MAX_BYTES or len(z.filelist) >= 2048:
                raise ValueError(f'Package too large: {plugin}')
            # Fixed timestamps and stored bytes give identical packages across runners.
            z.writestr(zipfile.ZipInfo(name.as_posix()), file.read_bytes())
    if output.tell() > MAX_BYTES:
        raise ValueError(f'Package too large: {plugin}')
    return output.getvalue()


def publish(root, out, key=None):
    if not root.is_dir() or root.is_symlink() or any(p.is_symlink() for p in out.rglob('*')):
        raise ValueError('Expected regular source and output directories')
    out.mkdir(exist_ok=True)
    packages = out / 'packages'
    plugins = []
    ids = {p.name.lower(): p.name for p in packages.glob('*')}
    for plugin in sorted(root.iterdir()):
        name = plugin.name
        if name.startswith(('.', '_')):
            continue
        if plugin.is_symlink():
            raise ValueError(f'Symlink: {name}')
        if plugin.is_dir():
            entry = next((plugin / e for e in ENTRIES if (plugin / e).is_file()), None)
            if not entry or entry.is_symlink():
                raise ValueError(f'No regular entry in {name}')
        elif plugin.suffix.lower() in ('.js', '.mjs', '.css'):
            entry = plugin
        else:
            continue
        if (not re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9_.-]{0,95}', name)
                or ids.setdefault(name.lower(), name) != name):
            raise ValueError(f'Invalid or conflicting ID: {name}')
        meta = header(entry)
        v = meta.get('version', '')
        current = version(v)
        dest = packages / name / f'{v}.zip'
        data = archive(root, plugin)
        if any(version(p.stem) > current for p in dest.parent.glob('*.zip')):
            raise ValueError(f'{name}: cannot downgrade to {v}')
        if dest.exists() and dest.read_bytes() != data:
            raise ValueError(f'{name}: bump @version after changing files')
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        plugins.append(dict(id=name, **meta, file=dest.relative_to(out).as_posix(),
                            sha256=hashlib.sha256(data).hexdigest()))
    index = out / 'index.json'
    data = (json.dumps(dict(schema=1, plugins=plugins), ensure_ascii=False, indent=2) + '\n').encode()
    if len(data) > 1024 * 1024 or len(plugins) > 512:
        raise ValueError('Index exceeds client limits')
    index.write_bytes(data)
    if key:
        signature = subprocess.check_output(
            ['openssl', 'pkeyutl', '-sign', '-rawin', '-inkey', '/dev/stdin', '-in', str(index)],
            input=key.encode())
        if len(signature) != 64:
            raise ValueError('Expected an Ed25519 key')
        sig = out / 'signatures' / (hashlib.sha256(data).hexdigest() + '.sig')
        sig.parent.mkdir(exist_ok=True)
        sig.write_bytes(signature)
    print(f'Published {len(plugins)} plugins')


if __name__ == '__main__':
    secret = os.environ.pop('HEXLOOM_REGISTRY_KEY', None)
    if os.getenv('GITHUB_REPOSITORY', '').lower() == 'cloud370/hexloom' and not secret:
        sys.exit('Missing official signing key')
    publish(Path(sys.argv[1]), Path(sys.argv[2]), secret)
