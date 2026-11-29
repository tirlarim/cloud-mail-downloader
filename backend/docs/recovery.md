# Checksum recovery

When a downloaded file fails its Mail.ru checksum, Cloud Mail Downloader can
repair one known corruption pattern where the preceding 32 KiB is repeated in
place of the expected data. This repair applies to any file format.

The service stops the download before inspecting the partial file and checks
that the source still matches its saved name, size and checksum. It fetches
small ranges from the source and tests the proposed replacements against the
checksum of the whole file before changing any bytes. It backs up the original
bytes, applies the replacements and verifies the file again before publishing
it.

If repair fails, the service can retry the full download up to twice. A change
in the source or a conflict with local files stops the job and preserves the
partial data.

Pausing or restarting the service interrupts repair. When you resume the job,
the service checks the partial file again before continuing. Repair backups
remain under `recovery/` in the [service data directory](../README.md#configuration).
