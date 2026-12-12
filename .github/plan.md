# Drag-n-Share – Project Plan

> **Keep this file up to date.** Every time work is done on this project (code changes, decisions,
> version bumps, deployment changes, new findings), this plan MUST be updated in the same change.
> Tick off finished tasks in the [roadmap](#2-prioritized-roadmap), add new findings with an ID, give them a roadmap step,
> and record decisions in the [Decision log](#11-decision-log). If something in this file is wrong or outdated, fix it immediately.

_Last updated: 2026-12-12_ · **Status:** planning only, no development started. **Next up:** [Step D – Deployment pipeline](#step-d--deployment-pipeline-do-first).

**How to read this file**
- §2 is the **single ordered to-do list**. Work through it top to bottom, starting with Step D.
- §3 lists work that is **not needed** because a later change replaces it. §4 lists **new features**, which are postponed on purpose.
- §5–§9 are reference material (findings, versions, Windows setup, deployment, platforms). Every finding has an ID
  (e.g. `SEC-1`, `T-2`) and points to the roadmap step that handles it.

---

## 1. Overview

Drag-n-Share is a web app for sharing files between devices **without storing them on a server**.
The server only relays end-to-end encrypted chunks between two browsers.

| Part | Tech | Folder | Port |
| --- | --- | --- | --- |
| Web app (frontend) | Nuxt 3 (Vue 3) + Tailwind (via `@nuxtjs/tailwindcss`), Bun | [web_app/](../web_app/) | 3000 |
| API (sessions, file metadata, JWT) | Rust, axum 0.7 | [api/src/api.rs](../api/src/api.rs) | 7878 |
| Transmittor (WebSocket relay) | Rust, axum 0.7 (ws) | [api/src/transmittor.rs](../api/src/transmittor.rs) | 7879 |
| Shared Rust lib | Redis helpers, JWT, rate limiting | [api/src/lib/](../api/src/lib/) | – |
| Database (ephemeral state only) | Redis 7.4 | [database/](../database/) | 6379 |
| Reverse proxy | nginx 1.27 (host-based routing) | [nginx/](../nginx/) | 80 |
| `app/` | Only a Flutter `.gitignore` – leftover, no code | [app/](../app/) | – |

Orchestration: [docker-compose.yml](../docker-compose.yml) with `dev` and `prod` profiles, launched by
[start.sh](../start.sh) (generates a random Redis password + JWT key into `database/redis.conf` and `api/.env`,
then runs `sudo docker compose --profile <dev|prod> up`).

Routing (host-based via nginx):

| Env | Web | API | Transmittor |
| --- | --- | --- | --- |
| dev | `http://localhost` | `http://api.localhost` | `ws://trns.localhost` |
| prod | `https://drag-n-share.com` | `https://api.drag-n-share.com` | `wss://trns.drag-n-share.com` |

Last commit before this plan: `93e9353` (2024-11-02) – "removed sentry from API | updated dependencies".

### 1.1 Process flow (current state)

**Provide files (host)**
1. User drops files on [DropArea.vue](../web_app/components/DropArea.vue) or uses [UploadButton.vue](../web_app/components/UploadButton.vue).
2. `POST /session` creates a session: random dragon name (editable via `PUT /session/:id`), 6‑digit access code, JWT (1 h).
   Only one session per IP (`created.sessions:<ip>`).
3. File **metadata** (name, size) is registered via `POST /files/:sessionId`; the file content stays in the browser (IndexedDB).
4. The access code is **not rotated on a timer**, but `GET /session` **generates a new code on every call**
   ([api.rs](../api/src/api.rs) `get_session`). The host page calls it on page load, on the refresh button, and after **every
   file upload or delete** (`cbRefresh` → `loadData`). Renaming (`PUT /session/:id`) also rotates it. See S-1.
5. Files can be added/removed (`DELETE /files/:sessionId/:filename`).
6. Redis keys expire after 5 min (`EXPIRATION_TIME` in [redis_handler.rs](../api/src/lib/redis_handler.rs)). `prolong_session` is
   only called on rename and `request-file`, so an idle session with the page still open **expires after 5 min** (S-2).

**Access files (guest)**
1. Enter session name → `GET /idForName/:name` → session id.
2. Enter access code → `GET /access/:sessionId` with `Authorization: sha256(code)` → JWT (rate limited per IP: `access.attempts:*`).
3. Page [pages/[sessionId].vue](../web_app/pages/[sessionId].vue) lists files; clicking one starts a transfer.
   Guests can upload files too (two-way sharing).

**Transfer** (details in [README.md](../README.md) and [api/README.md](../api/README.md)):
WebSocket to transmittor → `register` → `request-file` → `acknowledge-file-request` → `prepare-for-file-transfer`
→ `ready-for-file-transfer` → loop `send-next-chunk` / `add-chunk` / `received-chunk`.
Chunks are 32 KiB, AES-GCM-256 encrypted with an ECDH P-256 derived key and a per-chunk IV
([utils.js](../web_app/public/utils/utils.js), [transmittor.js](../web_app/public/utils/transmittor.js)).
The transmittor stores the current chunk in Redis and polls every 100 ms.

### 1.2 Key files

- Backend: [api.rs](../api/src/api.rs), [transmittor.rs](../api/src/transmittor.rs), [utils.rs](../api/src/lib/utils.rs), [redis_handler.rs](../api/src/lib/redis_handler.rs)
- Frontend: [index.vue](../web_app/pages/index.vue), [[sessionId].vue](../web_app/pages/[sessionId].vue), [join/[sessionId].vue](../web_app/pages/join/[sessionId].vue), [public/utils/](../web_app/public/utils/)
- Data model: [database/README.md](../database/README.md)

---

## 2. Prioritized roadmap

### Step D – Deployment pipeline (do first)

Goal: one command, `./deploy.sh dev` or `./deploy.sh prod`, builds the **current** code, pushes the result to the
matching deploy repo, and deletes the build output again. The push triggers a **GitHub Actions workflow in the deploy repo**
that tells Hostinger to (re)deploy, using Hostinger's official action
[`hostinger/deploy-on-vps@v2`](https://github.com/marketplace/actions/deploy-on-hostinger-vps)
([Hostinger guide](https://www.hostinger.com/support/deploy-to-hostinger-vps-using-github-actions/)).
Every later step can then be tried on `dev.drag-n-share.com` (real HTTPS, real phones) as soon as it's done.

| Env | Deploy repo | Docker Manager project | Web | API | Transmittor |
| --- | --- | --- | --- | --- | --- |
| DEV | [MillCreeker/drag-n-share-dev](https://github.com/MillCreeker/drag-n-share-dev) | `drag-n-share-dev` | `dev.drag-n-share.com` | `api-dev.drag-n-share.com` | `trns-dev.drag-n-share.com` |
| PROD | [MillCreeker/drag-n-share-prod](https://github.com/MillCreeker/drag-n-share-prod) | `drag-n-share-prod` | `drag-n-share.com` (+ `www` → redirect) | `api.drag-n-share.com` | `trns.drag-n-share.com` |

Both repos are empty (checked 2026-12-12). Hosting: Hostinger **VPS with the Docker template (Docker Manager)**.

> **2026-12-12: DEV is on hold.** Only PROD gets set up and deployed for now. `deploy.sh dev` stays in the script but is unused until DEV is resumed.

**DEV = PROD.** Both run exactly the same production build with the same settings. DEV is only a place to try a version
before taking it live. The **only** differences are the hostnames and the secrets. No dev mode, no extra logging, no
password protection, no special DEV setup.

**How the Hostinger action works** (read from its [source](https://github.com/hostinger/deploy-on-vps/blob/main/action.yaml)):
it sends one API call, `POST https://developers.hostinger.com/api/vps/v1/virtual-machines/<VM_ID>/docker`, with
the project name, the GitHub URL of `docker-compose.yml` **at the pushed commit**, and the environment variables.
Hostinger then fetches the repo and runs the compose project on the VPS. Consequences for the design:
- The deploy repo needs a `docker-compose.yml` (at the root, then no path setting is needed) and the workflow file.
- Secrets can live in **GitHub Actions secrets of each deploy repo** and be passed as environment variables. They never
  appear in a file in Git.
- ⚠️ The action splits `environment-variables` on **commas and newlines**, so values must not contain commas
  (e.g. not `RUST_LOG=error,api=info` – use a fixed default in the compose file instead). Secrets should be generated as
  letters/digits only.
- If the deploy repos are **private**, the VPS needs read access: one SSH **deploy key per repo** generated on the VPS and
  added under the repo's *Settings → Deploy keys* ([guide](https://www.hostinger.com/support/how-to-deploy-from-private-github-repository-on-hostinger-docker-manager/)).
  Alternatively make the deploy repos public; they contain no source code and no secrets, only build output.

**Design (details in §9.2)**
- **What gets pushed: pre-built output, no source code.** Rust binaries (static, musl), the Nuxt `.output` folder, small
  runtime Dockerfiles that only copy those files into tiny base images, `docker-compose.yml`, the deploy workflow, and a
  `DEPLOY_INFO` file (source commit, date, environment). The VPS doesn't compile anything, so deploys are fast.
  (Rejected: pushing `docker save` image archives – much larger, and Hostinger deploys compose files, not image archives.)
- **Same build and same compose file for DEV and PROD.** Everything else (log level, restart policy, images) is identical
  and fixed in the compose file. Only one value differs: the **base domain** (`dev.drag-n-share.com` vs. `drag-n-share.com`),
  from which the compose file derives all hostnames, `NUXT_PUBLIC_*` URLs and the CORS origin. Plus the secrets.
  Nuxt reads `NUXT_PUBLIC_*` when it starts, so no separate build is needed.
- **Builds run inside Docker** (Docker Desktop on Windows), using a multi-stage build that writes files to a local folder
  (`docker build --output`). No Rust/Bun install needed on the host, the output is Linux/amd64 like the VPS, and the
  source folders stay clean.
- **Git history:** every deploy replaces the repo contents with **one fresh commit** and force-pushes `main`
  (repo stays small even though it contains binaries). The push triggers the workflow.
- **HTTPS:** one shared reverse proxy for both environments, **[caddy-docker-proxy](https://github.com/lucaslorentz/caddy-docker-proxy)**
  (Caddy that configures itself from Docker labels). It owns ports 80/443, gets certificates automatically, and routes each
  hostname to the container that carries the matching `caddy:` label. Advantages with Docker Manager: no `Caddyfile` to
  upload, it can be created once with "Compose manually" in hPanel, and DEV/PROD only add labels to their own compose file.
  DEV and PROD stacks publish **no** ports and join the shared external network `caddy`.

**Tasks**
- [x] `deploy/` folder in this repo (source of the deploy repo contents):
  - `deploy/Dockerfile.build` – multi-stage build: Rust `api` + `transmittor` (musl, release) and Nuxt `.output` (Bun),
    final `scratch` stage that only contains the build output (used with `docker build --output`)
  - `deploy/runtime/` – files copied into the deploy repo as-is: `docker-compose.yml` (services `database`, `api`,
    `transmittor`, `web-app`; external network `caddy`; `caddy` labels with hostnames from env; all settings from env;
    `restart: unless-stopped`), `Dockerfile.api`, `Dockerfile.transmittor`, `Dockerfile.web` (each `FROM` a small base image
    + `COPY` of the pre-built files)
  - `deploy/runtime/.github/workflows/deploy.yml` – runs on push to `main` (and manually via `workflow_dispatch`):
    `actions/checkout` + `hostinger/deploy-on-vps@v2` with `api-key: ${{ secrets.HOSTINGER_API_KEY }}`,
    `virtual-machine: ${{ vars.HOSTINGER_VM_ID }}`, `project-name: ${{ github.event.repository.name }}`, and
    `environment-variables` = the non-secret settings of the environment + `DATABASE_PASSWORD=${{ secrets.DATABASE_PASSWORD }}`
    + `JWT_KEY=${{ secrets.JWT_KEY }}`
  - No per-environment config files. `deploy.sh` only knows a small table: `dev` → repo `drag-n-share-dev` +
    hostnames `dev.` / `api-dev.` / `trns-dev.drag-n-share.com`; `prod` → repo `drag-n-share-prod` + `drag-n-share.com` /
    `api.` / `trns.`. It writes these hostnames into the workflow's `environment-variables` block
  - `deploy/edge/docker-compose.yml` – the shared caddy-docker-proxy project (image only, no files), creates network `caddy`
- [x] `deploy.sh` (bash, runs in **Git Bash on Windows**, also Linux/macOS):
  1. `./deploy.sh dev|prod` – check Docker and Git are available; warn on uncommitted changes. Same steps for both;
     the only safety extra for `prod`: require a clean working tree and ask for confirmation (type `prod`)
  2. **Build:** `docker build -f deploy/Dockerfile.build --output .deploy/build .` (BuildKit cache keeps rebuilds fast)
  3. **Assemble:** `.deploy/repo/` = build output + `deploy/runtime/*` (incl. `.github/`) + generated workflow settings + `DEPLOY_INFO`
  4. **Push:** `git init` in `.deploy/repo`, one commit "Deploy <short-sha> (<env>)", `git push --force` to `main` of the
     matching repo → GitHub Actions deploys. Print the link to the repo's Actions page
  5. **Clean up:** delete `.deploy/` – also on errors/Ctrl+C (`trap ... EXIT`)
  - Options: `--dry-run` (build and assemble, list the files that would be pushed, don't push)
  - Git Bash specifics: set `MSYS_NO_PATHCONV=1` for Docker path arguments
  - ⚠️ Pushing a file under `.github/workflows/` needs a Git credential with the **`workflow` scope** (Git Credential
    Manager's browser login has it; a classic token needs `repo` + `workflow`; a fine-grained token needs *Contents* + *Workflows: write*)
- [x] Add `.gitattributes` (`* text=auto eol=lf`) and renormalize, so `deploy.sh` and container files keep LF endings (BLD-5, moved from step 1)
- [x] `.deploy/` added to `.gitignore`
- [x] Minimal code changes needed so the current code can run from env variables (no other refactoring):
  - API + transmittor: don't crash when there's no `.env` file (`dotenvy::dotenv().ok()`) – today they `expect` it
  - Redis: password via `--requirepass ${DATABASE_PASSWORD}` instead of a generated `redis.conf`
- [ ] **One-time setup – Hostinger** (checklist in §9.4): VPS with Docker template; note the **VM ID**; create an
      **API token** (hPanel → Account → API); DNS A/AAAA records for the six hostnames → VPS IP; deploy the edge project
      (caddy-docker-proxy) via Docker Manager → Compose manually; if repos stay private: deploy keys
- [x] **One-time setup – GitHub, for each deploy repo**: secret `HOSTINGER_API_KEY`, variable `HOSTINGER_VM_ID`, secrets
      `DATABASE_PASSWORD` and `JWT_KEY` (random letters/digits, different for DEV and PROD)
- [ ] Verify during the first DEV deploy and record in §9.2: Hostinger builds the `build:` contexts from the repo (not just the
      compose file); a re-push updates the running project instead of creating a second one; env variables reach the containers
- [ ] First deploy to DEV with the current code; smoke test on desktop and a phone over HTTPS
- [ ] First deploy to PROD (replaces whatever runs on `drag-n-share.com` today)
- [ ] Document the deploy process in the README
- [x] Local `./deploy.sh dev --dry-run` passes (2026-12-12; first Rust build ~7 min, then cached). Build uses the
      current pinned versions (rust 1.82, bun 1.1.34, redis 7.4.1); upgrades follow in step 2. `bun install` runs without
      `--frozen-lockfile` because `bun.lockb` is out of sync with `package.json` (same as the old Dockerfile)
### 2.1 Why this order

0. **Deployment pipeline first (Step D).** Requested as the first piece of work. It also gives every later step a real
   HTTPS environment for phone testing (`dev.drag-n-share.com`), which phones need (§7, §9.1).
1. **Enablers next (steps 1–3).** Nothing can be fixed or verified without a working local dev setup. Upgrading frameworks
   *before* rewriting code means the new code is written once, against the new APIs, instead of written and then migrated.
   Step 3 then hardens the hosting set up in Step D.
2. **Then fixes by impact (steps 4–6).** Step 4 fixes the problems that make the app unusable today and is small.
   Step 5 is the biggest change (security, speed, file size, platform support) and replaces a lot of code, which is why
   many smaller issues are not fixed separately (§3). Step 6 makes the result understandable and reliable on phones.
3. **Verify and go live (step 7).** Then optional follow-ups (step 8). New features stay in the backlog (§4).

Effort: **S** = hours, **M** = 1–3 days, **L** = a week or more (rough guesses).

### Step 0 – Decisions that block work (S)
Answer the open questions in §10. Each question says which step it blocks. If a question isn't answered, the step uses
the **recommended default** written next to it.

### Step 1 – Development environment on Windows (S–M)
Goal: `docker compose --profile dev up` works on Windows with hot reload. Details: §8.
- [ ] Replace secret generation: one root `.env` (Redis password, JWT key) read by compose; Redis gets its password via
      command line (same as Step D) instead of a generated `redis.conf`. A tiny `init-env` script (`.ps1` + `.sh`) creates `.env` if missing.
      `start.sh`/`sudo` are no longer needed (BLD-5, BLD-6, part of SEC-4)
- [ ] Dev compose: mount the whole `web_app/` folder (with separate volumes for `node_modules`/`.nuxt`) instead of single
      files. This fixes the broken mounts now and still works after the Nuxt 4 folder change (BLD-2)
- [ ] Enable file-watch polling for `cargo watch` and Nuxt/Vite (needed on Windows bind mounts)
- [ ] Bump the Rust image in the **dev** Dockerfiles only (needed for edition 2024 / new crates in step 2)
- [ ] Make the Redis host configurable (`DATABASE_HOST`, SEC-8) – enables the optional native setup (§8 Option B)
- [ ] Delete leftovers: root `app/` folder, empty tracked `web_app/.env`, stale keys in `api/.env` (BLD-6, BLD-7)
- [ ] Update Docker Desktop
- [ ] Rewrite README setup section for Windows/Linux/macOS (BLD-1)
- [ ] Smoke test: create a session, join from a second browser profile, transfer a small file (baseline before changes)

### Step 2 – Upgrade foundations (M)
Goal: current, supported framework versions **before** any rewrite. Only make the code compile and work again; don't
refactor code that step 5 replaces (mainly the transmittor and `transmittor.js`). Version details: §6.
- [ ] Rust: edition 2024, axum 0.8 (route syntax), axum-client-ip 1.x, redis 1.x, rand 0.10, jsonwebtoken 12 (+ crypto
      backend), tokio/tower-http/minor bumps; remove unused `tokio-tungstenite`
- [ ] Frontend: Nuxt 4 migration (new `app/` folder structure), latest Vue, current Bun image, regenerate lockfile as `bun.lock`
- [ ] Move `public/utils/*.js` into `app/utils/` as part of the Nuxt 4 move (BLD-8)
- [ ] Remove `@nuxtjs/axios` (BLD-9)
- [ ] Sentry: remove it, or update to v11 with the DSN from env and low sampling, depending on the decision (SEC-6)
- [ ] Smoke test again

### Step 3 – Harden hosting (S–M)
Goal: the DEV/PROD setup from Step D is secure by default. Details: §9.
Most of the former "hosting" work moved to Step D: Caddy + HTTPS, separate images per binary, no secrets in images,
no published ports, no `container_name`s in the deploy compose, DNS.
- [ ] Use Caddy in the **local dev** compose too, replacing nginx completely (SEC-2 obsolete, see §3)
- [ ] Restrict CORS to the web origin of each environment (SEC-5) – the origin is already an env setting from Step D
- [ ] Redis or Valkey image, depending on the decision (question 4)
- [ ] VPS: firewall (22/80/443), SSH keys only, automatic security updates, Docker log rotation, healthchecks
- [ ] CI (GitHub Actions): `cargo clippy` + `cargo test` + `bun run build` on every push (BLD-10). Optional: run
      `deploy.sh dev` from CI on push to `main`

### Step 4 – Session & access fixes (S–M) — biggest impact for the least work
Goal: a session behaves predictably. Mostly API changes plus small frontend changes.
- [ ] **S-1** Access code only changes when the host asks for it; `GET /session` becomes read-only; stop hashing the code
      with plain SHA-256 (it adds nothing); also fixes the `000000`/`999999` range (SEC-7)
- [ ] **S-2** Keep the session alive while a host or guest page is open (keep-alive call every minute); clear
      "session expired" screen
- [ ] **SEC-1 + S-3** Read the real client IP from the proxy header; replace "one session per IP" with a rate limit
      (e.g. N new sessions per IP per hour); a returning host resumes their session via the JWT
- [ ] **SEC-12** Per-session limit on wrong codes (lock or rotate the code after N failures, tell the host)
- [ ] **S-4** Rename: refuse names already in use, validate names; match session names case-insensitively when joining
- [ ] **A-2** Remove the global "wipe all cookies and IndexedDB" on the home page; store the JWT per session
- [ ] **A-6** Guest access lasts as long as the session (renew the JWT or tie it to the session lifetime)
- [ ] **S-6** Deleting a session removes **all** its Redis keys
- [ ] API tests for these routes

### Step 5 – Transfer rewrite (L) — biggest impact overall
Goal: secure, fast, low-memory transfers that work on every target platform (§7). This replaces most of
[transmittor.rs](../api/src/transmittor.rs), [transmittor.js](../web_app/public/utils/transmittor.js) and the file
handling in [utils.js](../web_app/public/utils/utils.js). Depends on question 7 (max file size), 10 (guest uploads) and 11 (reload behaviour).
- [ ] **T-4 / SEC-9** Keys only in memory, as non-extractable `CryptoKey`s; derive the AES key with HKDF; bind each chunk
      to its transfer and position (AES-GCM additional data). Design the key derivation so an extra secret can be added
      later (needed for the share-link feature, §4)
- [ ] **P-1 / P-2** Sender keeps the original `File` object and reads only the chunk being sent; no base64, no IndexedDB copy
- [ ] **T-1** Binary WebSocket frames, larger chunks (256 KB–1 MB), several chunks in flight with backpressure
- [ ] **T-2** Server relays chunks in memory between the two connections; Redis only for session/file metadata (removes
      the 100 ms polling)
- [ ] **T-3** Receiver collects chunks and builds one `Blob` at the end (works on every browser)
- [ ] **T-6** Authenticate once when the WebSocket opens instead of on every message
- [ ] **T-7 / A-7** Several transfers at once, each with its own id; downloads queue on the client
- [ ] **P-3** Files get ids; names are only for display (fixes duplicate names and special characters in URLs)
- [ ] **A-5** Server pushes `files-changed` and `session-closed` events over the same WebSocket, so lists update by themselves
- [ ] Update [api/README.md](../api/README.md), [database/README.md](../database/README.md), README transfer section
- [ ] Tests for the transfer protocol (at least: happy path, wrong user, aborted connection)

### Step 6 – Clear UI & mobile reliability (M)
Goal: users always know what's happening, and transfers survive phone conditions.
- [ ] **P-4 / A-3** Visible error messages everywhere (upload failed, session not found, wrong code, too many attempts with countdown, server offline)
- [ ] **A-4** Code field: accept 6 digits with or without space, submit automatically, `autocomplete="one-time-code"`
- [ ] **P-6** Per-file status (ready / sending / done) and a "keep this tab open – files are sent from this device" notice
- [ ] **P-5** Dropped folders: show "folders aren't supported – zip them" instead of adding a broken 0-byte file
- [ ] **P-7 (part)** On phones, make the upload button the main action (drag-and-drop doesn't exist there)
- [ ] **T-5** Resume a transfer after a short disconnect; cancel on both sides
- [ ] Keep the screen awake during a transfer (Screen Wake Lock), so the sending phone doesn't stop
- [ ] Detect in-app browsers (WhatsApp, Instagram, …) and show "open in your browser"

### Step 7 – Verify on all platforms & go live (M)
- [ ] Run the device test matrix (§7.4) on `dev.drag-n-share.com` and record results
- [ ] Fix what the matrix finds
- [ ] `./deploy.sh prod` – release the new version on `drag-n-share.com`
- [ ] Uptime check on the health endpoints

### Step 8 – Optional follow-ups (only if needed)
- [ ] Very large files: stream straight to disk (File System Access on Chromium desktop, service-worker download on
      Chrome/Edge/Firefox/Android). Only needed if the answer to question 7 is larger than what the `Blob` approach handles
      (T-3, §7.3)
- [ ] Tailwind v4 (move away from `@nuxtjs/tailwindcss`) – cosmetic, no user impact
- [ ] More automated tests (end-to-end with Playwright in several browsers)

---

## 3. Not needed (made obsolete by another step)

| Item | Why it's not needed |
| --- | --- |
| Add TLS to the nginx config (SEC-2); update nginx image | Caddy replaces nginx and handles HTTPS automatically (Step D on the VPS, step 3 locally) |
| Fix cookie size growth / clean up key cookies | Keys move to memory in the transfer rewrite (step 5) |
| Speed up Redis polling (100 ms interval) | Chunks no longer go through Redis (T-2, step 5) |
| Redis chunk keys (`chunk.*`, `file.req*`) and their docs | Replaced by the in-memory relay (step 5) |
| IndexedDB quota handling, IndexedDB on Safari/iOS / private windows | Files aren't copied into IndexedDB anymore (P-2, step 5) |
| Fix O(n²) re-reading of the received file / double `atob` | Receiver is rewritten (T-3, step 5) |
| Replace `once_cell` with `LazyLock`, review `dashmap`/`futures`/`tokio-stream` usage | Transmittor is rewritten; dependencies are chosen then (step 5) |
| Refactor `transmittor.js` during the Nuxt 4 move | Only moved in step 2, rewritten in step 5 |
| Fix the dev transmittor Dockerfile copying only part of `src` | Dev compose mounts the whole `src` (step 1); prod Dockerfiles are replaced by `deploy/` (Step D) |
| Update the Alpine / Rust images in the old **prod** Dockerfiles | Replaced by `deploy/Dockerfile.build` and the runtime Dockerfiles (Step D) |
| Old prod profile in the root `docker-compose.yml` | Production runs from the generated deploy repos (Step D); root compose keeps only the dev profile (step 1) |
| GHCR registry + SSH deploy (earlier plan) | Replaced by `deploy.sh` → deploy repo → Hostinger GitHub Action (Step D). GHCR stays only as a fallback (§9.3) |
| "Update Nuxt 3 to latest, then Nuxt 4" | Go directly to Nuxt 4 (step 2) |
| Windows version of `start.sh` that writes `redis.conf` | Root `.env` + compose makes it unnecessary (step 1) |
| Node.js update on this machine (v18) | Bun is the runtime; Node isn't needed |
| Bun / Rust local updates | Only needed for the optional native setup (§8 Option B) or editor tooling; run `rustup update` / `bun upgrade` if you use it |
| Separate fix for "only one download at a time" | Covered by parallel transfers (T-7, step 5) |
| Separate fix for sending the JWT with every message | Covered by T-6 (step 5) |

---

## 4. Backlog – new features (postponed on purpose)

Not part of the roadmap until the steps above are done. Listed so the ideas aren't lost.

| ID | Feature | Note |
| --- | --- | --- |
| A-1 | Share link + QR code (`/j/<id>#k=<secret>`) | Also enables MITM protection (SEC-10); step 5 prepares the key derivation for it |
| SEC-10 | Protection against a malicious relay swapping keys | Needs a secret shared outside the server, i.e. A-1 |
| T-8 | WebRTC peer-to-peer with TURN fallback | Faster on the same network; needs a TURN server |
| A-9 | "Save to Photos" via the Share sheet on phones | |
| A-8 | "Download all" (optionally as zip) | |
| P-7 | Paste files from the clipboard, share text snippets | The mobile-button part is in step 6 |
| P-5 | Upload folders recursively | Step 6 only shows a message |
| P-8 | Thumbnails, total size, binary size units | |
| P-9 | Installable PWA with "Share to Drag-n-Share" on Android | |
| S-5 | List of connected devices, remove a device, lock the session | |
| S-7 | "Leave session" button for guests | |
| S-8 | "Download once" / expire after first download | |
| – | Automatic access-code rotation on a timer | Step 4 makes rotation manual-only |

---

## 5. Findings (reference)

Status of each finding is tracked in the roadmap step listed. "§3" = not needed, "§4" = backlog.

### 5.1 Security / correctness

| ID | Finding | Step |
| --- | --- | --- |
| SEC-1 | **Client IP is wrong behind nginx.** The API uses `SecureClientIpSource::ConnectInfo`, so every request appears to come from the proxy container. "One session per IP" and access-attempt limits therefore apply **to all users together**. | 4 |
| SEC-2 | **No TLS in the nginx config.** [nginx.conf](../nginx/nginx.conf) listens only on :80 while the frontend uses `https://`/`wss://`. | §3 (Caddy, Step D) |
| SEC-3 | **Redis port 6379 and API ports 7878/7879 are published** in compose → in prod they bypass the proxy and Redis is reachable from the internet. | D (deploy compose publishes no ports), 1 (dev) |
| SEC-4 | **Secrets baked into images:** prod Dockerfiles `COPY .env`. | D (prod), 1 (dev) |
| SEC-5 | CORS is `allow_origin(Any)`. | 3 |
| SEC-6 | Sentry DSN hard-coded in [sentry.client.config.ts](../web_app/sentry.client.config.ts) with 100 % tracing + session replay (privacy). | 2 |
| SEC-7 | Access code `gen_range(1..999999)` never yields `000000`/`999999` (minor). | 4 |
| SEC-8 | Redis host hard-coded to `database:6379` in [utils.rs](../api/src/lib/utils.rs) (`api/.env` has an unused `DATABASE_HOST`). | 1 |
| SEC-9 | **Encryption keys are stored in cookies.** [transmittor.js](../web_app/public/utils/transmittor.js) writes ECDH private keys and the AES key into `useCookie(...)`. Cookies are sent to the Nuxt server with every page request, so the server can read the keys, which breaks the "server can't read chunks" promise. The cookies are never cleaned up, so the `Cookie` header eventually exceeds the proxy's header limit and requests fail. | 5 |
| SEC-10 | **No protection against a malicious relay (MITM).** Public keys are relayed without authentication, so the server could swap them. | §4 |
| SEC-12 | **Access-code brute force:** 5 wrong tries per IP per 10 s, but no limit per session. With many IPs the 10⁶ code space is weak. | 4 |

(SEC-11 "rename can hijack another session's name" is merged into S-4.)

### 5.2 Build / tooling

| ID | Finding | Step |
| --- | --- | --- |
| BLD-1 | README says `./setup.sh`, the file is `start.sh`; broken link `[Rust}(...)`; no Windows instructions. | 1 (then keep updated) |
| BLD-2 | `web-app-dev` mounts typos/non-existent paths (`nuct.config.ts`, `json.lock`, `server/`, `static/`), so `nuxt.config.ts` isn't live-mounted. | 1 |
| BLD-3 | Each prod Rust image compiles **both** binaries; the dev transmittor Dockerfile copies only part of `src`. | D (one build, separate runtime images) |
| BLD-4 | Hard-coded `container_name`s → DEV and PROD can't run on the same host. | D (deploy compose), 1 (dev compose) |
| BLD-5 | `start.sh` uses `sudo` and bash. `core.autocrlf=true` and no `.gitattributes` → shell scripts get CRLF on Windows and break in Linux containers. | 1 |
| BLD-6 | `web_app/.env` is tracked but empty; `api/.env` contains stale keys. | 1 |
| BLD-7 | Root `app/` folder is an empty Flutter leftover. | 1 |
| BLD-8 | Frontend helpers live in `public/utils/*.js` and are imported as modules (public files are meant to be static). | 2 |
| BLD-9 | `@nuxtjs/axios` is a Nuxt 2 module and unused. | 2 |
| BLD-10 | No tests, no CI. | 3 (CI), 4–5 (tests) |

### 5.3 File provisioning (host adds files)

How it works today ([utils.js](../web_app/public/utils/utils.js) `convertFiles` / `storeFile` / `getFile`):
1. Every file is read completely with `readAsDataURL` → a base64 string (+33 %) in memory.
2. That string is stored in IndexedDB as a Blob of its characters, i.e. as base64 text, not as the original bytes.
3. When a guest requests the file, `getFile` reads that Blob with `readAsDataURL` again → **base64 of base64** (~1.78× the
   original size) as one big string, which is then sliced into chunks.

| ID | Problem | Proposal | Step |
| --- | --- | --- | --- |
| P-1 | Whole file is turned into strings, twice. Uses a lot of memory and hits the browser's maximum string length (Chromium ≈ 512 M chars → files above **~300 MB fail** even on desktop; phones fail much earlier). | Keep the `File` object and read only the chunk being sent: `file.slice(start, end).arrayBuffer()`. | 5 |
| P-2 | A full copy of every file is written to IndexedDB: double disk use, storage quotas (strict on iOS/Safari and private windows), slow for large files. | Keep `File` references in memory. Trade-off: after a reload the host must re-add files (question 11). | 5 |
| P-3 | Files are identified by name only. Same name twice is rejected; names with `/`, `#`, `?` break `DELETE /files/:sessionId/:filename` (not URL-encoded). | Server-generated file ids; name only for display. | 5 |
| P-4 | Errors only go to the console (upload failed, session limit, server offline except the full-page error). | Visible messages and retry. | 6 |
| P-5 | Dropping a folder adds a 0-byte "file" that can't be read. | Step 6: show a message. Recursive folder upload: §4. | 6 / §4 |
| P-6 | No feedback while big files are processed; the UI doesn't say the host must stay online. | Per-file status and a "keep this tab open" notice. | 6 |
| P-7 | Drag-and-drop doesn't exist on phones (only iPad). | Step 6: upload button as main mobile action. Paste/text snippets: §4. | 6 / §4 |
| P-8 | – | Thumbnails, total size, binary units. | §4 |
| P-9 | – | Android PWA with Web Share Target. | §4 |

### 5.4 File accessing (guest joins and downloads)

| ID | Problem | Proposal | Step |
| --- | --- | --- | --- |
| A-1 | Guest must type session name + 6-digit code; slow on phones; names are case-sensitive (phones auto-capitalize). | Share link + QR code (§4). Case-insensitive names are a small fix in step 4. | §4 / 4 |
| A-2 | **Opening the home page wipes everything.** `index.vue` calls `clearStorage()`, deleting all cookies and IndexedDB for the site. A second host tab, or a guest in the same browser, destroys the host's files and JWT. | Remove the global wipe; store state per session. | 4 |
| A-3 | No error messages: unknown session (`// TODO show it doesn't exist`), wrong code, too many attempts (429). | Inline errors, countdown for the rate limit. | 6 |
| A-4 | Code field `pattern="[0-9\s]{7}"` only validates with the space; user must press Enter. | Accept with/without space, auto-submit, `autocomplete="one-time-code"`. | 6 |
| A-5 | File list doesn't update; guest must press refresh. | Push events over the WebSocket. | 5 |
| A-6 | Guest JWT expires after 1 h with no renewal; then requests fail silently. | Tie guest access to the session lifetime. | 4 |
| A-7 | Only one download at a time per guest, no queue/cancel/retry. | Parallel transfers + client queue (step 5); cancel/resume (step 6). | 5 / 6 |
| A-8 | No "download all". | – | §4 |
| A-9 | On phones, downloads land in Files/Downloads, not the photo gallery. | Share sheet. | §4 |

### 5.5 Session administration (host)

| ID | Problem | Proposal | Step |
| --- | --- | --- | --- |
| S-1 | **The access code changes on every upload, delete, refresh and page load**, because `GET /session` creates a new code each time (the code is stored only as a SHA-256 hash, so the old one can't be returned). A guest who is typing the code can suddenly fail. | `GET /session` read-only; rotate only on explicit request. The SHA-256 of a 6-digit number can be reversed in milliseconds, so the hash adds nothing; store the code directly (Redis is private). | 4 |
| S-2 | **Sessions expire after 5 minutes without uploads, renames or requests**, even with the page open. | Keep-alive while a page is open; "session expired" screen. | 4 |
| S-3 | **One session per IP.** Many people share an IP (offices, schools, home Wi-Fi, mobile CGNAT). Combined with SEC-1 it's one session for everybody. | Rate limit instead; resume via JWT. | 4 |
| S-4 | Rename sets `session:<new_name>` without checking it exists → takes over another live session's name. No validation (empty, `/`, very long). | Collision check; validate (trim, 1–32 chars, letters/digits/space/`-`). | 4 |
| S-5 | Host can't see who is connected. | Device list, remove device, lock session. | §4 |
| S-6 | Deleting a session leaves related keys behind and clears `created.sessions` using the *deleting request's* IP. Guests aren't told. | Delete all keys (step 4); push `session-closed` (step 5). | 4 / 5 |
| S-7 | Guests have no "leave" button. | – | §4 |
| S-8 | – | "Download once" option. | §4 |

### 5.6 File transmission

How it works today: stop-and-wait. One 32 KB chunk is in flight at a time, and each chunk goes sender → transmittor →
**Redis** → transmittor → receiver. The server notices new chunks by polling Redis every 100 ms, twice per chunk.

| ID | Problem | Proposal | Step |
| --- | --- | --- | --- |
| T-1 | **Very slow.** ~100–200 ms per chunk from polling and round trips → ~160–320 KB/s on the wire. The payload is inflated ~3.5× (base64 of base64, then hex ciphertext), so the real file speed is about **50–90 KB/s** (estimate; 100 MB ≈ 20–35 min). | Binary frames, chunks of 256 KB–1 MB, several in flight, backpressure via `bufferedAmount`. | 5 |
| T-2 | Chunks go through Redis; every connected user runs several Redis queries every 100 ms even when idle. | In-memory relay between the two connections; Redis for metadata only. | 5 |
| T-3 | Receiver re-reads and re-writes the **whole file so far** from IndexedDB for every chunk (O(n²)), then decodes it twice with `atob`. | Build one `Blob` from chunks (step 5). Stream to disk for very large files (step 8). | 5 / 8 |
| T-4 | Encryption keys in cookies (SEC-9), exported as base64 strings. | In-memory non-extractable keys, HKDF, chunk position as AES-GCM additional data. | 5 |
| T-5 | No resume, cancel or retry; a dropped connection (common on phones) loses the transfer. | Resume from the last confirmed chunk; cancel on both sides. | 6 |
| T-6 | The JWT is sent with every message. | Authenticate once on connect. | 5 |
| T-7 | Only one transfer per receiver; sender handles requests one by one. | Parallel transfers with their own ids. | 5 |
| T-8 | Everything goes through the server (VPS bandwidth; slow on the same Wi-Fi). | WebRTC peer-to-peer. | §4 |

---

## 6. Version overhaul (checked 2026-12-12)

### 6.1 Rust (`api/Cargo.toml`) – step 2

| Crate | Current | Latest | Notes |
| --- | --- | --- | --- |
| edition | 2021 | 2024 | `cargo fix --edition` (needs Rust ≥ 1.85) |
| axum | 0.7.7 | 0.8.9 | **Breaking:** path params `/:id` → `/{id}`; `async_trait` removed from extractors |
| tokio | 1.41 | 1.54 | drop-in |
| tower-http | 0.6.1 | 0.7.1 | check CORS API |
| axum-client-ip | 0.6.1 | 1.3.1 | **Breaking:** `SecureClientIp`/`SecureClientIpSource` → `ClientIp` + `ClientIpSource` (used for SEC-1 in step 4) |
| redis | 0.27.5 | 1.8.4 | check `ConnectionManager` & `AsyncCommands` generics |
| rand | 0.8.5 | 0.10.x | **Breaking:** `thread_rng()` → `rng()`, `gen_range` → `random_range` |
| jsonwebtoken | 9.3.0 | 12.0.0 | **Breaking:** enable a crypto backend feature (`aws_lc_rs` or `rust_crypto`) |
| tokio-tungstenite | 0.24 | 0.30 | **unused → remove** |
| futures, futures-util, tokio-stream, once_cell, dashmap | – | – | leave as is; decided in the transmittor rewrite (step 5, §3) |
| serde, serde_json, uuid, sha256, log, env_logger, dotenvy, http | – | minor bumps | drop-in |

### 6.2 Frontend (`web_app/package.json`) – step 2

| Package | Current | Latest | Notes |
| --- | --- | --- | --- |
| nuxt | ^3.13.2 | 4.7.1 | Nuxt 3 is maintenance-only/EOL. Nuxt 4 moves sources into `app/`; `npx codemod@latest nuxt/4/migration-recipe` |
| vue | ^3.5.12 | 3.5.47 | drop-in |
| @nuxtjs/tailwindcss | ^6.12.2 | 6.14.0 | bump only; Tailwind v4 is optional (step 8) |
| @sentry/nuxt | ^8.36.0 | 11.27.0 | update or remove (question 3) |
| @nuxtjs/axios | ^5.13.6 | – | remove |
| `bun.lockb` | binary | `bun.lock` (text) | regenerate with current Bun |

### 6.3 Docker base images

| Image | Current | Latest | When |
| --- | --- | --- | --- |
| rust | 1.82.0 | 1.100.x | build image in `deploy/Dockerfile.build`: Step D (must still compile the current edition-2021 code); dev Dockerfiles: step 1 |
| alpine | 3.20.3 (EOL) | 3.25 | runtime images in `deploy/runtime/`: Step D |
| redis | 7.4.1 | 8.10.x | Step D keeps 7.4 (same as today); switch in step 3. Redis 8 is AGPL/RSAL/SSPL; alternative `valkey/valkey` (BSD, drop-in) – question 4 |
| nginx | 1.27.2 | – | replaced by Caddy (Step D on the VPS, step 3 locally, §3) |
| caddy | – | 2.x | new in Step D (edge proxy) |
| oven/bun | 1.1.34 | 1.4.5 | step 2 |

### 6.4 Local toolchain (this Windows machine)
- Docker Desktop **25.0.3** / Compose **2.24.6** (WSL2 backend running) → update (step 1)
- rustc **1.77.1**, Bun **1.1.0**, Node **18.16** → only needed for the native setup or editor tooling (§3)

---

## 7. Platform compatibility

Target: Windows (Chrome, Edge, Firefox), macOS (Safari), Linux (all browsers), Android (all browsers), iOS (all browsers).

**Important for iOS:** every browser on iOS (Chrome, Firefox, Edge, …) uses Apple's WebKit engine, so on iOS they all behave
like Safari. Fixing Safari fixes iOS.

### 7.1 Does the current transfer work on all platforms?

**Yes for small files** (up to a few MB), provided the site is served over **HTTPS** and **both pages stay open in the
foreground**. Every API the transfer uses is available in all target browsers:

| API used today | Windows/Linux (Chrome, Edge, Firefox) | macOS Safari | Android | iOS (all browsers) |
| --- | --- | --- | --- | --- |
| WebSocket | ✅ | ✅ | ✅ | ✅ |
| Web Crypto (ECDH P-256, AES-GCM, SHA-256) | ✅ HTTPS or `localhost` only | ✅ HTTPS only | ✅ HTTPS only | ✅ HTTPS only |
| IndexedDB | ✅ | ✅ (stricter quota) | ✅ | ✅ (strict quota, may be cleared after 7 days without a visit) |
| `<input type="file" multiple>` | ✅ | ✅ | ✅ | ✅ (Photos/Files picker) |
| Drag-and-drop of files | ✅ | ✅ | ❌ in practice | ⚠️ iPad only |
| `<a download>` with a Blob URL | ✅ | ✅ | ✅ | ⚠️ goes to the Files app (Downloads), not Photos |

**The limits are not missing APIs but these** (and the step that fixes them):

1. **Memory and string length (biggest limit).** The double base64 approach keeps the whole file several times in memory as
   strings. Files above **~300 MB fail on every OS**; phones (especially iOS) fail much earlier, possibly at **tens of MB**.
   Estimates, to be confirmed in §7.4. → step 5
2. **Background tabs on phones.** iOS (and Android to a lesser degree) pauses JavaScript and closes WebSockets soon after the
   browser goes to the background or the screen locks. The sending phone must stay in the foreground with the screen on;
   a dropped connection loses the transfer. → step 6 (Wake Lock, resume)
3. **iOS downloads** go to Files → Downloads, not Photos. → §4 (A-9)
4. **In-app browsers** (WhatsApp, Instagram, Telegram, …) often break downloads and storage. → step 6 (hint)
5. **No HTTPS = no encryption.** `crypto.subtle` doesn't exist on `http://<LAN-IP>`. → Step D (`dev.drag-n-share.com` over HTTPS)
6. **Storage quotas / private windows** for the IndexedDB copy. → obsolete after step 5 (§3)
7. **Cookie growth** from the key cookies eventually breaks requests. → obsolete after step 5 (§3)

### 7.2 APIs used by the planned changes

| Feature | Windows/Linux Chrome & Edge | Firefox (desktop) | macOS Safari | Android Chrome | iOS (all browsers) | Fallback | Step |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Blob.slice()` / `arrayBuffer()` | ✅ | ✅ | ✅ | ✅ | ✅ | – | 5 |
| Binary WebSocket frames | ✅ | ✅ | ✅ | ✅ | ✅ | – | 5 |
| Screen Wake Lock | ✅ | ✅ (recent versions) | ✅ (16.4+) | ✅ | ✅ (16.4+) | Ask user to keep the screen on | 6 |
| File System Access (`showSaveFilePicker`) | ✅ | ❌ | ❌ | ❌ | ❌ | Service worker, then Blob | 8 |
| Streamed download via service worker | ✅ | ✅ | ⚠️ unreliable | ✅ | ⚠️ unreliable | Blob in memory, size warning | 8 |
| Share sheet with files (`navigator.share({ files })`) | ✅ Windows/ChromeOS, ⚠️ Linux | ❌ | ✅ | ✅ | ✅ | Normal download | §4 |
| Paste files from the clipboard | ✅ | ✅ | ✅ | ⚠️ limited | ⚠️ limited | Upload button | §4 |
| Web Share Target | ⚠️ installed PWA | ❌ | ❌ | ✅ installed PWA | ❌ | – | §4 |
| WebRTC data channels | ✅ | ✅ | ✅ | ✅ | ✅ | WebSocket relay; TURN | §4 |

(✅ supported, ⚠️ partial/unreliable, ❌ not available. Check caniuse.com when implementing; support changes.)

### 7.3 Conclusion

- The web-app approach works on all target platforms. No native app is needed.
- To be **reliable** on all of them, especially iOS, the transfer must stop using big strings (step 5), survive short
  disconnections and keep the phone awake (step 6).
- After step 5 the practical size limit is set by the receiving device's memory, because the file is built as a `Blob`.
  Desktop browsers handle large files; Safari/iOS will need a **size warning** (exact value from testing, probably around 1 GB).
  Streaming to disk (step 8) raises the limit on Chromium/Firefox/Android only.

### 7.4 Device test matrix (step 7)

Run after each larger transfer change. Record results (date, browser version, max file size that worked) here.

| Sender ↓ / Receiver → | Win Chrome | Win Edge | Win Firefox | macOS Safari | Linux Firefox/Chrome | Android Chrome | iOS Safari |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Win Chrome | – | | | | | | |
| macOS Safari | | | | – | | | |
| Android Chrome | | | | | | – | |
| iOS Safari | | | | | | | – |

Test cases: 1 KB text, 10 MB photo, 100 MB video, 1 GB file, several files at once, file names with spaces/umlauts/emoji/`#`,
sender screen locks during transfer, network switch (Wi-Fi → mobile data) during transfer, link opened inside WhatsApp.

---

## 8. Running on Windows (local dev/test) – step 1

**Assessment:** Running all containers on Windows is now feasible. Docker Desktop with the WSL2 backend is already installed
and running on this machine. The old blockers were Linux-only tooling (`start.sh`, `sudo`, `/dev/urandom`), CRLF line endings
and file watching across the Windows/Linux boundary – all solvable.

### Option A (recommended): Docker Desktop + WSL2, full compose stack
1. `.gitattributes` so shell scripts and configs stay LF.
2. Root `.env` with secrets read by compose; small `init-env` script (`.ps1`/`.sh`) creates it if missing. Then
   `docker compose --profile dev up --build` works the same on Windows, Linux and macOS (no `sudo`).
3. Fixed dev mounts (whole `web_app/` folder) and no host port for Redis.
4. Hostnames: `localhost`, `api.localhost`, `trns.localhost` resolve to 127.0.0.1 in Chrome/Edge/Firefox automatically.
   If a tool doesn't resolve them, add them to `C:\Windows\System32\drivers\etc\hosts`.
5. Hot reload: bind mounts from NTFS into WSL2 containers don't deliver file-change events. Either
   - enable polling (`cargo watch --poll`, Vite `server.watch.usePolling: true` / `CHOKIDAR_USEPOLLING=true`), or
   - clone the repo inside a WSL distro (e.g. `wsl --install -d Ubuntu`) and open it with VS Code Remote-WSL (fastest).
6. Ports 80, 3000, 6379, 7878, 7879 must be free (verified free on 2026-12-12).
7. Testing with two devices:
   - Until step 4 (A-2), host and guest **must use separate browsers or profiles**: opening the home page wipes all cookies
     and IndexedDB for the site.
   - A phone on the LAN **cannot** use `http://<LAN-IP>` (no `crypto.subtle` without HTTPS). Deploy to
     `dev.drag-n-share.com` (`./deploy.sh dev`) and test there.

### Option B (optional): hybrid native dev (fast inner loop)
- Redis in Docker only (`docker compose --profile dev up database`), `cargo run --bin api` / `--bin transmittor` natively,
  `bun run dev` for Nuxt. Requires `rustup update` and `bun upgrade` on this machine.
- Uses the configurable Redis host (SEC-8) and `NUXT_PUBLIC_*` pointing at `http://localhost:7878` / `ws://localhost:7879`.

---

## 9. Deployment (Hostinger VPS, `drag-n-share.com`) – Step D

- **Hosting type:** Hostinger **VPS with the Docker template / Docker Manager**. (Shared/web hosting can't run Docker or
  long-lived Rust/WebSocket processes, and its Git integration only supports PHP/HTML or a single Node.js app.)
- **Two identical environments** on the same VPS. DEV is for trying a version before taking it live; it runs the same
  production build and settings as PROD. Each is a Docker Manager project deployed from its own repo by GitHub Actions:

  | Env | Deploy repo / project | Web | API | Transmittor | Deployed by |
  | --- | --- | --- | --- | --- | --- |
  | DEV | `drag-n-share-dev` | `dev.drag-n-share.com` | `api-dev.drag-n-share.com` | `trns-dev.drag-n-share.com` | `./deploy.sh dev` |
  | PROD | `drag-n-share-prod` | `drag-n-share.com` (+ `www` redirect) | `api.drag-n-share.com` | `trns.drag-n-share.com` | `./deploy.sh prod` |

- **DNS (Hostinger hPanel):** A (and AAAA) records for all six hostnames (+ `www`) → VPS IP.
- **Hardening (step 3):** `ufw` allow 22/80/443 only, SSH key auth, automatic security updates, Docker log rotation,
  healthchecks (`GET /` on api/transmittor).

### 9.1 Local HTTPS (no VPS needed)
Caddy can serve `https://localhost` with a local certificate, which is enough for desktop browsers. Phones would need to
trust that local certificate (awkward, especially on iOS), so real device testing uses `dev.drag-n-share.com`.

### 9.2 How the deploy works

```
Windows (Git Bash)
  ./deploy.sh dev|prod
    1. docker build -f deploy/Dockerfile.build --output .deploy/build .     → api, transmittor (musl), web/.output
    2. .deploy/repo/ = build output + deploy/runtime/* (compose, Dockerfiles, .github/workflows/deploy.yml) + DEPLOY_INFO
    3. git init → 1 commit → git push --force → github.com/MillCreeker/drag-n-share-<env> (main)
    4. rm -rf .deploy/                                                       (always, also on error)

GitHub (deploy repo drag-n-share-<env>)
  on push to main → workflow deploy.yml → hostinger/deploy-on-vps@v2
    POST developers.hostinger.com/api/vps/v1/virtual-machines/<VM_ID>/docker
      { project_name: "drag-n-share-<env>", content: <URL of docker-compose.yml at this commit>,
        environment: hostnames + DATABASE_PASSWORD + JWT_KEY (from repo secrets) }

Hostinger VPS
  Docker Manager project "drag-n-share-<env>": fetches the repo, builds the tiny runtime images (COPY only), starts
      database, api, transmittor, web-app   (no published ports, network "caddy", caddy labels)
  Docker Manager project "edge": caddy-docker-proxy on 80/443 → routes each hostname to the labelled container, HTTPS automatic
```

**Layout of a deploy repo (generated by `deploy.sh`, never edited by hand)**

```
.github/workflows/deploy.yml  # Hostinger action; hostnames filled in by deploy.sh, secrets from repo secrets
docker-compose.yml            # identical for DEV and PROD; all hostnames/URLs from env; caddy labels; no ports
Dockerfile.api                # FROM alpine; COPY bin/api
Dockerfile.transmittor        # FROM alpine; COPY bin/transmittor
Dockerfile.web                # FROM oven/bun (slim); COPY web/.output; CMD bun .output/server/index.mjs
bin/api, bin/transmittor      # pre-built Linux amd64 binaries
web/.output/                  # pre-built Nuxt server + public assets
DEPLOY_INFO                   # source commit, branch, date, environment
```

**Settings** (passed by the workflow as environment variables; nothing else differs between DEV and PROD)

| Variable | Source | DEV | PROD |
| --- | --- | --- | --- |
| `WEB_HOST` | `deploy.sh` → workflow | `dev.drag-n-share.com` | `drag-n-share.com` |
| `API_HOST` | `deploy.sh` → workflow | `api-dev.drag-n-share.com` | `api.drag-n-share.com` |
| `TRNS_HOST` | `deploy.sh` → workflow | `trns-dev.drag-n-share.com` | `trns.drag-n-share.com` |
| `DATABASE_PASSWORD`, `JWT_KEY` | GitHub **secrets** of the deploy repo | random | random (different) |

The compose file derives everything else: `NUXT_PUBLIC_API_URI=https://${API_HOST}`, `NUXT_PUBLIC_WS_URI=wss://${TRNS_HOST}`,
`NUXT_PUBLIC_TRNS_URI=https://${TRNS_HOST}`, caddy labels, and later the CORS origin `https://${WEB_HOST}` (step 3).
The log level is fixed in the compose file (same for both).

**To verify during the first DEV deploy** (record the answers here)
- Hostinger builds the `build:` contexts from the repo (the action only sends the URL of `docker-compose.yml`).
  If it can't, fall back to pushing images to GHCR and using `image:` in the compose file (see §9.3).
- A re-push updates the existing project (same `project_name`) instead of failing or creating a second one.
- Environment variables reach the containers as expected.
- Private repo + deploy key works (if the repos stay private).

### 9.3 Why not …
- **…let the VPS build from source?** Compiling Rust on a small VPS is slow (minutes, lots of RAM) and would put the source
  into the deploy repos.
- **…push Docker images (`docker save`) into Git?** Hundreds of MB per deploy; Hostinger deploys compose files, not image archives.
- **…a container registry (GHCR)?** Fallback if Hostinger can't build the small runtime images from the repo. It needs
  registry credentials on the VPS for private images, so it's not the first choice.
- **…plain Caddy with a `Caddyfile`?** Docker Manager deploys compose files from a URL or the editor; caddy-docker-proxy needs
  no extra config file and each project declares its own hostnames via labels.

### 9.4 One-time setup checklist

**Hostinger**
1. ✅ VPS OS: **Applications → Docker** (Ubuntu 24.04 LTS + Docker preinstalled), not a "Plain OS". Docker Manager and the
   `deploy-on-vps` action rely on it. Reinstalling the OS wipes the VPS, so back up anything you still need first.
2. ✅ **VM ID = `720107`** (hostname `srv720107.hstgr.cloud`).
3. ✅ **API token** created (named "HOSTINGER-API-KEY"): hPanel → Account → [API](https://hpanel.hostinger.com/profile/api).
4. ✅ DNS is at **Cloudflare**: A (+ AAAA) records for `drag-n-share.com`, `www`, `api`, `trns`, `dev`, `api-dev`, `trns-dev` → VPS IP.
   - Start with **DNS only (grey cloud)**. Then Caddy can get Let's Encrypt certificates directly, and large WebSocket
     transfers avoid Cloudflare's proxy limits (100 MB request body cap on the free plan, idle timeouts).
   - If you enable the proxy (orange cloud) later: set SSL/TLS mode to **Full (strict)**, keep WebSockets on, and exclude
     `/.well-known/acme-challenge/*` from "Always Use HTTPS" (or have Caddy use the Cloudflare DNS challenge).
5. ⏳ Firewall (hPanel → VPS → Security): allow 22, 80, 443. To be done once everything is in place.
6. ✅ (2026-12-12; port 80 was taken at first and had to be freed) Docker Manager → Compose manually → project `edge` with caddy-docker-proxy (from `deploy/edge/docker-compose.yml`).
7. ⏳ Repos are **private** → required: on the VPS run
   `ssh-keygen -t ed25519 -N "" -f ~/.ssh/drag-n-share-dev` (and `-prod`), add each `.pub` as a read-only **Deploy key** in
   the matching repo (*Settings → Deploy keys*).

**GitHub – in both `drag-n-share-dev` and `drag-n-share-prod`** (*Settings → Secrets and variables → Actions*)

| Name | Type | Value |
| --- | --- | --- |
| `HOSTINGER_API_KEY` | secret | API token from step 3 |
| `HOSTINGER_VM_ID` | variable | VM ID from step 2 |
| `DATABASE_PASSWORD` | secret | random letters/digits (e.g. 32 chars), different per repo |
| `JWT_KEY` | secret | random letters/digits (e.g. 48 chars), different per repo |

**This machine**
- Git login for pushing to the deploy repos must allow pushing workflow files (`workflow` scope). Git Credential Manager's
  browser login does this.
- Docker Desktop running.
---

## 10. Open questions

Each question lists the step it blocks and the default used if there's no answer.

| # | Question | Blocks | Default if unanswered |
| --- | --- | --- | --- |
| 1 | ~~VPS or web hosting?~~ **Answered:** Hostinger VPS with Docker Manager, deploying from the `drag-n-share-dev` / `-prod` repos. | – | – |
| 2 | Is the domain's DNS managed at Hostinger? Is something already running on `drag-n-share.com` that must keep working until the first PROD deploy? Is Cloudflare (or similar) in front of it? | D | DNS at Hostinger, nothing to keep, TLS by Caddy |
| 13 | DEV hostnames for API/transmittor: `api-dev.` / `trns-dev.drag-n-share.com` OK? (Alternative: one hostname with paths, e.g. `dev.drag-n-share.com/api`.) | D | Separate hostnames as listed (matches the current code) |
| 14 | ~~Should DEV be private or special?~~ **Answered:** No. DEV is identical to PROD (same build, same settings), only hostnames and secrets differ. | – | – |
| 3 | Keep Sentry in the frontend or remove it? | 2 | Remove (privacy, simpler) |
| 4 | Redis 8 or Valkey? | 3 | Valkey (BSD license, drop-in) |
| 5 | Should the access code ever rotate automatically? | 4 | No – only when the host clicks "new code" |
| 6 | Delete the empty root `app/` (Flutter) folder? | 1 | Delete |
| 7 | Maximum file size to support (e.g. 100 MB, 1 GB, as big as possible)? | 5, 8 | ~1 GB everywhere; step 8 only if more is needed |
| 8 | Should guests keep the ability to upload files (two-way sharing)? | 5 | Keep |
| 9 | After a host reloads the page, is re-adding files acceptable (P-2)? | 5 | Yes, files must be re-added |
| 10 | Replace nginx with Caddy in both dev and prod? | D, 3 | Yes |
| 11 | Share link / QR code later (A-1)? | §4 | Postponed |
| 12 | Peer-to-peer (WebRTC) later, given it needs a TURN server and shows each device's IP to the other? | §4 | Postponed |

---

## 11. Decision log

| Date | Decision |
| --- | --- |
| 2026-12-12 | The plan lives in `.github/plan.md` and must be kept up to date with every change. |
| 2026-12-12 | VPS OS: Hostinger "Applications → Docker" template (Ubuntu 24.04 LTS). Not a different distro, because Docker Manager and the deploy action are built for it. |
| 2026-12-12 | DEV is on hold; set up and deploy PROD only for now (one deploy key, for `drag-n-share-prod`). |
| 2026-12-12 | Step D files created: `deploy/`, `deploy.sh`, `.gitattributes`. Deploy repos stay private, so they need SSH deploy keys. |
| 2026-12-12 | VM ID 720107. DNS stays at Cloudflare with records set to DNS only (grey cloud); Caddy handles TLS. |
| 2026-12-12 | Target platforms: Windows (Chrome/Edge/Firefox), macOS Safari, Linux browsers, Android browsers, iOS browsers. Stay a web app (no native app). |
| 2026-12-12 | **Deploy via GitHub Actions + Hostinger API.** Each deploy repo contains `.github/workflows/deploy.yml` using `hostinger/deploy-on-vps@v2`; `deploy.sh` push → workflow → Hostinger Docker Manager project. Secrets live in GitHub Actions secrets of the deploy repos. HTTPS via caddy-docker-proxy (labels). **DEV = PROD**: same build and settings, only hostnames and secrets differ; DEV is for testing before going live. |
| 2026-12-12 | **Deployment pipeline (Step D) comes first.** Hostinger VPS + Docker Manager deploys from two repos: `MillCreeker/drag-n-share-dev` (`dev.drag-n-share.com`) and `MillCreeker/drag-n-share-prod` (`drag-n-share.com`). A bash script `deploy.sh dev\|prod` (run from Git Bash on Windows) builds in Docker, pushes **pre-built output only** (no source, no secrets) as **one fresh commit (force push)**, then deletes the build output. Shared Caddy proxy for HTTPS. The former "test" environment is now DEV. |
| 2026-12-12 | Plan reordered by priority into one roadmap (§2). Enablers first (dev env → framework upgrades → secure test env), then fixes by impact (session fixes → transfer rewrite → UI/mobile), then verification and go-live. Work replaced by later steps is listed in §3 and skipped. New features (share link/QR, P2P, Share sheet, …) are postponed (§4). |
