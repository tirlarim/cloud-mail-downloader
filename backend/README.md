# Cloud Mail Downloader service

Rust backend for the [React frontend](../frontend) in the same repository.
Downloads public **single-file** Mail.ru Cloud links to folders on the service host.
Run the commands below from `backend/` unless stated otherwise.

## Requirements and development

- Rust 1.96 or newer, Node.js/npm for the frontend, and Python 3 for the local test fixture.
- macOS 12.7 or newer and aria2: `brew install aria2`.

```sh
cargo run
```

The API listens on `127.0.0.1:3040`. In `../frontend`, run `npm ci` and
`npm run dev`, then open the address printed by Vite. Its `/api` proxy targets the
backend. `npm run build` creates production assets; set `CLOUDMAIL_WEB_DIR` to that
`dist` directory to serve them directly from Rust.

## Download guarantees

- aria2 handles splitting, bounded HTTP ranges, retries, and its durable segment map.
  Each request is derived from a Metalink with the **exact** source size. The
  local integration test rejects missing or open-ended Range headers.
- Up to three files transfer concurrently by default, with eight connections per file by
  default (API range: 1–16). Actual connection count depends on file size and server.
- The queue is saved in SQLite with WAL and full synchronous writes. After a
  service restart, unfinished active jobs become **Paused**; resume is explicit.
- Source metadata is checked again before every start/resume. A changed name,
  size or checksum stops the job while preserving its partial data. Expired
  download URLs are refreshed with bounded exponential backoff (eight attempts).
- A sibling `<filename>.download` directory contains `identity.json`,
  `download.part`, and aria2's map. Existing destinations and unrelated workspaces
  are never overwritten. Missing maps block unsafe resume. Fully transferred
  files can be reverified after an interrupted finalization.
- Verification reads the file in 1 MiB buffers on a blocking worker, supports
  pause, and validates its exact size and Mail.ru checksum. Only a verified file
  is linked atomically into its final name without overwriting an existing file.
  The completed queue state is committed before its owned staging directory is removed.
- A checksum mismatch first enters **Repairing**. The service searches for
  unaligned copies of the preceding 32 KiB, checks fresh bounded ranges twice,
  and validates the full checksum with proposed replacements before writing.
  Constant runs, including zeros, are lower-priority candidates. Original bytes
  are backed up outside staging, and the modified disk file is verified again.
  This recovery does not depend on ZIP structure or any other file format.
- If recovery cannot restore the checksum, a fresh transfer is scheduled after ten seconds, with up to two
  automatic retries. Only the failed job's owned partial file and segment map are
  discarded, after source identity is checked again. Pausing cancels the scheduled
  retry. Retry state survives service restarts; interrupted work remains paused.
  After three failed transfers, **Retry** starts another cycle.
- Removing a queue entry through the API keeps all remaining files.
- Completed file paths are checked at startup and every two seconds. A deleted,
  moved or nonregular destination changes the durable status to **Missing**.
  The `redownload` API action resets transfer progress and queues a fresh,
  verified download to the same destination, keeping its ID and comment.
  Existing destinations and unrelated staging directories block this action.

