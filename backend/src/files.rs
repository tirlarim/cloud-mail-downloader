use crate::{
    model::{Download, RemoteFile},
    provider::validate_name,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

/// Records a publication by rename, used where hard links are unavailable.
const PUBLICATION: &str = "publish.json";

pub fn workspace(job: &Download) -> PathBuf {
    PathBuf::from(format!("{}.download", job.save_path))
}
pub fn part(job: &Download) -> PathBuf {
    workspace(job).join("download.part")
}
fn unsupported(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EOPNOTSUPP))
}
/// Flushes a file or directory to stable storage. macOS SMB mounts reject the
/// `F_FULLFSYNC` request that `sync_all` makes; use a plain `fsync` there.
pub(crate) fn sync(file: &File) -> Result<()> {
    match file.sync_all() {
        Ok(()) => Ok(()),
        Err(error) if unsupported(&error) => {
            if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error().into())
            }
        }
        Err(error) => Err(error.into()),
    }
}
fn sync_directory(path: &Path) -> Result<()> {
    sync(&File::open(path)?)
}
#[derive(Serialize, Deserialize, PartialEq)]
struct Identity {
    id: String,
    remote: RemoteFile,
}
fn identity(job: &Download) -> Identity {
    Identity {
        id: job.id.clone(),
        remote: job.remote.clone(),
    }
}
pub fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            ensure!(
                info.is_file() && !info.file_type().is_symlink(),
                "Expected a regular file: {}",
                path.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
pub fn check_workspace(job: &Download) -> Result<()> {
    let root = workspace(job);
    let info = fs::symlink_metadata(&root).context("The download workspace is missing")?;
    ensure!(
        info.is_dir() && !info.file_type().is_symlink(),
        "The download workspace must be a directory, not a symbolic link"
    );
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join("identity.json"))?;
    let saved: Identity = serde_json::from_reader(file)?;
    ensure!(
        saved == identity(job),
        "The partial data belongs to a different download; preserved for recovery"
    );
    regular(&root.join("download.part"))?;
    regular(&root.join("download.part.aria2"))?;
    regular(&root.join(PUBLICATION))?;
    Ok(())
}
pub fn create_workspace(job: &Download) -> Result<()> {
    let root = workspace(job);
    fs::create_dir(&root).context("The download destination is already in use")?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(root.join("identity.json"))?;
    serde_json::to_writer(&mut file, &identity(job))?;
    sync(&file)?;
    sync_directory(&root)?;
    sync_directory(Path::new(&job.save_directory))?;
    Ok(())
}
pub fn ensure_resumable(job: &Download) -> Result<()> {
    check_workspace(job)?;
    ensure!(
        !regular(Path::new(&job.save_path))?,
        "The destination file already exists"
    );
    if regular(&part(job))? && fs::metadata(part(job))?.len() > 0 {
        ensure!(
            regular(&workspace(job).join("download.part.aria2"))?,
            "The segment map is missing; partial data has been preserved"
        );
    }
    Ok(())
}
pub fn same_file(left: &Path, right: &Path) -> Result<bool> {
    if !regular(left)? || !regular(right)? {
        return Ok(false);
    }
    let a = fs::metadata(left)?;
    let b = fs::metadata(right)?;
    Ok(a.dev() == b.dev() && a.ino() == b.ino())
}
pub fn reset_corrupt_transfer(job: &Download) -> Result<()> {
    check_workspace(job)?;
    ensure!(
        job.restart_required,
        "This download has not been marked for a fresh transfer"
    );
    ensure!(
        !Path::new(&job.save_path).try_exists()? && fs::symlink_metadata(&job.save_path).is_err(),
        "The destination already exists; cannot restart the download"
    );
    // Validate every entry before deleting any. A persisted restart marker
    // makes this operation safe to repeat if the process exits between removals.
    let paths = [
        part(job),
        workspace(job).join("download.part.aria2"),
        workspace(job).join(PUBLICATION),
    ];
    for path in &paths {
        regular(path)?;
    }
    for path in paths {
        if regular(&path)? {
            fs::remove_file(path)?;
        }
    }
    sync_directory(&workspace(job))?;
    Ok(())
}
/// Reads a small regular file without following a final symbolic link.
/// Larger files are not application-owned markers and return `None`.
fn read_marker(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    if !regular(path)? {
        return Ok(None);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if file.metadata()?.len() > limit {
        return Ok(None);
    }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data)?;
    Ok(Some(data))
}
#[derive(Serialize, Deserialize)]
struct Publication {
    token: String,
}
fn publication_token(job: &Download) -> Result<Option<String>> {
    read_marker(&workspace(job).join(PUBLICATION), 4096)?
        .map(|data| Ok(serde_json::from_slice::<Publication>(&data)?.token))
        .transpose()
}
/// Whether the final name holds this job's reservation, created before the
/// verified data is renamed over it.
fn reserved(job: &Download) -> Result<bool> {
    let Some(token) = publication_token(job)? else {
        return Ok(false);
    };
    Ok(regular(&part(job))?
        && read_marker(Path::new(&job.save_path), token.len() as u64)?.as_deref()
            == Some(token.as_bytes()))
}
/// Whether a rename-based publication of the verified data has completed.
pub fn published_by_rename(job: &Download) -> Result<bool> {
    let Some(token) = publication_token(job)? else {
        return Ok(false);
    };
    let destination = Path::new(&job.save_path);
    Ok(!regular(&part(job))?
        && regular(destination)?
        && fs::metadata(destination)?.len() == job.remote.total_bytes
        && read_marker(destination, token.len() as u64)?.as_deref() != Some(token.as_bytes()))
}
/// Publishes verified data where hard links are unsupported (exFAT, FAT and
/// SMB on macOS). Exclusive rename is unavailable there too, so a reservation
/// claims the final name first and the rename replaces only that reservation.
/// The publication record lets an interrupted attempt resume safely.
pub(crate) fn publish_by_rename(job: &Download) -> Result<()> {
    let destination = Path::new(&job.save_path);
    let token = format!(
        "cloud-mail-downloader reservation {} {}\n",
        job.id,
        uuid::Uuid::new_v4()
    );
    let record = workspace(job).join(PUBLICATION);
    regular(&record)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&record)?;
    serde_json::to_writer(
        &mut file,
        &Publication {
            token: token.clone(),
        },
    )?;
    sync(&file)?;
    sync_directory(&workspace(job))?;
    let mut reservation = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(destination)
        .context("The destination already exists; verified partial data has been preserved")?;
    reservation.write_all(token.as_bytes())?;
    sync(&reservation)?;
    drop(reservation);
    sync_directory(Path::new(&job.save_directory))?;
    fs::rename(part(job), destination)
        .context("Cannot publish the verified file; partial data has been preserved")?;
    Ok(())
}
pub fn finalize(job: &Download) -> Result<()> {
    check_workspace(job)?;
    let destination = Path::new(&job.save_path);
    if regular(destination)? {
        if !same_file(&part(job), destination)? && !published_by_rename(job)? {
            ensure!(
                reserved(job)?,
                "The destination already exists; verified partial data has been preserved"
            );
            fs::rename(part(job), destination)
                .context("Cannot publish the verified file; partial data has been preserved")?;
        }
    } else {
        match fs::hard_link(part(job), destination) {
            Ok(()) => {}
            Err(error) if unsupported(&error) => publish_by_rename(job)?,
            Err(error) => {
                return Err(anyhow::Error::new(error)
                    .context("Cannot publish the verified file; partial data has been preserved"));
            }
        }
    }
    sync_directory(Path::new(&job.save_directory))
}
pub fn validate_destination(directory: &str, remote: &RemoteFile) -> Result<(PathBuf, u64)> {
    validate_name(&remote.name)?;
    let directory = fs::canonicalize(directory).context("The destination folder is unavailable")?;
    ensure!(directory.is_dir(), "Choose a directory");
    let available = fs2::available_space(&directory)?;
    ensure!(
        available >= remote.total_bytes,
        "Not enough space on this volume"
    );
    let destination = directory.join(&remote.name);
    ensure!(
        !destination.try_exists()?
            && fs::symlink_metadata(&destination).is_err()
            && fs::symlink_metadata(format!("{}.download", destination.display())).is_err(),
        "The destination is already in use"
    );
    ensure_writable(&directory)?;
    Ok((directory, available))
}

