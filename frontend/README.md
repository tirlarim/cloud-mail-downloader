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
- `src/hooks/use-polling.ts`: requests without overlap.
- `src/lib/api.ts`: JSON transport and server error handling.
- `src/lib/downloads.ts`: download types, labels and formatting.
- `src/lib/destinations.ts`: host folder API adapter.
- `src/lib/speed-history.ts`: merges timestamped backend samples for charts.
- `src/lib/speed-plot.ts`: SVG paths, including gaps for unavailable measurements.
- `tests`: state/formatting edge cases and server-history merging checks.

## Monitoring contract

Every period is a live rolling window: 1, 5, or 30 minutes, or 3, 6, 12, or 24
hours. The backend measures transfers every 500 ms even when no page is open.
It retains bounded aggregates with a time-weighted mean and minimum/maximum
rates. The chart keeps the released smooth line and subtle gradient fill.

The total monitor sends its plot width as `maxPoints` (bounded to 64–4096) and
requests a full window on opening, resizing, or period changes.
Active charts request incremental snapshots every 500 ms using
`since`. Each response includes a live partial bucket; the client replaces the
previous provisional tail after the previous response cursor instead of appending it.
Queue sparklines request per-file one-minute snapshots in batches.

History requests and drawing have separate schedules. All charts share one
timer and animation-frame scheduler. Horizontal movement uses
`max(1000 / 30, durationMs * 0.5 / plotWidth)` milliseconds, with no maximum
interval. New measurements trigger an extra draw only when the geometry changes
by at least half a CSS pixel. Motion updates the cached SVG transform without
rendering React on every frame. Reduced-motion preference disables this motion.
Playback stays one second behind the clock to reveal already measured segments
smoothly. The viewport never moves past the last received sample, and snapshot
updates compensate their new geometry anchor before paint. Scheduled deadlines
retain their cadence rather than accumulating an extra animation frame each time.

Charts freeze their time range and show `Paused` when no relevant transfer is
in the `downloading` state, including after completion. The total monitor uses
a small status badge beside its title and keeps the frozen trace at 75% opacity.
Loading and unavailable history have separate messages. The server preserves
the stopped viewport during idle time so refreshing the page restores it.
Per-file traces use the existing
queue status badge instead of text over the line. One final history read
captures the stopped transfer; ongoing history polling and scheduled motion
stop. A downloading transfer at zero bytes per second remains live. Queue
polling continues to detect new transfers. Focus and visibility do not change
application polling, subscriptions, or render cadence. The browser controls
background timer and animation-frame scheduling; incremental snapshots recover
missed measurements. The main chart stops polling while details are open.

A zero rate means observed idle time; null means no reliable measurement. The
client does not synthesize transfer measurements. History resets when the
backend restarts; the queue persists.

## Checks

```sh
npm test
npm run typecheck
npm run lint
npm run build
```
