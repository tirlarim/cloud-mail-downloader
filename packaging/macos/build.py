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
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCES = Path(__file__).resolve().parent
BUILD = ROOT / 'output/release-build'
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / 'backend/Cargo.toml').read_text(), re.MULTILINE).group(1)
TARGETS = {'arm64': 'aarch64-apple-darwin', 'x86_64': 'x86_64-apple-darwin'}
RELEASES_URL = 'https://github.com/tirlarim/cloud-mail-downloader/releases'
SPARKLE_VERSION = '2.10.1'
SPARKLE_SHA256 = '1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27'
SPARKLE_ACCOUNT = 'cloud-mail-downloader'


def run(*args, **kwargs):
    return subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def capture(*args, **kwargs):
    return run(*args, capture_output=True, text=True, **kwargs).stdout.strip()


def prepare_sparkle():
    directory = BUILD / ('sparkle-' + SPARKLE_VERSION)
    if directory.is_dir():
        return directory
    name = f'Sparkle-{SPARKLE_VERSION}.tar.xz'
    with tempfile.TemporaryDirectory(dir=BUILD) as temporary:
        staging = Path(temporary)
        archive = staging / name
        run('curl', '--fail', '--location', '--silent', '--show-error',
            f'https://github.com/sparkle-project/Sparkle/releases/download/{SPARKLE_VERSION}/{name}',
            '-o', archive)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != SPARKLE_SHA256:
            raise RuntimeError('Sparkle archive checksum does not match.')
        distribution = staging / 'distribution'
        distribution.mkdir()
        run('tar', '-xf', archive, '-C', distribution, 'Sparkle.framework', 'bin', 'LICENSE')
        distribution.rename(directory)
    return directory


def sparkle_public_key(sparkle):
    try:
        return capture(sparkle / 'bin/generate_keys', '--account', SPARKLE_ACCOUNT, '-p')
    except subprocess.CalledProcessError as error:
        raise RuntimeError('Cannot read the Sparkle signing key. Restore it or run '
                           'python3 packaging/macos/build.py --generate-sparkle-key for the first release.') from error


def write_appcast(sparkle, staging, name):
    run(sparkle / 'bin/generate_appcast', '--account', SPARKLE_ACCOUNT,
        '--download-url-prefix', f'{RELEASES_URL}/download/v{VERSION}/',
        '--maximum-deltas', '0', '-o', name, staging, cwd=staging)
    if not (staging / name).is_file():
        raise RuntimeError(f'Sparkle did not generate {name}.')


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


def disk_image_name(architecture):
    return f'Cloud-Mail-Downloader-macOS-{architecture}.dmg'


def package_architecture(source_app, architecture, output, sparkle):
    source_info = plistlib.loads((source_app / 'Contents/Info.plist').read_bytes())
    if source_info['CFBundleShortVersionString'] != VERSION:
        raise RuntimeError('The source app version does not match the release version.')
    run('codesign', '--verify', '--deep', '--strict', source_app)
    directory = output / architecture
    directory.mkdir(parents=True, exist_ok=True)
    appcast = f'appcast-{architecture}.xml'
    if sparkle is None and (output / appcast).exists():
        raise RuntimeError(f'Cannot replace an update-enabled release with an app that lacks Sparkle ({appcast}).')
    app = directory / source_app.name
    if app.exists():
        shutil.rmtree(app)
    shutil.copytree(source_app, app, symlinks=True)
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
    if sparkle is not None:
        source_info['SUFeedURL'] = f'{RELEASES_URL}/latest/download/{appcast}'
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
    image_name = disk_image_name(architecture)
    with tempfile.TemporaryDirectory(dir=output) as temporary:
        assets = Path(temporary)
        image = assets / image_name
        run('hdiutil', 'create', '-volname', 'Cloud Mail Downloader', '-srcfolder', staging,
            '-format', 'UDZO', '-fs', 'HFS+', image)
        run('hdiutil', 'verify', image)
        if sparkle is not None:
            write_appcast(sparkle, assets, appcast)
        image.replace(output / image_name)
        print(output / image_name)
        if sparkle is not None:
            (assets / appcast).replace(output / appcast)
            print(output / appcast)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--arch', choices=['all', *TARGETS], default='all', help='Architecture to package (default: both)')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--from-universal-app', type=Path, help='Split an existing signed universal app without rebuilding its executables')
    mode.add_argument('--generate-sparkle-key', action='store_true', help='Set up the Sparkle update signing key in the macOS Keychain')
    args = parser.parse_args()
    if args.generate_sparkle_key:
        BUILD.mkdir(parents=True, exist_ok=True)
        sparkle = prepare_sparkle()
        run(sparkle / 'bin/generate_keys', '--account', SPARKLE_ACCOUNT)
        return
    if capture('git', 'status', '--porcelain', cwd=ROOT):
        raise RuntimeError('Commit source changes before building a release package.')
    output = ROOT / 'output/releases' / ('v' + VERSION)
    output.mkdir(parents=True, exist_ok=True)
    BUILD.mkdir(parents=True, exist_ok=True)
    architectures = list(TARGETS) if args.arch == 'all' else [args.arch]
    if args.from_universal_app:
        app = args.from_universal_app.resolve()
        key = plistlib.loads((app / 'Contents/Info.plist').read_bytes()).get('SUPublicEDKey')
        sparkle = prepare_sparkle() if key else None
        if sparkle is not None and key != sparkle_public_key(sparkle):
            raise RuntimeError('The Sparkle signing key does not match the key in the source app.')
        for architecture in architectures:
            package_architecture(app, architecture, output, sparkle)
        write_checksums(output)
        return
    sparkle = prepare_sparkle()
    public_key = sparkle_public_key(sparkle)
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
            '-F', sparkle, '-framework', 'Sparkle', '-Xlinker', '-rpath', '-Xlinker', '@executable_path/../Frameworks',
            SOURCES / 'Launcher.swift', SOURCES / 'Updater.swift',
            SOURCES / 'FinderProgress.swift', SOURCES / 'SleepPrevention.swift', '-o', BUILD / ('launcher-' + arch))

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
    run('ditto', sparkle / 'Sparkle.framework', app / 'Contents/Frameworks/Sparkle.framework')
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
        'SUPublicEDKey': public_key,
        'SUVerifyUpdateBeforeExtraction': True,
        'SURequireSignedFeed': True,
        'SUEnableAutomaticChecks': False,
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
    shutil.copy2(sparkle / 'LICENSE', licenses / 'Sparkle-LICENSE')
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
        package_architecture(app, architecture, output, sparkle)
    write_checksums(output)


def write_checksums(output):
    lines = []
    for architecture in sorted(TARGETS):
        image = output / disk_image_name(architecture)
        if image.is_file():
            lines.append(hashlib.sha256(image.read_bytes()).hexdigest() + '  ' + image.name + '\n')
    (output / 'SHA256SUMS.txt').write_text(''.join(lines))


if __name__ == '__main__':
    main()
