# Testing

All regular checks use local synthetic data. They do not contact Mail.ru or require personal download links.

From the repository root:

```sh
npm run setup
npm test
npm run lint
npm run typecheck
npm run build
```

The Rust integration tests need `aria2c` on PATH and Python 3. They create temporary files and a loopback HTTP server. On macOS, one test also creates small exFAT and FAT disk images with `hdiutil`, mounts them without showing them in Finder and detaches them afterward.

## Coverage

- Mail.ru checksum vectors, including empty files and boundary sizes.
- Bounded HTTP ranges, multiple connections, pause/resume and service restart.
- aria2 crashes and hangs during a transfer, pausing after a crash and the restart limit.
- Connection loss, conflicting destination files and verified publication.
- Publication on exFAT and FAT volumes without hard links, including restarts
  after the name is reserved or the file is moved.
- SQLite queue recovery and Host, Origin and JSON request guards.
- Finder local-connection guards, stored-path selection, missing-file fallback
  and shell-free command arguments. Automated tests do not launch Finder.
- Missing completed files at startup and during runtime, including empty files,
  moved files, explicit fresh downloads and destination/staging conflicts.
- Speed history, unavailable measurements and frontend progress formatting.
- Unaligned duplicated regions, constant runs, repair budgets and cancellation.
- Recovery rejection for unstable responses, source changes, symlinks, shared files and invalid ownership.
- Full-file checksum verification before and after repairs, backup retention and bounded fresh-transfer retries.

## Optional live recovery test

The ignored live test contacts Mail.ru. Supply your own public single-file link and a verified local copy of the same file. The file must be at least 4 MiB and contain nonrepeated bytes in the region selected by the test. The test damages only a temporary copy and verifies its repair. It reads the supplied original without changing it.

```sh
cd backend
export CLOUDMAIL_RECOVERY_FIXTURE=/path/to/verified-file
export CLOUDMAIL_RECOVERY_LINK=https://cloud.mail.ru/public/example/file
cargo test --locked live_mailru_repair_of_a_damaged_local_copy -- --ignored --nocapture
```

Replace the example link with your own. Do not commit real links, file names, downloaded content, queue databases, recovery manifests or test recordings.
