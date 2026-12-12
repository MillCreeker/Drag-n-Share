# Drag-n-Share

Share files between devices without storing them on a server. Files stay in the sender's browser; the server only relays
end-to-end encrypted chunks between two browsers while both pages are open.

> This README is the technical documentation of how the app works. Keep it up to date with every change to a broad
> process (architecture, setup, deployment, sessions, transfer, encryption, data model). Minor details don't belong here.

## Architecture

| Part | Tech | Folder | Port |
| --- | --- | --- | --- |
| Web app | Nuxt 4 (Vue 3) + Tailwind, Bun; sources in `web_app/app/` | [web_app/](./web_app/) | 3000 |
| API: sessions, file metadata, JWT | Rust (edition 2024), axum 0.8 | [api/src/api.rs](./api/src/api.rs) | 7878 |
| Transmittor: WebSocket relay | Rust, axum | [api/src/transmittor.rs](./api/src/transmittor.rs) | 7879 |
| Shared Rust code: Redis, JWT, rate limits | Rust | [api/src/lib/](./api/src/lib/) | – |
| State (ephemeral, keys expire) | Valkey (Redis-compatible) | – | 6379 |
| Reverse proxy (host-based routing) | Caddy (locally plain HTTP, in production caddy-docker-proxy with HTTPS) | [caddy/](./caddy/), [deploy/edge/](./deploy/edge/) | 80 / 443 |

| Environment | Web | API | Transmittor |
| --- | --- | --- | --- |
| Local | `http://localhost` | `http://api.localhost` | `ws://trns.localhost` |
| PROD | `https://drag-n-share.com` | `https://api.drag-n-share.com` | `wss://trns.drag-n-share.com` |
| DEV (on hold) | `https://dev.drag-n-share.com` | `https://api-dev.drag-n-share.com` | `wss://trns-dev.drag-n-share.com` |

Configuration comes from environment variables: `DATABASE_PASSWORD`, `JWT_KEY`, `DATABASE_HOST` (default `database`),
`CORS_ORIGIN` (required; the web origin(s) allowed to call the API and open transmittor WebSockets, comma-separated, e.g.
`https://drag-n-share.com`), `RUST_LOG` for the Rust services; `NUXT_PUBLIC_API_URI`, `NUXT_PUBLIC_WS_URI`, `NUXT_PUBLIC_TRNS_URI` for the web app
(read at start, so one build serves every environment).

## Local development

Works the same on Windows, Linux and macOS. Needs [Docker Desktop](https://docs.docker.com/desktop/) (WSL2 backend on
Windows) or Docker Engine with Compose, and a free port 80.

1. Create `.env` with random local secrets (an existing file is kept):
    - Windows (PowerShell): `powershell -ExecutionPolicy Bypass -File .\init-env.ps1`
    - Linux / macOS / Git Bash: `./init-env.sh`
