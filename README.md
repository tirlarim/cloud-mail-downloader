# Cloud Mail Downloader

Download files from public Mail.ru Cloud links on macOS. Add a link in your browser, choose where to save the file, and follow its progress. Downloads can be paused and resumed, and completed files are checked against the source checksum.

## Features

- Download up to three files at once by default.
- Pause and resume downloads, with progress and notes saved between sessions.
- Check downloaded files and attempt automatic recovery if verification fails.
- Detect deleted or moved downloads and remove their entries from the history.
- Keep existing files safe from accidental overwrites.
- View speed charts and choose a light, dark or system theme.

## Start the application

1. Open [Releases](https://github.com/tirlarim/cloud-mail-downloader/releases/latest) and choose the DMG for your Mac: **arm64** for Apple Silicon or **x86_64** for Intel. In **Apple menu → About This Mac**, Apple Silicon models show a **Chip** field (Apple M1, M2 or newer); Intel models show an **Intel processor**.
2. Open the DMG and drag **Cloud Mail Downloader** to **Applications**.
3. Open **Cloud Mail Downloader** from **Applications**. The download page opens in your browser.

Both downloads require macOS 12.7 or newer and include everything needed; no terminal commands or separate tools are required.

This first release is not notarized by Apple. If macOS blocks it, first try opening the app, then use **System Settings → Privacy & Security → Open Anyway**. See [Apple's instructions](https://support.apple.com/en-us/102445).

Windows and Linux packages are not available in this release. To build from source, see [Development](CONTRIBUTING.md).

## Download a file

1. Click **Add link**.
2. Paste a public Mail.ru Cloud link to a single file and click **Check link**.
3. Confirm the default folder or click **Choose folder** to select where to save the file.
4. Click **Add to queue**.

The application downloads the file, verifies it, and marks it **Completed** when the checks pass. You can pause and resume transfers from the queue. Open a download's details to view its progress or add a note.

If a completed file is deleted or moved, its status changes to **File missing**. The application checks saved files when it starts and every two seconds while running. Use the **Missing** filter to find these entries. In **Action**, click the download icon to download the file again to the same folder, or the trash icon to remove its history entry. The saved verification result stays unchanged until a new download starts. Downloading again keeps the entry and its note, and never overwrites an existing file.

If you enter the same link and destination again in **Add link**, choose **Download again** to reuse the missing file’s queue entry.

Files are saved on the computer running the application. The folder picker includes that computer's home folder and mounted volumes. Folder links and private shares that require sign-in are not supported.

On a local Mac, click **Save path** in the download details to show the file in Finder, or **Save directory** to open its folder. If the file is missing, its folder opens instead. When Finder is unavailable or the page is accessed remotely, clicking a path copies it.

## Settings

Open **Settings** using the gear icon. Choose a default download folder to use in **Add link**. Reset the folder to choose a location for each new file. You can also change the folder for a single download in **Add link**.

**Maximum active tasks** includes transfers, verification, and repair. Choose **Unlimited** to remove the app's task limit. If you lower the limit, active tasks continue and new tasks wait for a slot. **Max connections per file** applies to new downloads. Small files can use a single connection. Use **Appearance** to choose the system, light, or dark theme. The app also remembers the period you select on the speed chart.

Use **Reset** to restore one field or **Reset all** to restore the defaults in the dialog. Click **Save settings** to apply changes and keep the dialog open. Click **Close** to exit after saving, or **Cancel** to discard pending changes.

In **Advanced**, turn off **Pause speed chart when idle** to keep the total speed chart moving between downloads.

## Stop and restart

Keep the app running while downloading. Closing the browser tab or the app's window leaves downloads running. Click **Open Downloads** in the app to return to the queue.

To stop downloads, choose **Cloud Mail Downloader → Quit Cloud Mail Downloader** or press **⌘Q** while the app is active. Open the app again from **Applications** to restart it.

Previously active downloads return as **Paused**; use **Resume** to continue them. Downloaded files stay in the folders you selected.

The packaged app stores its queue, notes and recovery backups in `~/Library/Application Support/Cloud Mail Downloader/Web/data`. They remain when you update the app.

## More information

- [Configuration and download guarantees](backend/README.md)
- [How checksum recovery works](backend/docs/recovery.md)
- [Development and testing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

The project source is licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE). See the project’s [copyright notice](NOTICE). The [bundled third-party components](packaging/macos/THIRD_PARTY.md) have their own licenses.
