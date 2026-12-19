"""Test an actual Windows candidate's encoder failure and retry paths.

Uses a synthetic picture and isolated local profile. No TV connection, desktop
capture, driver changes, pairing data, or new Python dependencies are needed.
Only the FFmpeg child created by this test is terminated/suspended. On Windows,
NtSuspendProcess is used solely for fault injection, not by the application.
Usage: python tools/test-encoder-recovery.py AirWind.exe ffmpeg.exe new-report-dir
"""
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


EXPECTED_FFMPEG = '3256173f3f8bffd7df12227c68adf68025edb1832273a9530688a7bb1ed8edec'
kernel = ctypes.WinDLL('kernel32', use_last_error=True)
ntdll = ctypes.WinDLL('ntdll')
kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.CloseHandle.argtypes = [wintypes.HANDLE]
kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel.WaitForSingleObject.restype = wintypes.DWORD
kernel.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
kernel.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR,
                                             ctypes.POINTER(wintypes.DWORD)]
ntdll.NtSuspendProcess.argtypes = [wintypes.HANDLE]
ntdll.NtSuspendProcess.restype = wintypes.LONG
ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]
ntdll.NtResumeProcess.restype = wintypes.LONG


class IoCounters(ctypes.Structure):
    _fields_ = [(name, ctypes.c_ulonglong) for name in [
        'read_ops', 'write_ops', 'other_ops', 'read_bytes', 'write_bytes', 'other_bytes']]


kernel.GetProcessIoCounters.argtypes = [wintypes.HANDLE, ctypes.POINTER(IoCounters)]


def check(value):
    if not value:
        raise ctypes.WinError(ctypes.get_last_error())


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    exe, ffmpeg = (Path(value).resolve(strict=True) for value in sys.argv[1:3])
    output = Path(sys.argv[3]).resolve()
    output.mkdir(parents=True, exist_ok=False)
    assert digest(ffmpeg) == EXPECTED_FFMPEG, 'Use the pinned, verified FFmpeg executable'
    powershell = str(Path(os.environ['SystemRoot']) / 'System32/WindowsPowerShell/v1.0/powershell.exe')
    results = []
    with tempfile.TemporaryDirectory(prefix='AirWind-encoder-recovery-') as temp:
        profile = Path(temp)
        app_data = profile / 'AirWind'
        cache = app_data / 'components/ffmpeg-9.0.2-3256173f3f8b'
        cache.mkdir(parents=True)
        shutil.copyfile(ffmpeg, cache / 'ffmpeg.exe')
        environment = dict(os.environ, LOCALAPPDATA=str(profile))
        environment.pop('AIRWIND_ROOT', None)

        def run(name, fault=None):
            report = output / f'{name}.json'
            process = subprocess.Popen([
                str(exe), '--capture-probe', '--software', '--seconds',
                '10' if fault else '2', '--language', 'en', '--report', str(report)
            ], cwd=profile, env=environment, creationflags=subprocess.CREATE_NO_WINDOW)
            handle = None
            suspended = False
            injected = None
            try:
                deadline = time.monotonic() + 8
                while time.monotonic() < deadline and process.poll() is None:
                    # The parent is our still-running Popen object. Hold a kernel
                    # handle for every later operation, avoiding PID reuse races.
                    script = (
                        f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={process.pid}' | "
                        "Where-Object Name -eq 'ffmpeg.exe' | Select-Object -ExpandProperty ProcessId"
                    )
                    found = subprocess.check_output([
                        powershell, '-NoProfile', '-NonInteractive', '-Command', script
                    ], creationflags=subprocess.CREATE_NO_WINDOW, text=True, timeout=5).split()
                    if found:
                        assert len(found) == 1, 'Expected only one owned encoder'
                        candidate = kernel.OpenProcess(0x00100000 | 0x0400 | 0x0800 | 0x0001, False, int(found[0]))
                        check(candidate)
                        try:
                            image = ctypes.create_unicode_buffer(32768)
                            length = wintypes.DWORD(len(image))
                            check(kernel.QueryFullProcessImageNameW(candidate, 0, image, ctypes.byref(length)))
                            assert Path(image.value).resolve() == cache / 'ffmpeg.exe', 'Encoder ownership mismatch'
                        except BaseException:
                            kernel.CloseHandle(candidate)
                            raise
                        handle = candidate
                        break
                    time.sleep(0.05)
                assert handle, 'Encoder child was not observed'
                if fault:
                    while time.monotonic() < deadline and process.poll() is None:
                        counters = IoCounters()
                        check(kernel.GetProcessIoCounters(handle, ctypes.byref(counters)))
                        if counters.write_bytes > 65536:
                            break
                        time.sleep(0.05)
                    else:
                        raise AssertionError('Encoder did not emit data before the injection deadline')
                    time.sleep(0.5)  # Allow the reader to consume its first frame.
                    injected = time.monotonic()
                    if fault == 'terminate':
                        check(kernel.TerminateProcess(handle, 0xE0000001))
                    elif fault == 'suspend':
                        assert ntdll.NtSuspendProcess(handle) == 0, 'Cannot suspend owned encoder'
                        suspended = True
                code = process.wait(timeout=12)
                result = json.loads(report.read_text(encoding='utf-8'))
                elapsed = time.monotonic() - injected if injected else None
                assert code == (1 if fault else 0), (name, code, result)
                assert result.get('success') is (not bool(fault)), (name, result)
                assert kernel.WaitForSingleObject(handle, 3000) == 0, 'Encoder child survived application exit'
                suspended = False
                assert not list(app_data.glob('overlay-*.txt*')), 'Overlay temporary file survived'
                assert not (app_data / 'display-session.json').exists()
                assert not (app_data / 'credentials.bin').exists()
                item = dict(check=name, passed=True, exit=code, seconds_after_fault=elapsed,
                            encoder_exited=True, overlays_removed=True)
                results.append(item)
                print(json.dumps(item), flush=True)
            finally:
                if handle:
                    if suspended:
                        ntdll.NtResumeProcess(handle)
                    if kernel.WaitForSingleObject(handle, 0) == 258:
                        kernel.TerminateProcess(handle, 0xE0000002)
                        kernel.WaitForSingleObject(handle, 3000)
                    kernel.CloseHandle(handle)
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)

        run('baseline')
        run('encoder-terminated', 'terminate')
        run('retry-after-termination')
        run('encoder-unresponsive', 'suspend')
        run('retry-after-timeout')
    summary = dict(exe_sha256=digest(exe), ffmpeg_sha256=EXPECTED_FFMPEG,
                   tv_contact=False, desktop_capture=False, display_changes=False,
                   isolated_profile=True, checks=results)
    (output / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
