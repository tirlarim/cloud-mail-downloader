# TODO

## Realtime speed charts

- [x] Use rolling windows of 1, 5, and 30 minutes and 3, 6, 12, and 24 hours.
- [x] Calculate render cadence from the selected duration and plot width, with no maximum interval; redraw visible data changes immediately.
- [x] Separate server measurements, incremental history requests, and chart rendering.
- [x] Retain bounded server aggregates with weighted averages, extrema, missing intervals, and a live partial bucket.
- [x] Freeze inactive charts with a compact Paused header badge and stop their scheduled work.
- [x] Roll back focus and visibility throttling so window transitions do not restart charts or polling.
- [x] Keep a continuous buffered viewport across snapshots without revealing unmeasured time.
- [x] Preserve frozen history across page reloads during idle time and distinguish unavailable history from loading.
- [x] Share scheduling across total and per-file charts and preserve keyboard inspection.
- [x] Preserve the released chart line and gradient fill without an extrema envelope.
- [x] Update monitoring documentation and pass local tests, lint, and builds.

Verified locally with frontend tests, TypeScript, ESLint, Rust tests, fmt, clippy, and production builds. Browser checks used synthetic data and covered pause/resume, period selection, keyboard inspection, mobile layout, focus, visibility, reduced motion, and visible changes on long windows.
