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

The release scripts build separate arm64 and x86_64 apps with the interface, backend and aria2 bundled. They require Xcode command-line tools and both Rust targets:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 packaging/macos/build.py
python3 packaging/macos/verify.py --arch arm64 "output/releases/v0.1.0/arm64/Cloud Mail Downloader.app"
python3 packaging/macos/verify.py --arch x86_64 "output/releases/v0.1.0/x86_64/Cloud Mail Downloader.app"
```

Builds run locally. Packaging does not install services, register domains or change a production host. The launcher starts its own loopback backend, opens the browser and stops its backend when the app quits. The backend also stops if its launcher exits unexpectedly. Existing services on port 3040 are left running; the app selects another local port if needed.

The two DMGs and `SHA256SUMS.txt` are written to `output/releases/v0.1.0/`. All three executables in each app contain only that package's architecture. Pass `--arch arm64` or `--arch x86_64` to package just one architecture. Intel smoke tests on an Apple Silicon build host require Rosetta. Each package contains the complete aria2 source archive, its build recipe and third-party license notices. See [bundled components](packaging/macos/THIRD_PARTY.md).

To split an already verified universal release without rebuilding its executables, use `python3 packaging/macos/build.py --from-universal-app /path/to/Cloud\ Mail\ Downloader.app`. The split apps retain the original source commit and version, and are signed and verified separately.

The first package uses an ad hoc signature and is not notarized. Verify both CPU architectures and the mounted disk image before attaching it to a GitHub Release. Do not publish a package built with uncommitted changes.

## Component documentation

- [Frontend structure and monitoring](frontend/README.md)
- [Backend configuration and HTTP API](backend/README.md)
- [Test coverage and the optional live test](backend/TESTING.md)
- [Checksum recovery](backend/docs/recovery.md)