pub(crate) fn ensure_writable(directory: &Path) -> Result<()> {
    // Test actual write access and remove the temporary probe immediately.
    let probe = directory.join(format!(".cloudmail-write-{}", uuid::Uuid::new_v4()));
    File::create_new(&probe).context("This folder is read-only")?;
    fs::remove_file(&probe)?;
    Ok(())
}
pub fn prepare_redownload(job: &Download) -> Result<()> {
    validate_name(&job.remote.name)?;
    let directory =
        fs::canonicalize(&job.save_directory).context("The destination folder is unavailable")?;
    ensure!(
        Path::new(&job.save_directory).join(&job.remote.name) == Path::new(&job.save_path),
        "The download destination does not match the saved file"
    );
    ensure!(
        !regular(Path::new(&job.save_path))?,
        "The destination file already exists"
    );
    ensure!(
        fs2::available_space(&directory)? >= job.remote.total_bytes,
        "Not enough space on this volume"
    );
    match fs::symlink_metadata(workspace(job)) {
        // A crash after publication can leave the job's owned staging behind.
        // The durable restart marker clears it before a new transfer starts.
        Ok(_) => check_workspace(job),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => create_workspace(job),
        Err(error) => Err(error.into()),
    }
}
pub fn cleanup_staging(job: &Download) -> Result<()> {
    check_workspace(job)?;
    ensure!(
        same_file(&part(job), Path::new(&job.save_path))? || published_by_rename(job)?,
        "The final file does not belong to this download; staging has been preserved"
    );
    fs::remove_dir_all(workspace(job))?;
    Ok(())
}
