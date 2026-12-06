#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Self-check of oscairn-release.json against plugin-release.schema.json's rules.

    selfcheck.py <distdir> [manifest.json]    manifest: <distdir>/oscairn-release.json

The checks packages-side import-release.py runs that need no third-party library:
required fields, no unknown fields, the constants, enums, patterns and array
bounds (retranscribed from oscairn/packages schemas/plugin-release.schema.json at
PR #18 head), the schema's rule that a macOS build is a Mach-O file and not a zip,
and that every builds/licenseFiles sha256 and size match the actual files in <distdir>.
With ASSET_PACKAGE_FILE in release.conf it also checks the voicings package (check_asset_package):
the manifest's `assetPackage` and `dependencies.assets` agree with release.conf and the file, the
archive is a well-formed asset library of this release's source holding exactly Voicings/*.json
as the repository has them, every model passes voicing-check, and the version is one the plugin accepts.

Known deviation: the schema requires source.tag == "v" + package.version, but every
plugin repo tags oscairn-vX.Y.Z (upstream v* tags exist in forks), so TAG_PATTERN
below keeps the real tag name. Change it once the schema adopts oscairn-vX.Y.Z.
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unicodedata
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from release_conf import REPO, conf, sha256

ID = r'^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)+$'
SEMVER = r'^[0-9]+\.[0-9]+\.[0-9]+$'
TAG_PATTERN = r'^' + re.escape(conf()['TAG_PREFIX']) + r'v[0-9]+\.[0-9]+\.[0-9]+$'

# name -> (required, {property: (pattern | None, maxlen | None)})
OBJECTS = {
    '': (['format', 'version', 'package', 'plugins', 'builds', 'source', 'license',
          'licenseFiles', 'clap', 'oscairnClap'],
         {'format': ('^oscairn\\.plugin-release$', None), 'version': (None, None),
          'package': (None, None), 'plugins': (None, None), 'builds': (None, None),
          'source': (None, None), 'dependencies': (None, None), 'assetPackage': (None, None),
          'license': (r'^[A-Za-z0-9.+() -]{1,256}$', None),
          'licenseFiles': (None, None),
          'clap': (SEMVER, None), 'oscairnClap': (r'^[0-9a-f]{7,40}$', None)}),
    'package': (['id', 'version', 'name', 'summary'],
                {'id': (ID, 128), 'version': (SEMVER, 32),
                 'name': (r'^.', 128), 'summary': (r'^.', 500)}),
    'plugins': (['format', 'id', 'version', 'name', 'kind'],
                {'format': ('^clap$', None), 'id': (ID, 128),
                 'version': (r'^[0-9][A-Za-z0-9.+_-]{0,63}$', None),
                 'name': (r'^.', 128), 'kind': ('^synth$|^effect$|^note-effect$', None),
                 'opensStateFrom': (r'^[0-9]{1,9}(\.[0-9]{1,9}){0,3}$', None),
                 'soundChanges': (r'^.', 1000)}),
    'builds': (['platform', 'file', 'sha256', 'size'],
               {'platform': ('^linux-arm64$|^linux-x86_64$|^macos-arm64$|^macos-x86_64$|^windows-x86_64$', None),
                'file': (r'^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$', None),
                'sha256': (r'^[0-9a-f]{64}$', None), 'size': (None, None)}),
    'source': (['url', 'revision', 'tag'],
               {'url': (r'^https://github\.com/oscairn/[A-Za-z0-9._-]+$', None),
                'revision': (r'^[0-9a-f]{40}$', None), 'tag': (TAG_PATTERN, None)}),
    'licenseFiles': (['file', 'sha256'],
                     {'file': (r'^licenses/[A-Za-z0-9][A-Za-z0-9._-]{0,127}$', None),
                      'sha256': (r'^[0-9a-f]{64}$', None)}),
}
ARRAY_BOUNDS = {'plugins': (1, 64), 'builds': (1, 8), 'licenseFiles': (1, 64), 'assets': (0, 64)}
# element schema name for array fields
ARRAY_ITEMS = {'plugins': 'plugins', 'builds': 'builds', 'licenseFiles': 'licenseFiles', 'assets': 'assets'}
# object fields of the top object, and their schema names
NESTED = {'package': 'package', 'source': 'source', 'dependencies': 'dependencies', 'assetPackage': 'assetPackage'}
OBJECTS['dependencies'] = ([], {'assets': (None, None)})
OBJECTS['assets'] = (['id', 'version'], {'id': (ID, 128), 'version': (r'^[0-9][A-Za-z0-9.+_-]{0,63}$', None)})
# The packages repo's `assetPackage` (a proposal, oscairn/packages: same-run asset package): a library
# archive shipped as a release file that the import publishes with the plugin.
OBJECTS['assetPackage'] = (['id', 'version', 'file', 'sha256', 'size'],
                           {'id': (ID, 128), 'version': (r'^[0-9][A-Za-z0-9.+_-]{0,63}$', None),
                            'file': (r'^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$', None), 'sha256': (r'^[0-9a-f]{64}$', None),
                            'size': (None, None), 'license': (r'^[A-Za-z0-9.+() -]{1,256}$', None)})
CONSTS = {'': {'format': 'oscairn.plugin-release', 'version': 1}}


def check_value(name, key, value, pattern, maxlen, path, bad):
    if key in CONSTS.get(name, {}):
        if value != CONSTS[name][key]:
            bad(f'{path}: {value!r} != {CONSTS[name][key]!r}')
        return
    if key == 'size':
        if not isinstance(value, int) or isinstance(value, bool) or not 1 <= value <= 1992294400:
            bad(f'{path}: {value!r} is not an integer in [1, 1992294400]')
        return
    if not isinstance(value, str):
        bad(f'{path}: {value!r} is not a string')
        return
    if maxlen is not None and len(value) > maxlen:
        bad(f'{path}: longer than {maxlen} characters')
    if pattern and not re.match(pattern, value):
        bad(f'{path}: {value!r} does not match {pattern}')


def check_object(name, value, path, bad):
    required, props = OBJECTS[name]
    if not isinstance(value, dict):
        return bad(f'{path}: {value!r} is not an object')
    for key in required:
        if key not in value:
            bad(f'{path}: missing required {key!r}')
    for key, v in value.items():
        if key not in props:
            bad(f'{path}: unknown field {key!r}')
            continue
        if key in ARRAY_ITEMS:
            lo, hi = ARRAY_BOUNDS[ARRAY_ITEMS[key]]
            if not isinstance(v, list):
                bad(f'{path}: {key} is not an array')
                continue
            if not lo <= len(v) <= hi:
                bad(f'{path}: {key} has {len(v)} items, outside [{lo}, {hi}]')
            for i, e in enumerate(v):
                check_object(ARRAY_ITEMS[key], e, f'{path}.{key}[{i}]', bad)
        elif key in NESTED:
            check_object(NESTED[key], v, f'{path}.{key}', bad)
        else:
            pattern, maxlen = props[key]
            check_value(name, key, v, pattern, maxlen, f'{path}.{key}', bad)


MACHO_MAGICS = (b'\xcf\xfa\xed\xfe', b'\xfe\xed\xfa\xcf',  # arm64 / x86_64 thin
                b'\xce\xfa\xed\xfe', b'\xfe\xed\xfa\xce',  # 32-bit
                b'\xca\xfe\xba\xbe', b'\xca\xfe\xb1\xbf')  # fat


def is_macho(path):
    with open(path, 'rb') as f:
        return f.read(4) in MACHO_MAGICS


# ELF e_machine (little-endian) of a Linux build, by platform suffix.
ELF_MACHINES = {'linux-arm64': 183, 'linux-x86_64': 62}


def elf_machine(path):
    with open(path, 'rb') as f:
        head = f.read(20)
    if head[:4] != b'\x7fELF' or head[4] != 2 or head[5] != 1:  # 64-bit, little-endian
        return None
    return int.from_bytes(head[18:20], 'little')


def check_files(dist, manifest, bad):
    for row in manifest.get('builds', []):
        path = os.path.join(dist, row['file'])
        if not os.path.isfile(path):
            bad(f"builds: {row['file']} not in {dist}")
            continue
        if row['platform'].startswith('macos-') and not is_macho(path):
            bad(f"builds: {row['file']}: a macOS build must be a Mach-O file, not a zip or archive")
        if row['platform'] in ELF_MACHINES and elf_machine(path) != ELF_MACHINES[row['platform']]:
            bad(f"builds: {row['file']}: a {row['platform']} build must be a 64-bit little-endian ELF "
                f"of machine {ELF_MACHINES[row['platform']]}")
        if sha256(path) != row['sha256']:
            bad(f"builds: {row['file']}: sha256 mismatch")
        if os.path.getsize(path) != row['size']:
            bad(f"builds: {row['file']}: size mismatch")
    for row in manifest.get('licenseFiles', []):
        path = os.path.join(dist, row['file'])
        if not os.path.isfile(path):
            bad(f"licenseFiles: {row['file']} not in {dist}")
        elif sha256(path) != row['sha256']:
            bad(f"licenseFiles: {row['file']}: sha256 mismatch")


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def check_asset_package(dist, manifest, bad):
    """The voicings package against release.conf, the manifest and the repository's Voicings/."""
    c = conf()
    row, needs = manifest.get('assetPackage'), manifest.get('dependencies', {}).get('assets', [])
    if not c.get('ASSET_PACKAGE_FILE'):
        if row is not None:
            bad('assetPackage: the manifest has one, release.conf has no ASSET_PACKAGE_FILE')
        return
    if row is None:
        return bad('assetPackage: release.conf has ASSET_PACKAGE_FILE and the manifest has no assetPackage')
    want = {'id': c['ASSET_PACKAGE_ID'], 'version': c['ASSET_PACKAGE_VERSION'], 'file': c['ASSET_PACKAGE_FILE']}
    for key, value in want.items():
        if row.get(key) != value:
            bad(f"assetPackage: {key} is {row.get(key)!r}, release.conf says {value!r}")
    if {'id': want['id'], 'version': want['version']} not in needs:
        bad(f"dependencies.assets does not name {want['id']} {want['version']}: installing the plugin must pull it")
    if row.get('license', manifest.get('license')) != (c.get('ASSET_PACKAGE_LICENSE') or c['LICENSE']):
        bad('assetPackage: license is not release.conf\'s')
    path = os.path.join(dist, want['file'])
    if not os.path.isfile(path):
        return bad(f"assetPackage: {want['file']} not in {dist}")
    if sha256(path) != row.get('sha256') or os.path.getsize(path) != row.get('size'):
        bad(f"assetPackage: {want['file']}: sha256 or size mismatch")
    # The plugin asks for the library at a least version (VOICING_LIBRARIES in src/clap.rs): ours must be it or newer.
    asks = re.search(r'\(c"' + re.escape(want['id']) + r'", c"([0-9.]*)"\)', open(os.path.join(REPO, 'src', 'clap.rs'), encoding='utf-8').read())
    if not asks:
        bad(f"assetPackage: src/clap.rs does not ask for {want['id']}")
    elif asks.group(1) and dotted(asks.group(1)) > dotted(want['version']):
        bad(f"assetPackage: the plugin asks for {want['id']} {asks.group(1)} or later, this is {want['version']}")
    try:
        z = zipfile.ZipFile(path)
    except zipfile.BadZipFile as e:
        return bad(f"assetPackage: {want['file']} is not an archive: {e}")
    with z:
        names = z.namelist()
        if len(names) != len(set(names)) or len({n.lower() for n in names}) != len(names):
            bad('assetPackage: an entry twice, or two differing only in case')
        for n in names:
            if n.startswith('/') or '..' in n.split('/') or '\\' in n or n.rsplit('/', 1)[-1].startswith('.'):
                bad(f'assetPackage: unsafe entry name {n!r}')
        if 'library.json' not in names:
            return bad('assetPackage: no library.json')
        lib = json.loads(z.read('library.json'))
        source = manifest.get('source', {})
        for key, value in (('format', 'oscairn.library'), ('version', 3), ('kind', 'asset'), ('id', want['id']), ('items', []), ('plugins', []),
                           ('license', row.get('license', manifest.get('license'))), ('source', {'url': source.get('url'), 'revision': source.get('revision')})):
            if lib.get(key) != value:
                bad(f"assetPackage: library.json's {key} is {lib.get(key)!r}, not {value!r}")
        if (lib.get('assets') or {}).get('version') != want['version']:
            bad(f"assetPackage: library.json's assets.version is not {want['version']}")
        data = {n: z.read(n) for n in names if n not in ('library.json', 'library.sig')}
        if lib.get('files') != {n: sha256_bytes(b) for n, b in data.items()}:
            bad("assetPackage: library.json's files are not the archive's entries")
        folder = c['ASSET_PACKAGE_FOLDER']
        listed = {f['path']: (f['sha256'], f['size']) for f in (lib.get('assets') or {}).get('files', [])}
        models = {n[len('Assets/'):]: b for n, b in data.items() if n.startswith('Assets/')}
        if listed != {p: (sha256_bytes(b), len(b)) for p, b in models.items()}:
            bad("assetPackage: assets.files are not the archive's Assets/ entries")
        if not all(re.fullmatch(re.escape(folder) + r'/[^/]+\.json', p) for p in models) or not models:
            bad(f'assetPackage: Assets/ holds something other than {folder}/*.json, or nothing')
        if not any(n.startswith('Licenses/') for n in data):
            bad('assetPackage: no license text under Licenses/')
        extra = set(data) - {f'Assets/{p}' for p in models} - {n for n in data if n.startswith('Licenses/')}
        if extra:
            bad(f'assetPackage: unexpected entries {sorted(extra)}')
        # What ships is the repository's models, and each passes the organ's own reader.
        repo = {f'{folder}/{n}': open(os.path.join(REPO, folder, n), 'rb').read()
                for n in sorted(os.listdir(os.path.join(REPO, folder))) if n.endswith('.json') and not n.startswith('.')}
        if models != repo:
            bad(f'assetPackage: the archive\'s models are not {folder}/*.json of this commit')
        with tempfile.TemporaryDirectory() as temp:
            files = []
            for p, b in models.items():
                files.append(os.path.join(temp, os.path.basename(p)))
                with open(files[-1], 'wb') as f:
                    f.write(b)
            check = subprocess.run(['cargo', 'run', '--quiet', '--locked', '--release', '--bin', 'voicing-check', '--'] + files,
                                   cwd=REPO, capture_output=True, text=True)
            if check.returncode != 0:
                bad('assetPackage: voicing-check refuses a model in the archive: ' + check.stderr.strip())


def dotted(v):
    return tuple(int(x) for x in v.split('.'))


def check_claims(manifest, bad):
    """import-release.py's claim_problems: the claim not newer than the version, soundChanges only with it,
    at most 1,000 bytes of plain text (no control, format, separator... character but a space)."""
    for p in manifest.get('plugins', []):
        opens, changes = p.get('opensStateFrom'), p.get('soundChanges')
        if opens is None and changes is None:
            continue
        if opens is None:
            bad(f"plugins: {p['id']} says soundChanges without opensStateFrom")
            continue
        v = p.get('version', '')
        if not re.fullmatch(r'[0-9]{1,9}(\.[0-9]{1,9}){0,3}', v) or not re.fullmatch(r'[0-9]{1,9}(\.[0-9]{1,9}){0,3}', opens):
            bad(f'plugins: {p["id"]}: opensStateFrom and version must be dotted numbers: {opens!r}, {v!r}')
        elif dotted(opens) > dotted(v):
            bad(f'plugins: {p["id"]}: opensStateFrom {opens} is newer than its version {v}')
        if changes is not None:
            if not isinstance(changes, str) or not changes.strip() or len(changes.encode('utf-8', 'replace')) > 1000:
                bad(f'plugins: {p["id"]}: soundChanges is empty or over 1000 bytes')
            elif any(c != ' ' and unicodedata.category(c)[0] in 'CZ' for c in changes):
                bad(f'plugins: {p["id"]}: soundChanges has a character other than printable text and plain spaces')


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit('usage: selfcheck.py <distdir> [manifest.json]')
    dist = sys.argv[1]
    path = sys.argv[2] if len(sys.argv) == 3 else os.path.join(dist, 'oscairn-release.json')
    with open(path, encoding='utf-8') as f:
        manifest = json.load(f)
    problems = []
    check_object('', manifest, 'manifest', problems.append)
    check_claims(manifest, problems.append)
    check_files(dist, manifest, problems.append)
    check_asset_package(dist, manifest, problems.append)
    if problems:
        for p in problems:
            print(f'selfcheck: {p}', file=sys.stderr)
        sys.exit(1)
    print(f'selfcheck: {path} passes')


if __name__ == '__main__':
    main()
