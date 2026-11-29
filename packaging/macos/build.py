#!/usr/bin/env python3
"""Build separate self-contained arm64 and x86_64 macOS disk images locally."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]
SOURCES = Path(__file__).resolve().parent
BUILD = ROOT / 'output/release-build'
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / 'backend/Cargo.toml').read_text(), re.MULTILINE).group(1)
TARGETS = {'arm64': 'aarch64-apple-darwin', 'x86_64': 'x86_64-apple-darwin'}


def run(*args, **kwargs):
    return subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def capture(*args, **kwargs):
    return run(*args, capture_output=True, text=True, **kwargs).stdout.strip()


def notices(destination):
    entries = []
    metadata = json.loads(capture('cargo', 'metadata', '--locked', '--format-version', '1', cwd=ROOT / 'backend'))
    for package in metadata['packages']:
        if package['source']:
            entries.append((package['name'], package['version'], Path(package['manifest_path']).parent, package.get('license')))
    packages = json.loads((ROOT / 'frontend/package-lock.json').read_text())['packages']
    for relative, package in packages.items():
        if relative.startswith('node_modules/'):
            directory = ROOT / 'frontend' / relative
            if directory.is_dir():
                entries.append((relative.rsplit('node_modules/', 1)[-1], package.get('version', ''), directory, package.get('license')))
    with destination.open('w') as output:
        output.write('Third-party software notices\n\naria2 and wslay notices are also included in Licenses/ and ThirdPartySources/.\n')
        for name, version, directory, license in sorted(entries, key=lambda entry: (entry[0], entry[1])):
            output.write(f'\n\n=== {name} {version} ({license or "see license below"}) ===\n')
            found = False
            for path in sorted(directory.iterdir()):
                if path.is_file() and re.match(r'(?i)^(LICENSE|LICENCE|COPYING|NOTICE)(?:$|[._-])', path.name):
                    output.write(f'\n{path.name}\n')
                    output.write(path.read_text(errors='replace'))
                    output.write('\n')
                    found = True
            if not found:
                # Some packages keep license files in a dedicated directory.
                for folder in ['license', 'licenses', 'LICENSES']:
                    location = directory / folder
                    if location.is_dir():
                        for path in sorted(location.rglob('*')):
                            if path.is_file() and path.stat().st_size < 200_000:
                                output.write(path.read_text(errors='replace') + '\n')


def validate_binary(path, architectures):
    if set(capture('xcrun', 'lipo', '-archs', path).split()) != set(architectures):
        raise RuntimeError(f'Unexpected architecture in {path.name}')
    libraries = capture('otool', '-L', path).splitlines()[1:]
    if any(re.match(r'\s+/(?:opt/|usr/local/|Users/)', line) for line in libraries):
        raise RuntimeError(f'Non-system runtime dependency in {path.name}')
    if str(Path.home()).encode() in path.read_bytes():
        raise RuntimeError(f'Builder home path leaked into {path.name}')


def package_architecture(source_app, architecture, output):
    source_info = plistlib.loads((source_app / 'Contents/Info.plist').read_bytes())
    if source_info['CFBundleShortVersionString'] != VERSION:
        raise RuntimeError('The source app version does not match the release version.')
    run('codesign', '--verify', '--deep', '--strict', source_app)
    directory = output / architecture
    directory.mkdir(parents=True, exist_ok=True)
    app = directory / source_app.name
    if app.exists():
        shutil.rmtree(app)
    shutil.copytree(source_app, app)
    licenses = app / 'Contents/Resources/Licenses'
    licenses.mkdir(exist_ok=True)
    shutil.copy2(ROOT / 'LICENSE', licenses / 'project-LICENSE')
    shutil.copy2(ROOT / 'NOTICE', licenses / 'project-NOTICE')
    executable = source_info['CFBundleExecutable']
    names = ['Contents/Helpers/aria2c', 'Contents/Helpers/cloud-mail-downloader', 'Contents/MacOS/' + executable]
    for name in names:
        validate_binary(source_app / name, TARGETS)
        run('xcrun', 'lipo', source_app / name, '-thin', architecture, '-output', app / name)
        (app / name).chmod(0o755)
        validate_binary(app / name, [architecture])
        run('codesign', '--force', '--sign', '-', app / name)
    source_info['CloudMailArchitecture'] = architecture
    (app / 'Contents/Info.plist').write_bytes(plistlib.dumps(source_info))
    run('codesign', '--force', '--sign', '-', app)
    run('codesign', '--verify', '--deep', '--strict', app)
    run(app / 'Contents/MacOS' / executable, '--smoke-test')
    staging = BUILD / ('disk-image-' + architecture)
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir(parents=True)
    run('ditto', app, staging / app.name)
    (staging / 'Applications').symlink_to('/Applications')
    label = 'Apple Silicon (arm64)' if architecture == 'arm64' else 'Intel (x86_64)'
    instructions = (SOURCES / 'Read Me.txt').read_text().replace('{{ARCHITECTURE}}', label)
    (staging / 'Read Me.txt').write_text(instructions)
    image = output / ('Cloud-Mail-Downloader-' + VERSION + '-macOS-' + architecture + '.dmg')
    if image.exists():
        image.unlink()
    run('hdiutil', 'create', '-volname', 'Cloud Mail Downloader', '-srcfolder', staging,
        '-format', 'UDZO', '-fs', 'HFS+', image)
    run('hdiutil', 'verify', image)
    print(image)
    return image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--arch', choices=['all', *TARGETS], default='all', help='Architecture to package (default: both)')
    parser.add_argument('--from-universal-app', type=Path, help='Split an existing signed universal app without rebuilding its executables')
    args = parser.parse_args()
    if capture('git', 'status', '--porcelain', cwd=ROOT):
        raise RuntimeError('Commit source changes before building a release package.')
    output = ROOT / 'output/releases' / ('v' + VERSION)
    output.mkdir(parents=True, exist_ok=True)
    BUILD.mkdir(parents=True, exist_ok=True)
    architectures = list(TARGETS) if args.arch == 'all' else [args.arch]
    if args.from_universal_app:
        for architecture in architectures:
            package_architecture(args.from_universal_app.resolve(), architecture, output)
        write_checksums(output)
        return
    sdk = capture('xcrun', '--sdk', 'macosx', '--show-sdk-path')
    environment = dict(os.environ, MACOSX_DEPLOYMENT_TARGET='12.7', CARGO_TARGET_DIR=str(BUILD / 'cargo'))
    environment['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join([
        '--remap-path-prefix=' + str(ROOT) + '=.',
        '--remap-path-prefix=' + str(Path.home()) + '=/build-home',
        '-C', 'debuginfo=0', '-C', 'strip=symbols',
    ])
    environment.pop('RUSTFLAGS', None)
    environment['CFLAGS'] = '-ffile-prefix-map=' + str(Path.home()) + '=/build-home'
    environment['CXXFLAGS'] = environment['CFLAGS']
    run('npm', 'ci', cwd=ROOT / 'frontend')
    run('npm', 'run', 'build', cwd=ROOT / 'frontend')
    run('bash', SOURCES / 'build-aria2.sh')
    for arch, target in TARGETS.items():
        run('cargo', 'build', '--release', '--locked', '--target', target, cwd=ROOT / 'backend', env=environment)
        run('xcrun', 'swiftc', '-swift-version', '5', '-parse-as-library', '-O', '-warnings-as-errors', '-sdk', sdk,
            '-target', arch + '-apple-macos12.7', '-file-prefix-map', str(ROOT) + '=.',
            '-file-prefix-map', str(Path.home()) + '=/build-home',
            SOURCES / 'Launcher.swift', '-o', BUILD / ('launcher-' + arch))

    app = BUILD / 'universal/Cloud Mail Downloader.app'
    if app.exists():
        shutil.rmtree(app)
    macos = app / 'Contents/MacOS'
    helpers = app / 'Contents/Helpers'
    resources = app / 'Contents/Resources'
    for directory in [macos, helpers, resources]:
        directory.mkdir(parents=True)
    run('xcrun', 'lipo', '-create', *[BUILD / ('launcher-' + arch) for arch in TARGETS], '-output', macos / 'CloudMailDownloader')
    run('xcrun', 'lipo', '-create', *[BUILD / 'cargo' / target / 'release/cloud-mail-downloader' for target in TARGETS.values()], '-output', helpers / 'cloud-mail-downloader')
    shutil.copy2(BUILD / 'aria2/aria2c', helpers / 'aria2c')
    shutil.copytree(ROOT / 'frontend/dist', resources / 'web')
    iconset = BUILD / 'CloudMail.iconset'
    if iconset.exists():
        shutil.rmtree(iconset)
    run('xcrun', 'swift', SOURCES / 'make-icon.swift', iconset)
    run('iconutil', '-c', 'icns', iconset, '-o', resources / 'CloudMail.icns')
    commit = capture('git', 'rev-parse', 'HEAD', cwd=ROOT)
    if capture('git', 'status', '--porcelain', cwd=ROOT):
        raise RuntimeError('Source files changed during the release build.')
    info = {
        'CFBundleIdentifier': 'local.cloud-mail-downloader.web',
        'CFBundleName': 'Cloud Mail Downloader',
        'CFBundleDisplayName': 'Cloud Mail Downloader',
        'CFBundleExecutable': 'CloudMailDownloader',
        'CFBundlePackageType': 'APPL',
        'CFBundleShortVersionString': VERSION,
        'CFBundleVersion': VERSION,
        'CFBundleIconFile': 'CloudMail.icns',
        'LSMinimumSystemVersion': '12.7',
        'NSPrincipalClass': 'NSApplication',
        'NSHighResolutionCapable': True,
        'LSApplicationCategoryType': 'public.app-category.utilities',
        'CloudMailSourceCommit': commit,
        'NSDownloadsFolderUsageDescription': 'Save downloads in the folder you choose.',
        'NSDocumentsFolderUsageDescription': 'Save downloads in the folder you choose.',
        'NSRemovableVolumesUsageDescription': 'Save downloads on the disk you choose.',
    }
    (app / 'Contents/Info.plist').write_bytes(plistlib.dumps(info))
    licenses = resources / 'Licenses'
    third_party = resources / 'ThirdPartySources'
    licenses.mkdir()
    third_party.mkdir()
    source = BUILD / 'aria2/aria2-1.37.0'
    shutil.copy2(ROOT / 'LICENSE', licenses / 'project-LICENSE')
    shutil.copy2(ROOT / 'NOTICE', licenses / 'project-NOTICE')
    shutil.copy2(source / 'COPYING', licenses / 'aria2-COPYING')
    shutil.copy2(source / 'deps/wslay/COPYING', licenses / 'wslay-COPYING')
    shutil.copy2(BUILD / 'aria2/aria2-1.37.0.tar.xz', third_party / 'aria2-1.37.0.tar.xz')
    shutil.copy2(SOURCES / 'build-aria2.sh', third_party / 'build-aria2.sh')
    shutil.copy2(SOURCES / 'THIRD_PARTY.md', third_party / 'README.md')
    notices(resources / 'THIRD-PARTY-NOTICES.txt')
    binaries = [helpers / 'aria2c', helpers / 'cloud-mail-downloader', macos / 'CloudMailDownloader']
    for binary in binaries:
        binary.chmod(0o755)
        validate_binary(binary, TARGETS)
        run('codesign', '--force', '--sign', '-', binary)
    run('codesign', '--force', '--sign', '-', app)
    run('codesign', '--verify', '--deep', '--strict', app)
    for architecture in architectures:
        package_architecture(app, architecture, output)
    write_checksums(output)


def write_checksums(output):
    lines = []
    for architecture in sorted(TARGETS):
        image = output / ('Cloud-Mail-Downloader-' + VERSION + '-macOS-' + architecture + '.dmg')
        if image.is_file():
            lines.append(hashlib.sha256(image.read_bytes()).hexdigest() + '  ' + image.name + '\n')
    (output / 'SHA256SUMS.txt').write_text(''.join(lines))


if __name__ == '__main__':
    main()
