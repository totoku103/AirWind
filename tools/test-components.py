"""Release smoke checks in an isolated profile; never alters the user's cache.

Usage: python tools/test-components.py path/to/AirWind.exe output-directory
Downloads the pinned component twice (~220 MB). Requires internet.
"""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1]).resolve(strict=True)
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=True)
checks = []
with tempfile.TemporaryDirectory(prefix="AirWind-components-smoke-") as profile:
    environment = os.environ.copy()
    environment["LOCALAPPDATA"] = profile
    environment["AIRWIND_ROOT"] = str(exe.parent)
    component = Path(profile) / "AirWind/components/ffmpeg-9.0.2-3256173f3f8b/ffmpeg.exe"

    def prepare(name, env):
        report = output / f"components-{name}.json"
        start = time.monotonic()
        run = subprocess.run([str(exe), "--prepare-components", "--report", str(report)],
                             env=env, timeout=190, creationflags=subprocess.CREATE_NO_WINDOW)
        result = json.loads(report.read_text(encoding="utf-8"))
        checks.append(dict(case=name, exit=run.returncode, seconds=round(time.monotonic()-start, 2), **result))
        return result

    blocked = dict(environment, SystemRoot=str(Path(profile) / "no-powershell"))
    assert prepare("unavailable-powershell", blocked)["ok"] is False
    assert not component.exists()
    assert prepare("cold-download", environment)["ok"] is True
    expected = "3256173f3f8bffd7df12227c68adf68025edb1832273a9530688a7bb1ed8edec"
    assert hashlib.sha256(component.read_bytes()).hexdigest() == expected
    assert prepare("warm-without-powershell", blocked)["ok"] is True
    component.write_bytes(b"deliberately corrupted smoke-test cache")
    assert prepare("corrupt-without-powershell", blocked)["ok"] is False
    assert component.read_bytes() == b"deliberately corrupted smoke-test cache"
    assert prepare("corrupt-retry", environment)["ok"] is True
    assert hashlib.sha256(component.read_bytes()).hexdigest() == expected
    assert not list(component.parent.glob("*.download"))
    assert not list(component.parent.glob("*.extracted"))

(output / "components-summary.json").write_text(json.dumps(checks, indent=2) + "\n", encoding="utf-8")
print(json.dumps(checks, indent=2))
