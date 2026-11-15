# Cloud Mail Downloader

Download files from public Mail.ru Cloud links on macOS. Add a link in your browser, choose where to save the file, and follow its progress. Downloads can be paused and resumed, and completed files are checked against the source checksum.

## Features

- Download up to three files at once by default.
- Pause and resume downloads, with progress and notes saved between sessions.
- Check downloaded files and attempt automatic recovery if verification fails.
- Keep existing files safe from accidental overwrites.
- View speed charts and choose a light, dark or system theme.

## Start the application

The current version is built from source. No prebuilt application downloads have been published yet.

You will need:

- macOS 12.7 or newer.
- Rust 1.96 or newer.
- Node.js 22.12 or newer and npm.
- aria2: `brew install aria2`.

Download or clone this repository. In its root folder, run:

```sh
npm run setup
npm run build
cd backend
CLOUDMAIL_WEB_DIR=../frontend/dist ./target/release/cloud-mail-downloader
```

Open **http://127.0.0.1:3040** in your browser. Keep the terminal running while using the application.

## Download a file

1. Click **Add link**.
2. Paste a public Mail.ru Cloud link to a single file and click **Check link**.
3. Click **Choose folder** and select where to save it.
4. Click **Add to queue**.

The application downloads the file, verifies it, and marks it **Completed** when the checks pass. You can pause and resume transfers from the queue. Open a download's details to view its progress or add a note.

Files are saved on the computer running the application. The folder picker includes that computer's home folder and mounted volumes. Folder links and private shares that require sign-in are not supported.

## Stop and restart

Press **Ctrl+C** in the terminal to stop the application. Closing the browser tab alone does not stop downloads.

To start it again, run these commands from the repository root:

```sh
cd backend
CLOUDMAIL_WEB_DIR=../frontend/dist ./target/release/cloud-mail-downloader
```

Previously active downloads return as **Paused**; use **Resume** to continue them. Queue data, notes and recovery backups are stored under `backend/data/` by default. Start from the same folder to keep using that queue.

## More information

- [Configuration and download guarantees](backend/README.md)
- [How checksum recovery works](backend/docs/recovery.md)
- [Development and testing](CONTRIBUTING.md)
