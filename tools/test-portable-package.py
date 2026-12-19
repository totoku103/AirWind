"""Exercise only files from a release ZIP, with isolated profile and unrelated cwd.

Does not install drivers, contact a TV, or capture the desktop. This verifies
portable packaging on this PC; it does not replace clean-Windows acceptance.
Usage: python tools/test-portable-package.py path/to/release.zip report-directory
"""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import zipfile

archive = Path(sys.argv[1]).resolve(strict=True)
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=True)
results = []
with tempfile.TemporaryDirectory(prefix="AirWind-portable-O'Brien-한글-") as temp:
    root = Path(temp)
    with zipfile.ZipFile(archive) as package:
        assert all(not Path(i.filename).is_absolute() and '..' not in Path(i.filename).parts for i in package.infolist())
        package.extractall(root)
    application = root / 'AirWind'
    exe = application / 'AirWind.exe'
    profile = root / 'profile'; profile.mkdir()
    unrelated = root / 'unrelated'; unrelated.mkdir()
    app_data = profile / 'AirWind'; app_data.mkdir()
    (app_data / 'preferences.json').write_text(json.dumps(dict(auto_scan=False, language='en')), encoding='utf-8')
    environment = dict(os.environ, LOCALAPPDATA=str(profile), PATH=str(Path(os.environ['SystemRoot'])/'System32'))
    environment.pop('AIRWIND_ROOT', None)

    def run(name, arguments, seconds=40):
        result = subprocess.run([str(exe), *arguments], cwd=unrelated, env=environment,
                                creationflags=subprocess.CREATE_NO_WINDOW, timeout=seconds)
        results.append(dict(check=name, exit=result.returncode))
        assert result.returncode == 0, results[-1]

    component_report = output / 'portable-components.json'
    run('component setup from extracted ZIP', ['--prepare-components', '--report', str(component_report)], 190)
    assert json.loads(component_report.read_text(encoding='utf-8'))['ok']
    capture_report = output / 'portable-synthetic-encoder.json'
    run('synthetic encoder, no desktop or TV', ['--capture-probe','--seconds','2','--report',str(capture_report)])
    assert json.loads(capture_report.read_text(encoding='utf-8'))['success']
    for language in ['ko', 'en']:
        snapshot = output / f'portable-{language}.png'
        run(f'{language} UI from unrelated working directory', ['--snapshot',str(snapshot),'--language',language])
        assert snapshot.stat().st_size > 1000
    assert not (app_data/'credentials.bin').exists(), 'test must not create TV pairing data'
    assert not (app_data/'display-session.json').exists(), 'test must not modify displays'
    files = [i.relative_to(application).as_posix() for i in application.rglob('*') if i.is_file()]
    assert len(files) == 15, 'read-only package gained unexpected files'

summary = dict(zip=archive.name, sha256=hashlib.sha256(archive.read_bytes()).hexdigest(),
               isolated_profile=True, unrelated_cwd=True, developer_tools_removed_from_path=True,
               tv_contact=False, desktop_capture=False, display_changes=False, checks=results)
(output/'portable-summary.json').write_text(json.dumps(summary, indent=2)+'\n', encoding='utf-8')
print(json.dumps(summary, indent=2))
