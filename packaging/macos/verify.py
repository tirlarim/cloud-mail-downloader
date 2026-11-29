#!/usr/bin/env python3
"""Verify a built app without opening a browser or using the real download queue."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import select
import signal
import socket
import subprocess
import tempfile
import time
import urllib.request

from build import RELEASES_URL


def run(*args, **kwargs):
    return subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def alive(pid):
    status = subprocess.run(['/bin/ps', '-p', str(pid), '-o', 'stat='], capture_output=True, text=True).stdout.strip()
    return bool(status) and not status.startswith('Z')


def verify(app, architecture):
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    executable = app / 'Contents/MacOS' / info['CFBundleExecutable']
    if info['LSMinimumSystemVersion'] != '12.7':
        raise RuntimeError('Unexpected minimum system version')
    if info.get('CloudMailArchitecture') != architecture:
        raise RuntimeError('The app architecture does not match the selected package')
    run('codesign', '--verify', '--deep', '--strict', app)
    if 'SUPublicEDKey' in info:
        if info.get('SUFeedURL') != f'{RELEASES_URL}/latest/download/appcast-{architecture}.xml':
            raise RuntimeError('The Sparkle feed does not match the selected architecture')
        if not info.get('SURequireSignedFeed') or not info.get('SUVerifyUpdateBeforeExtraction'):
            raise RuntimeError('The Sparkle feed and updates must require signatures')
        framework = app / 'Contents/Frameworks/Sparkle.framework'
        if not (framework / 'Versions/Current').is_symlink() or not (framework / 'Sparkle').is_file():
            raise RuntimeError('The Sparkle framework is incomplete')
    for name in ['Contents/MacOS/' + info['CFBundleExecutable'], 'Contents/Helpers/cloud-mail-downloader', 'Contents/Helpers/aria2c']:
        binary = app / name
        architectures = run('xcrun', 'lipo', '-archs', binary, capture_output=True, text=True).stdout.split()
        if architectures != [architecture]:
            raise RuntimeError(f'Unexpected architecture in {binary.name}: {architectures}')
        build = run('xcrun', 'vtool', '-show-build', binary, capture_output=True, text=True).stdout
        minimums = [line.split()[-1] for line in build.splitlines() if line.strip().startswith('minos ')]
        if minimums != ['12.7']:
            raise RuntimeError(f'Unexpected macOS target in {binary.name}: {minimums}')
        if str(Path.home()).encode() in binary.read_bytes():
            raise RuntimeError(f'Builder path present in {binary.name}')
    source = app / 'Contents/Resources/ThirdPartySources/aria2-1.37.0.tar.xz'
    if hashlib.sha256(source.read_bytes()).hexdigest() != '60a420ad7085eb616cb6e2bdf0a7206d68ff3d37fb5a956dc44242eb2f79b66b':
        raise RuntimeError('Bundled aria2 source checksum differs')
    environment = {**os.environ, 'PATH': '/usr/bin:/bin:/usr/sbin:/sbin'}
    run('arch', '-' + architecture, app / 'Contents/Helpers/cloud-mail-downloader', '--version', env=environment)
    run('arch', '-' + architecture, app / 'Contents/Helpers/aria2c', '--version', env=environment, stdout=subprocess.DEVNULL)
    run('arch', '-' + architecture, executable, '--smoke-test', env=environment)
    with socket.socket() as occupied:
        try:
            occupied.bind(('127.0.0.1', 3040))
            occupied.listen()
        except OSError:
            # An existing listener also exercises selection of an unused port.
            pass
        run(executable, '--smoke-test', env={**os.environ, 'PATH': '/usr/bin:/bin:/usr/sbin:/sbin'})

    # A crash or force-quit of the launcher must not leave the downloader running.
    with tempfile.TemporaryDirectory(prefix='cloudmail-parent-') as temporary:
        environment = {**os.environ, 'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'CLOUDMAIL_SMOKE_DIRECTORY': temporary}
        launcher = subprocess.Popen([str(executable), '--smoke-test-hold'], env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        children = []
        try:
            if not select.select([launcher.stdout], [], [], 45)[0]:
                raise RuntimeError('Timed out waiting for packaged application startup')
            line = launcher.stdout.readline()
            if not line:
                raise RuntimeError('Packaged launcher exited: ' + launcher.stderr.read())
            state = json.loads(line)
            children = [state['backendPID'], state['ariaPID']]
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            with opener.open(state['url'] + '/api/health', timeout=3) as response:
                if json.load(response)['status'] != 'ok':
                    raise RuntimeError('Packaged backend health check failed')
            launcher.kill()
            launcher.wait(timeout=5)
            deadline = time.monotonic() + 12
            while any(alive(pid) for pid in children) and time.monotonic() < deadline:
                time.sleep(0.2)
            if any(alive(pid) for pid in children):
                raise RuntimeError('A packaged downloader process survived its launcher')
        finally:
            if launcher.poll() is None:
                launcher.kill()
                launcher.wait(timeout=5)
            for pid in children:
                if alive(pid):
                    os.kill(pid, signal.SIGTERM)
    print(f'Verified {architecture} package, bundled runtime, startup cancellation and parent-exit cleanup.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('app', type=Path)
    parser.add_argument('--arch', choices=['arm64', 'x86_64'], required=True)
    args = parser.parse_args()
    verify(args.app.resolve(), args.arch)


if __name__ == '__main__':
    main()
