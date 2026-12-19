"""Inspect a release ZIP without executing it; output hashes and limited secret checks."""
from pathlib import Path
import hashlib
import json
import re
import struct
import sys
import zipfile

archive = Path(sys.argv[1]).resolve(strict=True)
expected = {
    'AirWind/' + name
    for name in Path(__file__).with_name('package-files.txt').read_text(encoding='utf-8').splitlines()
}
patterns = {
    'private-key': rb'-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----',
    'github-token': rb'\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{40,})\b',
    'aws-access-id': rb'\bAKIA[0-9A-Z]{16}\b',
}
with zipfile.ZipFile(archive) as package:
    entries = package.infolist()
    names = [entry.orig_filename for entry in entries]
    if any(entry.orig_filename != entry.filename for entry in entries):
        raise ValueError('Non-canonical ZIP path')
    if len(entries) != len(set(names)):
        raise ValueError('Duplicate ZIP entries')
    for entry in entries:
        if entry.is_dir() and (entry.file_size or not any(name.startswith(entry.filename) for name in expected)):
            raise ValueError(f'Unexpected ZIP directory: {entry.filename}')
    files = [item.filename for item in entries if not item.is_dir()]
    forbidden = sorted(set(files) - expected)
    missing = sorted(expected - set(files))
    if forbidden or missing:
        raise ValueError(f'ZIP allowlist mismatch: extra={forbidden}, missing={missing}')
    matches = [dict(file=name, pattern=kind) for name in files for kind, expression in patterns.items()
               if re.search(expression, package.read(name))]
    manifest = json.loads(package.read('AirWind/AIRWIND-PACKAGE.json').decode('utf-8-sig'))
    executable = package.read('AirWind/AirWind.exe')
    pe = struct.unpack_from('<I', executable, 0x3c)[0]
    flags = struct.unpack_from('<H', executable, pe + 24 + 70)[0]
    assert not forbidden and not matches, 'Unexpected files or possible secrets; inspect locally'
    assert struct.unpack_from('<H', executable, pe + 4)[0] == 0x8664
    assert flags & 0x40 and flags & 0x100, 'Missing ASLR or DEP'
    assert manifest['ffmpegBundled'] is False
    readme = package.read('AirWind/README.txt').decode('utf-8-sig')
    assert 'support@therene.co.kr' in readme and manifest['version'] in readme
    assert 'ffmpeg-9.0.2-3256173f3f8b' in readme
    raw_notices = package.read('AirWind/THIRD_PARTY_NOTICES.txt')
    assert raw_notices and raw_notices in executable, 'Embedded and packaged notices differ'
    notices = raw_notices.decode('utf-8-sig')
    assert 'AirWind uses self_cell under the Apache-2.0 option.' in notices
result = dict(zip=archive.name, sha256=hashlib.sha256(archive.read_bytes()).hexdigest(),
              bytes=archive.stat().st_size, file_count=len(files), manifest=manifest,
              forbidden_files=forbidden, limited_secret_matches=matches,
              aslr=True, dep=True, cfg=bool(flags & 0x4000))
print(json.dumps(result, indent=2))
