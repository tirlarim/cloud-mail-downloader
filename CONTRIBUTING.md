# Development

The repository contains the React and TypeScript interface in `frontend/` and the Rust service in `backend/`. Run the commands below from the repository root.

For source builds, install Rust 1.96 or newer, Node.js 22.12 or newer with npm, Python 3, and aria2 (`brew install aria2` on macOS).

## Development servers

Install frontend dependencies:

```sh
npm run setup
```

Start the backend in one terminal:

```sh
npm run dev:backend
```

Start the frontend in another terminal:

```sh
npm run dev
```

Open `http://127.0.0.1:5173`. Vite proxies `/api` requests to `http://127.0.0.1:3040`.

### Mock downloads

To preview the interface without Mail.ru, start the backend against a local mock instead of `npm run dev:backend`:

```sh
npm run dev:mock
```

It serves generated files on a loopback port with different speed patterns and keeps its queue in `backend/data-mock/`. Add links such as `https://cloud.mail.ru/public/mock/noisy`; the command prints all patterns (`steady`, `noisy`, `bursty`, `wave`, `slow`, `stall`). Append a size in MiB and an optional label to add more files, for example `mock/wave-256-a`. The default size is 1024 MiB. When the command stops, it deletes the files that mock downloads wrote and the mock queue; pass `--keep` to keep them (`npm run dev:mock -- --keep`). The mock works only in debug builds.

Stop the development backend before starting the built application on the same port.

## Checks and builds

```sh
npm test
npm run lint
npm run typecheck
npm run build
```

Regular tests use generated data and a loopback HTTP fixture. They do not contact Mail.ru or download user files. The optional live recovery test requires a file and link supplied by the person running it.

Build outputs are stored in `frontend/dist/` and `backend/target/release/`.

To run the built application from source:

```sh
cd backend
CLOUDMAIL_WEB_DIR=../frontend/dist ./target/release/cloud-mail-downloader
```

Open `http://127.0.0.1:3040`. Press Ctrl+C to stop. This command stores queue data in `backend/data/`; the packaged app uses its own Application Support directory.

## macOS release package

The release scripts build separate arm64 and x86_64 apps with the interface, backend, aria2 and Sparkle 2 bundled. They require Xcode command-line tools and both Rust targets.

Before the first Sparkle release, create the signing key in the macOS Keychain. The build downloads and verifies the pinned Sparkle distribution. Keep a secure backup of the signing key and use the same key for subsequent releases.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 packaging/macos/build.py --generate-sparkle-key
python3 packaging/macos/build.py
python3 packaging/macos/verify.py --arch arm64 "output/releases/v1.1.0/arm64/Cloud Mail Downloader.app"
python3 packaging/macos/verify.py --arch x86_64 "output/releases/v1.1.0/x86_64/Cloud Mail Downloader.app"
```

Builds run locally. The packaged app uses an available loopback port if port 3040 is in use.

The two DMGs, their signed `appcast-arm64.xml` and `appcast-x86_64.xml` feeds, and local `SHA256SUMS.txt` are written to the version directory under `output/releases/`. The DMGs use the same filenames in each release, `Cloud-Mail-Downloader-macOS-arm64.dmg` and `Cloud-Mail-Downloader-macOS-x86_64.dmg`, so the GitHub `/releases/latest/download/` links continue to work for both architectures. The launcher, backend and aria2 in each app contain only that package's architecture. Pass `--arch arm64` or `--arch x86_64` to package just one architecture. Intel smoke tests on an Apple Silicon build host require Rosetta. See [bundled components](packaging/macos/THIRD_PARTY.md).

To split an already verified universal release without rebuilding its executables, use `python3 packaging/macos/build.py --from-universal-app /path/to/Cloud\ Mail\ Downloader.app`. The split apps retain the original source commit and version, and are signed and verified separately.

The release scripts use ad hoc macOS code signing and separate Sparkle EdDSA signing. Verify both apps and mounted disk images, then attach both DMGs and both XML files to the draft GitHub Release for the matching `v<version>` tag. Publish it as the latest stable release once all four files are attached. Preserve the generated filenames and contents because the appcasts and DMGs are signed. The release download table lists the DMGs.

The macOS **Check for Updates…** menu item reads the appcast for the installed architecture from the latest public release. GitHub serves the first update to an installed build that already includes Sparkle. A private repository returns 404 to the app until the repository and release assets are public.

## Component documentation

- [Frontend development](frontend/README.md)
- [Backend configuration and HTTP API](backend/README.md)
- [Test coverage and the optional live test](backend/TESTING.md)
- [Checksum recovery](backend/docs/recovery.md)
