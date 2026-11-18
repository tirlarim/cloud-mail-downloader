use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    File,
    Directory,
}

#[derive(Debug, PartialEq)]
enum Location {
    File(PathBuf),
    Directory(PathBuf),
}

fn location(save_path: &Path, save_directory: &Path, target: Target) -> Result<Location> {
    let directory = save_directory
        .canonicalize()
        .context("The download folder is unavailable")?;
    ensure!(directory.is_dir(), "The download folder is not a directory");
    if matches!(target, Target::File) {
        ensure!(
            save_path.is_absolute()
                && save_path
                    .parent()
                    .context("Invalid download path")?
                    .canonicalize()?
                    == directory,
            "The file is outside its download folder"
        );
        match std::fs::symlink_metadata(save_path) {
            Ok(info) if info.is_file() => return Ok(Location::File(save_path.to_owned())),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Cannot access the downloaded file"),
        }
    }
    Ok(Location::Directory(directory))
}

fn command(location: &Location) -> Command {
    let mut command = Command::new("/usr/bin/open");
    match location {
        Location::File(path) => {
            command.arg("-R").arg(path);
        }
        // Select Finder explicitly so an application bundle is opened as a folder.
        Location::Directory(path) => {
            command.args(["-b", "com.apple.finder"]).arg(path);
        }
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

pub async fn reveal(save_path: PathBuf, save_directory: PathBuf, target: Target) -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "Finder is only available on macOS"
    );
    let location =
        tokio::task::spawn_blocking(move || location(&save_path, &save_directory, target))
            .await??;
    let output = tokio::time::timeout(Duration::from_secs(5), command(&location).output())
        .await
        .context("Finder did not respond")?
        .context("Cannot open Finder")?;
    ensure!(
        output.status.success(),
        "Cannot open Finder: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_revealed_and_missing_files_fall_back_to_their_folder() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = root.path().canonicalize()?;
        let file = directory.join("file with 'quotes' and spaces.dmg");
        std::fs::write(&file, b"fixture")?;
        assert_eq!(
            location(&file, &directory, Target::File)?,
            Location::File(file.clone())
        );
        assert_eq!(
            location(&file, &directory, Target::Directory)?,
            Location::Directory(directory.clone())
        );
        std::fs::remove_file(&file)?;
        assert_eq!(
            location(&file, &directory, Target::File)?,
            Location::Directory(directory.clone())
        );
        std::os::unix::fs::symlink("absent", &file)?;
        assert_eq!(
            location(&file, &directory, Target::File)?,
            Location::Directory(directory.clone())
        );
        assert!(location(&file, &directory.join("absent"), Target::Directory).is_err());
        assert!(location(Path::new("/different/file"), &directory, Target::File).is_err());
        Ok(())
    }

    #[test]
    fn finder_commands_preserve_paths_as_single_arguments_and_never_open_files() {
        let file = PathBuf::from("/downloads/file 'name'; $(touch example).app");
        let reveal = command(&Location::File(file.clone()));
        assert_eq!(reveal.as_std().get_program(), "/usr/bin/open");
        assert_eq!(
            reveal.as_std().get_args().collect::<Vec<_>>(),
            [std::ffi::OsStr::new("-R"), file.as_os_str()]
        );
        let open = command(&Location::Directory(file.clone()));
        assert_eq!(
            open.as_std().get_args().collect::<Vec<_>>(),
            [
                std::ffi::OsStr::new("-b"),
                std::ffi::OsStr::new("com.apple.finder"),
                file.as_os_str()
            ]
        );
    }
}
