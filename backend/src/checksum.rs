use anyhow::{Result, ensure};
use sha1::{Digest, Sha1};
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio_util::sync::CancellationToken;

// Mail.ru: data padded to 20 bytes, or SHA1("mrCloud" || data || decimal length).
// Cross-checked with the native app vectors and rclone/backend/mailru/mrhash.
pub fn verify(
    path: &Path,
    size: u64,
    expected: &str,
    cancel: &CancellationToken,
    checked: &Arc<AtomicU64>,
) -> Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.len() == size,
        "File size does not match; partial data has been preserved"
    );
    let digest = digest_reader(&mut file, size, cancel, checked)?;
    if !digest.eq_ignore_ascii_case(expected) {
        tracing::warn!(expected, actual = %digest, "Checksum mismatch");
    }
    ensure!(digest.eq_ignore_ascii_case(expected), "Checksum mismatch.");
    crate::files::sync(&file)?;
    Ok(())
}

pub(crate) fn digest_reader(
    reader: &mut impl Read,
    size: u64,
    cancel: &CancellationToken,
    checked: &AtomicU64,
) -> Result<String> {
    let mut hash = Sha1::new();
    hash.update(b"mrCloud");
    let mut small = [0u8; 20];
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut count = 0u64;
    loop {
        ensure!(!cancel.is_cancelled(), "Verification paused");
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        ensure!(count + n as u64 <= size, "File changed during verification");
        if size <= 20 {
            small[count as usize..count as usize + n].copy_from_slice(&buffer[..n]);
        } else {
            hash.update(&buffer[..n]);
        }
        count += n as u64;
        checked.store(count, Ordering::Relaxed);
    }
    ensure!(count == size, "File changed during verification");
    let bytes = if size <= 20 {
        small.to_vec()
    } else {
        hash.update(size.to_string().as_bytes());
        hash.finalize().to_vec()
    };
    Ok(bytes.iter().map(|b| format!("{b:02X}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_mailru_vectors() {
        for (size, expected) in [
            (0, "0000000000000000000000000000000000000000"),
            (1, "6100000000000000000000000000000000000000"),
            (20, "6161616161616161616161616161616161616161"),
            (21, "17EA5D5D2C6EF923CA45E14E5F226F80384C86B2"),
            (8388611, "DF13C1816F12A2AD723D616A663582B5943999F9"),
        ] {
            assert_eq!(
                digest_reader(
                    &mut std::io::repeat(b'a').take(size),
                    size,
                    &CancellationToken::new(),
                    &AtomicU64::new(0)
                )
                .unwrap(),
                expected
            );
        }
    }
    #[test]
    fn cancelled_and_truncated_reads_fail() {
        let token = CancellationToken::new();
        token.cancel();
        assert!(digest_reader(&mut &b"abc"[..], 3, &token, &AtomicU64::new(0)).is_err());
        assert!(
            digest_reader(
                &mut &b"abc"[..],
                4,
                &CancellationToken::new(),
                &AtomicU64::new(0)
            )
            .is_err()
        );
    }
}
