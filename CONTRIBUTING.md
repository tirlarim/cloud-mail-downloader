# Development

The repository contains the React and TypeScript interface in `frontend/` and the Rust service in `backend/`. Run the commands below from the repository root.

Install the requirements listed in the [README](README.md). Python 3 is also needed for the local integration-test fixture.

## Development servers

Install frontend dependencies:

```sh
npm run setup
```

Start the backend in one terminal:

```sh
npm run dev:backend
```

Start the frontend in another terminal:

```sh
npm run dev
```

Open `http://127.0.0.1:5173`. Vite proxies `/api` requests to `http://127.0.0.1:3040`.

Stop the development backend before starting the built application on the same port.

## Checks and builds

```sh
npm test
npm run lint
npm run typecheck
npm run build
```

Regular tests use generated data and a loopback HTTP fixture. They do not contact Mail.ru or download user files. The optional live recovery test requires a file and link supplied by the person running it.

Build outputs are stored in `frontend/dist/` and `backend/target/release/`.

## Component documentation

- [Frontend structure and monitoring](frontend/README.md)
- [Backend configuration and HTTP API](backend/README.md)
- [Test coverage and the optional live test](backend/TESTING.md)
- [Checksum recovery](backend/docs/recovery.md)
