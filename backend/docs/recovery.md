# Checksum recovery

A supported corruption pattern repeats the preceding 32,768 bytes in place of the expected data. Candidate regions can start at arbitrary byte offsets. A repeated region alone does not establish corruption; the complete source checksum must match after repair.

## Recovery for arbitrary file formats

Duplicated-region detection does not require an archive or any other file format. The automatic repair stage follows
this procedure:

1. Retain the owned staging file after a checksum mismatch and stop its writer.
   Revalidate the source identity, exact size and expected Mail.ru checksum.
2. Scan with bounded buffers for long runs where bytes equal those 32,768 bytes
   earlier. Use 64-byte anchors sampled every 4 KiB to locate candidates, then
   extend exact comparisons to refine their byte boundaries. Include unaligned starts and
   chunk-boundary overlaps; avoid a Python loop over every byte of a large file.
3. Treat repeats as candidates only. Zeros and other legitimate repeated content
   occur in ordinary files. Check nonconstant candidates first. Probe the trailing
   edges of constant runs, including zeros, only if ordinary candidates do not
   restore the full checksum. Fetch fresh bounded ranges for candidates, validate
   the response framing and compare its bytes with disk. Consistent repeated
   requests or independent servers improve confidence but do not replace the
   final checksum.
4. Accumulate a repair plan and calculate the full Mail.ru checksum over a virtual
   file with the candidate replacements overlaid. This works for arbitrary binary
   data and can establish whether the complete plan restores the expected file
   before modifying it.
5. Persist backups and repair metadata outside staging, verify ownership and that
   the original bytes have not changed, then apply only the planned ranges. Check
   the resulting on-disk file against the complete Mail.ru checksum before
   publishing it as completed. Never repair a file with an active download writer.
6. Bound repair requests, iterations and backup size per attempt. If the pattern does not
   explain all corruption or the full checksum still differs, preserve diagnostic
   evidence and fall back to the bounded fresh-transfer policy.

The 32 KiB pattern is a useful observed signature, not a guarantee about every
future failure. The repair stage runs before fresh-transfer retry deletes the
failed partial file and segment map. Source changes must stop recovery rather
than mix revisions.

## Implementation status

Automatic repair is implemented in `src/recovery`: a streaming detector, bounded
HTTP range retrieval, virtual-file checksum validation, durable patch backups and
on-disk checksum verification. Automatic repair has no ZIP dependency.

The detector retains at most 64 ordinary candidates and 16 constant-run candidates.
Each requested range is at most 65,664 bytes. An attempt allows at most 192 range
attempts, 8 MiB of requested range bodies and 120 seconds spent waiting on range
requests. Local checksum passes do not consume that time budget. Each attempt
allows at most three redirects, restricted to trusted HTTPS Mail.ru download hosts.
Patches total at most 4 MiB per attempt; backup storage contains both original and
replacement bytes plus a manifest. Scans and checksum passes use bounded buffers;
their duration depends on disk speed and file size. Long constant runs are probed
at their trailing edges, so corruption hidden inside an otherwise legitimate long
constant region may require a fresh transfer.

Cancellation waits for all file workers before allowing resume or another writer.
A service restart pauses interrupted recovery. The next resume rechecks staging;
only the full verified checksum permits publication. Backups remain under
`data/recovery/<job-id>/<attempt-id>/` after normal staging cleanup.

When recovery is unavailable or the complete replacement plan does not match the
expected checksum, the existing policy permits two automatic fresh-transfer
retries. Filesystem/ownership conflicts and changed source identity stop the job
without deleting its staging data. A repair can require multiple local reads of
the file; the transfer budget concerns small repair ranges, not those disk reads.

ZIP diagnostics must stop on premature end-of-stream or output exceeding the
advertised uncompressed size. Continuing to feed an already-finished zlib decoder
can accumulate unused data and consume excessive memory on a damaged stream.
