#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Build the voicings asset package: the unsigned library archive the release ships beside the .clap.

    voicings_package.py <distdir>      writes <distdir>/<ASSET_PACKAGE_FILE>

The package is an Oscairn asset library (docs/models.md, "Packaging"; the same tree
tools/voicings-package.sh signs by hand): every .json file of ASSET_PACKAGE_FOLDER, checked with
voicing-check first, under Assets/<folder>/ with the plugin's license text under Licenses/. Its
library.json names this release's source (SOURCE_URL and the HEAD commit), which the import
requires to equal the manifest's. The import re-signs it with the publisher's key; nothing here
is signed. The archive is deterministic: the same files and commit give the same bytes.
"""
import hashlib
import json
import os
import subprocess
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from release_conf import REPO, conf

EPOCH = (1980, 1, 1, 0, 0, 0)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def sources(folder):
    names = sorted(n for n in os.listdir(os.path.join(REPO, folder)) if n.endswith('.json') and not n.startswith('.'))
    if not names:
        sys.exit(f'voicings_package.py: no .json files in {folder}')
    return names


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: voicings_package.py <distdir>')
    c = conf()
    folder = c['ASSET_PACKAGE_FOLDER']
    names = sources(folder)
    subprocess.run(['cargo', 'run', '--quiet', '--locked', '--release', '--bin', 'voicing-check', '--']
                   + [os.path.join(folder, n) for n in names], cwd=REPO, check=True)
    revision = subprocess.run(['git', '-C', REPO, 'rev-parse', 'HEAD'], capture_output=True, text=True, check=True).stdout.strip()
    data = {f'{folder}/{n}': open(os.path.join(REPO, folder, n), 'rb').read() for n in names}
    license_name = os.path.basename(c['ASSET_PACKAGE_LICENSE_FILE'])
    license_text = open(os.path.join(REPO, c['ASSET_PACKAGE_LICENSE_FILE']), 'rb').read()
    manifest = {
        'format': 'oscairn.library', 'version': 3, 'id': c['ASSET_PACKAGE_ID'], 'name': c['ASSET_PACKAGE_NAME'],
        'kind': 'asset', 'license': c.get('ASSET_PACKAGE_LICENSE') or c['LICENSE'],
        'source': {'url': c['SOURCE_URL'], 'revision': revision},
        'items': [], 'plugins': [],
        'assets': {'version': c['ASSET_PACKAGE_VERSION'],
                   'files': [{'path': p, 'sha256': sha256(b), 'size': len(b)} for p, b in data.items()]},
        'dependencies': {'assets': []},
        'files': {**{f'Assets/{p}': sha256(b) for p, b in data.items()}, f'Licenses/{license_name}': sha256(license_text)},
    }
    out = os.path.join(sys.argv[1], c['ASSET_PACKAGE_FILE'])
    os.makedirs(sys.argv[1], exist_ok=True)
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        entries = [('library.json', (json.dumps(manifest, indent=2) + '\n').encode())]
        entries += [(f'Assets/{p}', b) for p, b in data.items()] + [(f'Licenses/{license_name}', license_text)]
        for name, body in entries:
            info = zipfile.ZipInfo(name, EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            z.writestr(info, body)
    print(f'voicings_package.py: wrote {out} ({len(data)} models, {c["ASSET_PACKAGE_ID"]} {c["ASSET_PACKAGE_VERSION"]}, commit {revision[:12]})')


if __name__ == '__main__':
    main()
