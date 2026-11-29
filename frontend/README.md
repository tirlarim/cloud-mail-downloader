# Cloud Mail Downloader frontend

React 19, TypeScript, Vite, Tailwind CSS and shadcn/ui (Base UI) frontend for the
[Rust download service](../backend) in the same repository.

## Development

Run these commands from `frontend/`. Start the backend with `cargo run` in
`../backend`, then:

```sh
npm ci
npm run dev
```

Open the local address printed by Vite. The development server binds to
`127.0.0.1:5173` and proxies `/api` to `127.0.0.1:3040`.

See the [development guide](../CONTRIBUTING.md#checks-and-builds) to build and
run both components. The [backend API reference](../backend/README.md#http-api)
describes the settings, queue and speed history the frontend uses.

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

## Checks

```sh
npm test
npm run typecheck
npm run lint
npm run build
```