2. `docker compose up --build`
3. Open [http://localhost](http://localhost). Browsers resolve `*.localhost` automatically; other tools may need the
   hostnames in the hosts file.

The source folders are mounted into the containers. `cargo watch` (Rust) and the Nuxt dev server reload on changes; both
poll, because file-change events don't reach containers from Windows folders. The first start compiles all Rust
dependencies (several minutes); later reloads take seconds. `node_modules` lives in a named volume, so after changing
`package.json` remove it once (`docker compose down`, `docker volume rm drag-n-share_web-node-modules drag-n-share_web-nuxt`)
before `docker compose up --build`.

Limitations: host and guest need **separate browsers or profiles** (opening the home page clears the site's storage).
Phones can't test against `http://<LAN-IP>`, because browsers only offer the encryption API on HTTPS or `localhost`.

## Deployment

Run from Git Bash (Windows) or a Linux/macOS shell:

```sh
./deploy.sh prod            # or: dev
./deploy.sh prod --dry-run  # build and list the files, don't push
```

1. **Build** inside Docker ([deploy/Dockerfile.build](./deploy/Dockerfile.build)): static Rust binaries (musl) and the Nuxt
   `.output`. Cargo and Bun caches persist between builds, so a code change only recompiles the app, not its dependencies.
2. **Assemble** the build output with [deploy/runtime/](./deploy/runtime/) (compose file, tiny runtime Dockerfiles, the
   deploy workflow with the environment's hostnames filled in).
3. **Push** it as one fresh commit (force push) to `MillCreeker/drag-n-share-prod` (or `-dev`). No source code, no secrets.
   `prod` requires a clean working tree and a typed confirmation.
4. That repo's GitHub Action (`hostinger/deploy-on-vps`) tells Hostinger to (re)deploy the compose project on the VPS,
   passing hostnames plus `DATABASE_PASSWORD` / `JWT_KEY` from the repo's Actions secrets. The VPS only copies the
   pre-built files into small images.
5. A shared caddy-docker-proxy ([deploy/edge/](./deploy/edge/)) owns ports 80/443, gets certificates automatically and routes
   each hostname to the container with the matching `caddy` label. App stacks publish no ports.
6. Every container has a healthcheck (`GET /` for api/transmittor/web, `PING` for Valkey) and rotated logs (3 × 10 MB).
   Changes to the edge project only apply after redeploying it manually in Docker Manager.

**CI:** [.github/workflows/ci.yml](./.github/workflows/ci.yml) runs `cargo clippy`, `cargo test` and `bun run build` on
every push. Clippy warnings don't fail the build yet.

## Sessions and access

**Host**
1. Dropping or selecting files on the home page calls `POST /session`: the API creates a session with a random name, a
   6-digit access code and a JWT (1 h) identifying the host. One session per IP.
2. Each file's metadata (name, size) is registered with `POST /files/:sessionId`. The file content never leaves the browser
   until someone requests it.
3. The host page shows name and code via `GET /session`. Currently this **generates a new code on every call** (page load,
   refresh, every upload/delete, rename), because only the code's SHA-256 hash is stored.
4. All Redis keys of a session expire 5 minutes after the last prolonging action (rename or file request).

**Guest**
1. Enters the session name → `GET /idForName/:name` → session id.
2. Enters the code → `GET /access/:sessionId` with `Authorization: sha256(code)` → guest JWT. Wrong attempts are rate
   limited per IP.
3. Lists files and starts downloads. Guests can add files too; every participant can act as sender or receiver.

## File transfer

The transfer is asynchronous: both browsers keep a WebSocket to the transmittor (`/session/:sessionId`), and neither
talks to the other directly. Every message carries the JWT. The server holds the state of each transfer in Redis and
drives it forward; each side only reacts to the command it receives.

**S** = sender (has the file), **R** = receiver (requested it).

```
R → server   register                    (both sides do this once; starts a listener for the user)
R → server   request-file                (filename + R's public key)
server → S   acknowledge-file-request    (S finds the file, derives the shared key)
S → server   acknowledge-file-request    (S's public key + number of chunks)
server → R   prepare-for-file-transfer   (R derives the shared key)
R → server   ready-for-file-transfer
loop until the last chunk:
  server → S   send-next-chunk  (chunk n)
  S → server   add-chunk        (encrypted chunk n + IV)
  server → R   add-chunk
  R → server   received-chunk
```

How the server moves data: it doesn't forward messages between sockets directly. A received command is written to Redis
(e.g. the current chunk under `chunk:<requestId>`); each user's listener polls Redis every 100 ms and sends whatever
became due to its own socket. So every chunk passes sender → server → Redis → server → receiver, one chunk (32 KiB) at a
time (stop-and-wait).

On the sender, files are kept in IndexedDB (as base64) and sliced into chunks on request. The receiver appends chunks in
IndexedDB and offers the finished file as a download.

## Encryption

- Each transfer uses an ECDH P-256 key exchange: both sides send their public key through the server (`request-file` /
  `acknowledge-file-request`) and derive the same AES-GCM-256 key. Every chunk is encrypted with a fresh random IV.
- The server only sees public keys and ciphertext. Code: [utils.js](./web_app/app/utils/utils.js),
  [transmittor.js](./web_app/app/utils/transmittor.js).
- Known weaknesses (being fixed): the keys are stored in cookies, which are sent to the web server; public keys aren't
  authenticated, so a malicious relay could swap them.

## Data

All server state lives in Redis and expires; no file content is stored on the server. Keys: [database/README.md](./database/README.md).
HTTP and WebSocket message formats: [api/README.md](./api/README.md).