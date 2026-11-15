# Cloud Mail Downloader frontend

React 19, TypeScript, Vite, Tailwind CSS and shadcn/ui (Base UI) frontend for the
[Rust download service](../backend) in the same repository.
The queue, folders, checksums, notes and throughput charts use the real backend.

## Development

Run these commands from `frontend/`. Start the backend with `cargo run` in
`../backend`, then:

```sh
npm ci
npm run dev
```

Open the local address printed by Vite. The development server binds to
`127.0.0.1:5173` and proxies `/api` to `127.0.0.1:3040`.

Use **Add link** to inspect a public link to one file. Select a folder on the
download host, then add it to the queue. The folder picker checks real disk
space, writable access and existing destination names.

The queue shows actual progress, connection counts, failures and a separate
checksum verification phase. Pause/resume applies to active downloads and
verification and repair. A checksum mismatch first attempts automatic repair of
duplicated 32 KiB regions. If repair cannot restore the complete checksum, the
service starts a fresh transfer, with up to two retries. After that, Retry starts
another cycle. Notes are saved
in the backend and survive reloads. Interrupted work is paused after a backend
restart and resumes when requested.

Use the sun, moon and monitor buttons in the header to choose a light, dark or
system theme. The system theme is the default and follows OS appearance changes.
An explicit choice is saved in this browser and synchronized between tabs.

## Built application

Build both components from the repository root with `npm run build`. Run the Rust service with `CLOUDMAIL_WEB_DIR` pointing at this directory's `dist/` output. See the [root README](../README.md) for the complete command.

## Source layout

- `src/components`: download queue, details, add-link flow and speed charts.
- `src/components/ui`: shared shadcn components.
- `src/hooks/use-polling.ts`: requests without overlap and visibility handling.
- `src/lib/api.ts`: JSON transport and server error handling.
- `src/lib/downloads.ts`: download types, labels and formatting.
- `src/lib/destinations.ts`: host folder API adapter.
- `src/lib/speed-history.ts`: merges timestamped backend samples for charts.
- `src/lib/speed-plot.ts`: SVG paths, including gaps for unavailable measurements.
- `tests`: state/formatting edge cases and server-history merging checks.

## Monitoring contract

The backend retains history even when no page is open. The total-speed monitor
requests a full window on opening or period change, then uses `since` to recover
missed samples. Polling stops while details are open or the page is hidden.

| Window | Poll/sample interval |
| --- | ---: |
| Realtime, last 30 seconds | 500 ms |
| 1 minute | 1 s |
| 5 minutes | 2 s |
| 30 minutes | 10 s |

Queue sparklines request per-file one-second samples in batches, independently
of the lower panel. A zero rate means observed idle time; null means no reliable
measurement. The client displays server measurements without synthesizing
transfer data. History resets when the backend restarts; the queue persists.

## Checks

```sh
npm test
npm run typecheck
npm run lint
npm run build
```
