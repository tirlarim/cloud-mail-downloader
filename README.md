# Cloud Mail Downloader

A local web interface and Rust service for downloading public single-file Mail.ru Cloud links on macOS. Downloads are resumable, the queue survives restarts, and completed files are verified against the source checksum.

## Features

- Three concurrent files by default, with configurable connections per file.
- Pause, resume, queue persistence and per-file notes.
- Source identity checks and verified file publication without overwriting existing files.
- Automatic repair of supported checksum failures, followed by bounded retries when repair fails.
- Download histories, speed charts, and light, dark and system themes.

## Requirements

- macOS 12.7 or newer.
- Rust 1.96 or newer.
- Node.js 22.12 or newer and npm.
- Python 3 for the local integration-test fixture.
- aria2: `brew install aria2`.

The repository contains `frontend/` (React, TypeScript and Vite) and `backend/` (Rust API and download engine). Both share the `master` branch.

## Development

From the repository root, install frontend dependencies:

```sh
npm run setup
```

Start the API in one terminal:

```sh
npm run dev:backend
```

Start the interface in another terminal:

```sh
npm run dev
```

Open `http://127.0.0.1:5173`. Vite proxies `/api` to the Rust service at `http://127.0.0.1:3040`. Add your own public link, select a destination on the service host, and add the file to the queue. Folder links and authenticated private shares are not supported.

WebStorm can open `frontend/` and RustRover can open `backend/`.

## Build and run

```sh
npm run build
cd backend
CLOUDMAIL_WEB_DIR=../frontend/dist cargo run --release --locked
```

Open `http://127.0.0.1:3040`. The service serves the built interface and API from the same origin. Build outputs are stored in `frontend/dist/` and `backend/target/release/`. Stop the development backend before starting another instance on the same port.

By default, queue data and recovery backups are stored under `backend/data/` when launched as shown. The folder picker browses the service host's home directory and mounted volumes.

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `CLOUDMAIL_BIND` | `127.0.0.1:3040` | Loopback API listener |
| `CLOUDMAIL_DATA_DIR` | `data` | Queue, lock and recovery backups |
| `CLOUDMAIL_WEB_DIR` | `web-dist` | Built interface directory |
| `CLOUDMAIL_ARIA2` | `aria2c` on PATH | aria2 executable |
| `CLOUDMAIL_CONCURRENT_DOWNLOADS` | `3` | Concurrent file limit, 1–16 |
| `RUST_LOG` | service info | Logging filter |

Relative paths are resolved from the service's working directory. The API requires a loopback listener and validates Host and Origin headers. It has no user authentication: folder browsing and downloads operate with the service user's filesystem permissions.

Deployment automation and machine-specific service installation are outside this repository.

## Checks

```sh
npm test
npm run lint
npm run typecheck
```

Checks run locally. Regular tests use generated data and a loopback HTTP fixture; they do not download user files or contact Mail.ru. An optional live recovery test requires a file and link supplied by the person running it.

## More information

- [Frontend and monitoring](frontend/README.md)
- [Backend guarantees and HTTP API](backend/README.md)
- [Testing](backend/TESTING.md)
- [Checksum recovery](backend/docs/recovery.md)