Mail.ru's checksum is **not plain SHA-1**. For up to 20 bytes, it is the data padded
with zeros to 20 bytes. For larger files, it is
`SHA1("mrCloud" || data || decimal_file_size)`.
The implementation matches native application test vectors and
[rclone's mrhash implementation](https://github.com/rclone/rclone/blob/master/backend/mailru/mrhash/mrhash.go).
This source checksum verifies transfer integrity; it is not an authenticity signature.

The [recovery guide](docs/recovery.md) describes the duplicated-region pattern,
recovery limits and format-independent repair procedure.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `CLOUDMAIL_BIND` | `127.0.0.1:3040` | Loopback listener |
| `CLOUDMAIL_DATA_DIR` | `data` | Queue and exclusive service lock |
| `CLOUDMAIL_WEB_DIR` | `web-dist` | Built frontend assets |
| `CLOUDMAIL_ARIA2` | `aria2c` on PATH | aria2 executable |
| `CLOUDMAIL_CONCURRENT_DOWNLOADS` | saved setting, initially `3` | Overrides the active task limit when set, 1–16 |
| `CLOUDMAIL_FINDER` | `1` on macOS | Set to `0` to disable opening Finder |
| `RUST_LOG` | service info | tracing filter |

The service stores user settings in `jobs.sqlite`. The active task limit applies
to scheduling immediately. When you lower the limit, active tasks continue and
new tasks wait for a slot. A connection limit change applies to jobs added afterward.

The local API restricts Host/Origin, requires JSON for writes, and limits request
bodies. The folder picker browses the home directory and mounted volumes. Symlink
folders are omitted. It checks writable access, conflicts and available space on
the download host. The API has no user authentication and is intended for local use.

## HTTP API

All endpoints return JSON. Errors include `error`. Timestamps are epoch
milliseconds; sizes and rates use bytes and bytes/second.

| Method | Route | Request / response |
| --- | --- | --- |
| GET | `/api/health` | status and build revision |
| GET | `/api/settings` | Saved settings with the effective `maxActive` and `maxActiveOverridden` |
| PATCH | `/api/settings` | Update any of `defaultDirectory`, `maxActive`, `connectionsPerFile`, `theme`, `chartPeriod`, `pauseChartWhenIdle`. Returns the effective settings. |
| POST | `/api/links/inspect` | `{link}` → publicId, name, kind, totalBytes, checksum |
| GET | `/api/downloads` | `{downloads: [...], finderAvailable: boolean}` |
| POST | `/api/downloads` | `{link, directory, connections?}`. When omitted, `connections` uses the saved limit, initially `8`. |
| POST | `/api/downloads/:id/actions` | `{action: "pause" \| "resume" \| "retry" \| "redownload"}` |
| POST | `/api/downloads/:id/reveal` | `{target: "file" \| "directory"}` → open Finder using the stored download path |
| PUT | `/api/downloads/:id/comment` | `{comment}` |
| DELETE | `/api/downloads/:id` | Remove queue entry; files remain |
| GET | `/api/destinations/volumes` | Available home/mounted roots |
| GET | `/api/destinations/browse?id=...` | Folder, volume and child folders |
| POST | `/api/destinations/check` | `{folderId, file}` → destination or error |
| GET | `/api/speed?period=1m&maxPoints=1000&since=...` | Speed snapshot |
| POST | `/api/speed/files` | `{ids: [...], since?: timestamp}` → `{files: {id: snapshot}}` |

Set `defaultDirectory` to `null` to ask for a folder for each file. The web app
checks the saved folder for each file before preselecting it. `theme` accepts
`system`, `light`, or `dark`. The read response uses `null` before the first
save so the browser can use its previous preference. `chartPeriod` uses the
periods described below. Both numeric limits accept integers from 1 to 16.
`pauseChartWhenIdle` defaults to `true` and controls the total speed chart in the app.
Set `maxActive` to `null` to remove the app's active task limit. An explicit
`CLOUDMAIL_CONCURRENT_DOWNLOADS` override also takes precedence in this mode.

Finder actions use macOS `/usr/bin/open` directly from Rust. File paths are
revealed with `-R`; directories are opened explicitly with Finder. A missing or
nonregular file falls back to its save directory. The endpoint accepts a download
ID and target, never an arbitrary path or shell command.

Finder is enabled only for macOS, loopback peers, loopback Host/Origin names and
requests without forwarding headers. The frontend also requires a loopback page
address. Set `CLOUDMAIL_FINDER=0` for remote or SSH-tunneled deployments: a loopback
tunnel cannot be distinguished reliably from a local browser connection.

Speed history measures byte-counter changes every 500 ms, independently of the
browser. Available total periods are `1m`, `5m`, `30m`, `3h`, `6h`, `12h`, and
`24h`. Storage intervals are 500 ms, 500 ms, 1 s, 5 s, 10 s, 20 s, and 40 s
respectively; continuous sampling needs at most about 2200 aggregates per period,
with additional boundaries when transfers stop. The legacy
`realtime` period remains available as a 30-second window. Per-file histories
cover one minute at 500-ms resolution.

Snapshots contain `{points, cursor, end, active, origin}`. Each point contains
`{start, time, bytesPerSecond, minBytesPerSecond, maxBytesPerSecond}`. Averages
are weighted by elapsed time; extrema preserve short bursts. Missing measurements
produce null rather than zero, including in aggregates that overlap an outage.
The current partial storage bucket is included immediately. `maxPoints` controls
time-based response aggregation and is clamped to 64–4096 (default 1000); file
snapshots use 160. Full windows include a boundary aggregate before the window.

The final output bucket is provisional. `cursor` identifies the end of the last
stable output bucket; a client must discard its previous points after the
cursor used in its request before merging the incremental response. `origin` identifies the
series lifetime and changes after a service restart. `end` normally freezes when
the relevant transfer becomes inactive. Pass `includeIdle=true` to `/api/speed`
to read the rolling total window during idle time. `active` still describes
transfer activity. A separate bounded copy preserves the
stopped viewport until transfer resumes or the service restarts, so a full page
reload does not lose it while rolling idle samples expire. Observed idle intervals remain zero
for later recovery. History is bounded in memory and resets on service restart.
Queue and file state persist.

## Local validation

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

Tests include native checksum vectors, invalid links/metadata, observed/missing
speed intervals, queue recovery, API host/origin/JSON guards, and a real aria2
lifecycle against a small deterministic local HTTP fixture. The fixture exercises
multiple connections, bounded ranges, pause/resume across an engine restart,
connection loss, corrupted bytes and conflicting final filenames. Python is used
only by the local HTTP fixture. No tests contact Mail.ru automatically.

See [TESTING.md](TESTING.md) for test coverage and the optional live test.
