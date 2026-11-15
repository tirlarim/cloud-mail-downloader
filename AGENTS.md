# Repository instructions

- The React frontend is in `frontend/` and the Rust service is in `backend/`.
- Use English for committed code and documentation. Keep focused Git commits.
- Keep `master` as the default branch.
- Run builds and checks locally. Do not add hosted CI unless requested.
- Keep deployment, service-installation and personal infrastructure scripts outside this repository.
- Do not commit machine names, personal paths, private links, credentials or local operational settings.
- This project uses ordinary filesystem cleanup in application code and tests.
- Do not push without a user request.
- Keep GitHub Releases concise using `.github/RELEASE_TEMPLATE.md`: centered app logo and build metadata, a direct-download table, and Getting started. Do not add sections after Getting started or attach checksum files. Include only available platforms.
- Publish macOS downloads separately for Intel `x86_64` and Apple Silicon `arm64`, with one download-table row per architecture.
