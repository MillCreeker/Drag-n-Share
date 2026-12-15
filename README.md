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
`CLIENT_IP_SOURCE` (`RightmostXForwardedFor` behind Caddy, default `ConnectInfo`), `CORS_ORIGIN` (required; the web origin(s) allowed to call the API and open transmittor WebSockets, comma-separated, e.g.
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

Host and guest of the **same** session need separate browsers or profiles: the JWT cookie is per session, so a second
tab would act as the host. Phones can't test against
`http://<LAN-IP>`, because browsers only offer the encryption API on HTTPS or `localhost`.

## Deployment

**Windows, one step:** `powershell -NoProfile -ExecutionPolicy Bypass -File .\deploy.ps1` (or the VS Code task "Deploy to PROD").
It asks for a commit message, commits and pushes your changes, then runs `deploy.sh prod` in Git Bash. Add `-DryRun`
to only build. Needs Docker Desktop running and Git for Windows.

Directly from Git Bash (Windows) or a Linux/macOS shell:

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
every push. Clippy warnings don't fail the build yet. The API integration tests (`#[ignore]`, in
[api.rs](./api/src/api.rs)) need a Valkey: CI starts one; locally run them against the dev stack with
`cargo test -- --include-ignored` and `DATABASE_HOST`/`DATABASE_PASSWORD` set.

## Sessions and access

**Host**
1. Dropping or selecting files on the home page calls `POST /session`: the API creates a session with a random name, a
   per-session code secret and a JWT (1 h) identifying the host. Limit: 10 new sessions per client IP per hour (429 with
   `Retry-After`). The client IP comes from the proxy's `X-Forwarded-For` (`CLIENT_IP_SOURCE`).
2. Each file's metadata (name, size) is registered with `POST /files/:sessionId`. The file content never leaves the browser
   until someone requests it.
3. The host page reads name and code via `GET /session` (read-only). The 6-digit code is derived from the code secret and
   the current minute, so it **rotates every minute** without a background job; the previous minute's code is still
   accepted (grace period). `POST /session/:id/code` replaces the secret immediately ("new code" button).
4. Rename (`PUT /session/:id`): 1–32 letters, digits, spaces or `-`; names are unique and match case-insensitively.
5. While a host or guest page is open it calls `POST /session/:id/keepalive` every minute: this extends the session and
   returns a fresh JWT, so access lasts as long as the session. All keys of a session expire 5 minutes after the last
   keep-alive or other prolonging action; `DELETE /session/:id` removes them all immediately.

**Guest**
1. Enters the session name → `GET /idForName/:name` → session id.
2. Enters the code → `GET /access/:sessionId` with `Authorization: <6 digits>` → guest JWT. Limits: 5 wrong codes per IP
   and session per minute (then 429 with `Retry-After`); 20 wrong codes per session within 10 minutes (from any IPs)
   replace the code secret, and the host page shows that this happened.
3. Lists files and starts downloads. Guests can add files too; every participant can act as sender or receiver.

**Browser storage:** JWTs are stored per session (cookie `jwt-<sessionId>`); `host-session` lets the home page send a
returning host back to their session. Shared files and received chunks are kept in IndexedDB under `<sessionId>/…` and
removed when the session ends. Nothing is wiped globally, so several tabs/sessions in one browser work side by side.

## File transfer

Both browsers keep a WebSocket to the transmittor (`/session/:sessionId`); neither talks to the other directly. Control
messages are JSON text frames, file chunks are binary frames. The transmittor keeps each transfer in memory (sender
socket, receiver socket, number of chunks) and forwards chunks straight from one socket to the other; nothing passes
through Redis.

**S** = sender (has the file), **R** = receiver (requested it).

```
S, R → server   register                    (once per socket)
R → server      request-file                (filename + R's public key)
server → R      transfer-started            (the new transfer id)
server → S      file-requested              (to the file owner's newest socket in the session)
S → server      accept                      (S's public key, size, number of chunks)
server → R      file-accepted
S → R           binary chunks, up to 16 in flight (4 MiB)
R → S           ack per chunk that is decrypted and stored; each ack lets S send the next chunk
R → server      complete                    (after the last chunk; server forgets the transfer)
```

Either side can `cancel`; if a socket closes, the server fails its transfers and tells the other side
(`transfer-failed`). A guest can run several downloads at once (up to 16 transfers per socket), and every tab has its own
socket, so a second tab of the same user works too.

On the sender, shared files are kept as the original `File` (in memory for this tab and, for reloads, in IndexedDB under
`<sessionId>/<filename>`) and read in 256 KiB slices on demand. The receiver stores each decrypted chunk in IndexedDB
(`<sessionId>/.recv/<transferId>/<index>`), falls back to memory if IndexedDB refuses (quota, private mode), and at the
end joins the chunks into one `Blob` and offers it as a download. Neither side holds the whole file in memory or encodes
it as text, so large files work and the wire overhead is about 0.03 % (headers and tags).

## Encryption

- Each transfer uses a fresh ECDH P-256 key pair on both sides; the private keys are generated as non-extractable and
  never leave memory. The shared secret goes through HKDF-SHA-256 (salt: transfer id) to a non-extractable AES-GCM-256
  key. Every chunk has a random IV and authenticates its transfer id, index and the total chunk count, so chunks can't
  be reordered, mixed between transfers or dropped unnoticed.
- No key is stored in cookies or other storage; keys are dropped when the transfer ends or the page closes.
- The server only sees public keys and ciphertext. Code: [transmittor.js](./web_app/app/utils/transmittor.js).
- Known weakness: public keys aren't authenticated, so a malicious relay could swap them (man in the middle). A
  verification step (e.g. comparing a short code) is not built yet.

## Data

All server state lives in Redis and expires; no file content is stored on the server. Keys: [database/README.md](./database/README.md).
HTTP and WebSocket message formats: [api/README.md](./api/README.md).