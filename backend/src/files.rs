use crate::{
    model::{Download, RemoteFile},
    provider::validate_name,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub fn workspace(job: &Download) -> PathBuf {
    PathBuf::from(format!("{}.download", job.save_path))
}
pub fn part(job: &Download) -> PathBuf {
    workspace(job).join("download.part")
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
    file.sync_all()?;
    File::open(&root)?.sync_all()?;
    File::open(&job.save_directory)?.sync_all()?;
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
    // Validate both entries before deleting either. A persisted restart marker
    // makes this operation safe to repeat if the process exits between removals.
    let paths = [part(job), workspace(job).join("download.part.aria2")];
    for path in &paths {
        regular(path)?;
    }
    for path in paths {
        if regular(&path)? {
            fs::remove_file(path)?;
        }
    }
    File::open(workspace(job))?.sync_all()?;
    Ok(())
}
pub fn finalize(job: &Download) -> Result<()> {
    check_workspace(job)?;
    let destination = Path::new(&job.save_path);
    if regular(destination)? {
        ensure!(
            same_file(&part(job), destination)?,
            "The destination already exists; verified partial data has been preserved"
        );
    } else {
        fs::hard_link(part(job), destination)
            .context("Cannot publish the verified file; partial data has been preserved")?;
    }
    File::open(&job.save_directory)?.sync_all()?;
    Ok(())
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
        same_file(&part(job), Path::new(&job.save_path))?,
        "The final file does not belong to this download; staging has been preserved"
    );
    fs::remove_dir_all(workspace(job))?;
    Ok(())
}
