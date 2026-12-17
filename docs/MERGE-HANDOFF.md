# Merge handoff: bring Bufferx into another project

Recorded Dec 17, 2026. Product version 0.2.0. This page is for the agent or team that will merge Bufferx (`fbx`) into another product or project.

Read this with [../README.md](../README.md), [SPEC.md](SPEC.md), [HANDOFF.md](HANDOFF.md), [SECURITY.md](SECURITY.md) and [AGENTS.md](../AGENTS.md).

## 1. Short version

- Bufferx is a Rust tool and local web panel. It runs one real Freebuff desktop copy per account, with its own login and data folder.
- It also gives one panel for accounts, files, jobs, paired PCs, transfers, tasks, live-copy locks and a recap. The default panel opens on a simple **Home** screen; **Drive** is the first advanced tab.
- It has no server, database or cloud service. All state is JSON files on each PC.
- It runs on Windows and builds as a static Linux binary. The real Linux run is still pending.
- Code is one Rust crate, `fbx`: a library in `src/lib.rs`, the `fbx` CLI in `src/main.rs`, and the `fbx-board` tool in `tools/board.rs`. The GPUI window (`fbx-panel`) is an optional feature.
- Docs, board and public site live in this repo. `board/board.json` is the task source. `docs/TASKS.md` and `docs/board.html` are generated.

## 2. What moves with it

| Area | Main files | Notes |
|---|---|---|
| Profiles, launch, stop, locks | `store.rs`, `launch.rs`, `lock.rs`, `proc.rs`, `proc/` | One profile folder per account. Stop kills the full process tree. `unlock` clears only allowed folder locks. |
| Discovery, policy, needs | `discover.rs`, `policy.rs`, `needs.rs`, `copies.rs`, `pc_registry.rs`, `probe.rs`, `tools.rs`, `pcstats.rs`, `limits.rs` | Reads Freebuff state and `.freebuff/` markers. Policy file wins over cache. No password fields. |
| Panel, API, join flow | `server.rs`, `dashboard.html`, `join.html`, `pairing.rs` | HTTP server and embedded UI. Shared token gate, pairing, join page and agent endpoints. |
| Jobs and agents | `jobs.rs`, `agent.rs`, `files.rs`, `metrics.rs` | Human-confirmed shell/tool jobs, remote agent, file map, wait estimate, append-only metrics. |
| Network and transfers | `network.rs`, `clipboard.rs`, `transfers.rs`, `direct_transfer.rs`, `transfer_speed.rs` | LAN device scan, ping, clipboard text, file send/fetch/relay, direct PC-to-PC pull. |
| Live copy and move | `live_copy.rs`, `copy_guard.rs`, `copy_archive.rs`, `local_edit.rs`, `transfer_plan.rs`, `transfer_source.rs`, `transfer_verify.rs`, `git_transfer.rs`, `archive_transfer.rs`, `delta_transfer.rs` | One home copy, writer lock, verify, rollback, read-only archived copy, guarded local edit. |
| Tasks and Where | `tasks.rs`, `where_engine.rs`, `router.rs`, `waiting_list.rs` | Human-created tasks, PC suggestion, waiting list with per-PC copy slots. Nothing auto-starts. |
| Recap, audit, packaging, hooks | `recap.rs`, `audit.rs`, `packaging.rs`, `hooks.rs` | Journal and export, append-only audit, portable zip, startup shortcut, hook registry. |
| Hub snapshots (partial) | `hub_snapshot.rs` | Snapshot pack/verify/return/apply for the Tool Hub. Hub job runner, thin tools and hub desk are not built. |
| Board and site tools | `tools/board.rs`, `tools/build-site.js`, `tools/check-dashboard.js`, `board/board.json`, `site/` | Board validation and generated views; public site build and checks. |
| Docs | `docs/` | `SPEC.md` is product truth; `HANDOFF.md` has facts learned the hard way; `SECURITY.md` has the threat model. |

## 3. Rules that must not break in the merge

These are product safety rules, not style choices.

1. **Official Freebuff apps only.** Bufferx launches, stops, finds and arranges the real Freebuff desktop app. It must not call Freebuff inference or endpoints, build a custom client, or patch or inspect the closed app.
2. **No synthetic input and no prompt submission.** No prompt box, macros, UI automation or bots. A human starts every Freebuff session, types every prompt in the real app or the official mobile app, and stays present.
3. **One person, one account.** Never copy or move `profiles/`, login data or account folders. Never read, print, log or commit tokens, passwords or secret files. The Tool Hub holds no Freebuff accounts.
4. **No auto-start.** Tasks, jobs, Where suggestions and the waiting list never start a session on their own. A human starts each one.
5. **Cross-person shares stay gated** until Freebuff answers in writing (FR-F14, Q12, D14).
6. **Keep the guard test.** `fbx` code must not gain endpoint calls, input synthesis, limit bypass or credential extraction.
7. **Repo stays private for now** (D19, T162) until Freebuff answers in writing. Public pages (`site/`, `bindles.github.io`) must not show private docs, board details, tokens, profiles or links to the private repo.
8. **Security gate stays.** Every `/api/*` call needs the token. POST calls need JSON and refuse a cross-origin `Origin`. Do not expose the panel to the internet. HTTP on the home LAN is plain text. See [SECURITY.md](SECURITY.md).
9. **Board single source.** `board/board.json` is the only task source. Do not hand-edit `docs/TASKS.md`, `docs/board.html`, `site/src/board-summary.json` or `site/dist/`. Do not copy board totals into hand-written docs.

## 4. Entry points and contracts

### Binaries

| Binary | Source | Job |
|---|---|---|
| `fbx` | `src/main.rs` | CLI, panel, agent, and many maintenance commands. With no arguments it starts the LAN panel on port 8788, reuses the saved link, and opens Home in the browser. |
| `fbx-board` | `tools/board.rs` | Validates `board/board.json`, computes totals, writes `docs/TASKS.md`, `docs/board.html` and `site/src/board-summary.json`. Also claims, blocks and finishes cards. |
| `fbx-panel` | `src/bin/panel.rs` | Optional GPUI desktop window behind the `panel` feature. Builds on Windows with the Windows SDK. It is not the main panel. |

`fbx help` prints the full command list. `fbx serve` accepts explicit mode names (`agent`, `worker`, `coordinator`, `panel`).

### HTTP server

- Default bind: `127.0.0.1:8787`. LAN mode: `fbx panel --lan` binds `0.0.0.0`, default port 8788.
- Token: `--token` wins; otherwise the panel loads or creates `panel_token` (48 hex chars) in the config folder.
- API auth: `X-FBX-Token` header on every `/api/*` call. A query token does not unlock `/api/*`.
- POST guard: `Content-Type: application/json` (else 415) and, when `Origin` is present, it must match the host (else 403).
- Join routes (`/join*`) also accept the token in the query or header, because the browser link carries it.
- Public routes: `/`, `/index.html`, `/favicon.ico`, `/hello`, and `/j/<8-digit-code>` (a short join link; wrong codes are rate-limited).
- `/hello` returns only `ok`, `app` (`bufferx`), `hostname`, `port`, `version`.
- Agents also need pairing: a one-time join token (`fbx pair token` or a join link, 10 minutes) becomes a per-PC token. Only SHA-256 hashes are stored in `pairing.json`. Agent calls need `X-FBX-Token` and `X-FBX-Pair-Token`.
- The dashboard reads its token from `?token=`, keeps it in `sessionStorage` (`fbx_token`), and sends `X-FBX-Token` on fetches. UI preferences use `fbx_*` keys in `localStorage`.

Main API route groups (full list in `src/server.rs` `dispatch`):

| Group | Routes |
|---|---|
| State and overview | `GET /api/state`, `/api/pcs`, `/api/network`, `POST /api/network/scan`, `/api/network/probe` |
| Profiles | `POST /api/profile/add`, `update`, `start`, `stop`, `restart`, `open`, `focus`, `profiles/start-all`, `profiles/stop-all` |
| Files and jobs | `GET /api/files`, `POST /api/files/scan`, `POST /api/jobs`, `/api/jobs/cancel`, `/api/jobs/apply`, `/api/jobs/discard` |
| Agent | `POST /api/agent/pair`, `register`, `heartbeat`, `poll`, `result`, `files`, `clipboard/result`, `clipboard/data`, `profile/result`, `transfer/result`, `transfer/data`, `direct/progress` |
| Tasks, Where, waiting | `GET /api/tasks`, `POST /api/tasks`, `/api/tasks/start`, `/api/tasks/cancel`, `GET /api/where`, `/api/route`, `/api/waiting` |
| Live copy and edit | `GET/POST /api/live-copy`, `GET /api/copy-guard`, `GET/POST /api/local-edit`, `GET /api/copies` |
| Transfers | `GET/POST /api/transfer-source`, `GET /api/transfer-plan`, `/api/transfer-speed`, `POST /api/clipboard/send`, `/api/clipboard/transfer`, `/api/transfers`, `/api/transfers/clear`, `GET /api/transfers/download`, `/api/direct/send`, `/api/direct/list`, `/api/direct/stop`, `/api/direct/resume`, `/api/direct/status`, `/api/direct/chunk` |
| Policy, recap, migrate | `GET/POST /api/policy`, `GET /api/migrate`, `GET /api/recap`, `POST /api/recap/note`, `GET /api/recap/export` |
| Pairing | `GET /api/pair`, `POST /api/pair/token`, `/api/pair/revoke` |
| Panel HTML and join | `GET /`, `/join`, `/join/join.cmd`, `/join/fbx.exe`, `/join/fbx-linux`, `/join/hub-install.sh`, `/j/<code>` |

The UI is embedded at compile time: `src/server.rs` uses `include_str!("dashboard.html")` and `include_str!("join.html")`. No separate asset server is needed.

### Library

- `src/lib.rs` exposes all modules as `pub mod`. The CLI and panel use the same library.
- `src/main.rs` is the command shell and holds some CLI logic; `src/server.rs` holds the HTTP coordinator and most route handlers.
- Dependencies: `serde`, `serde_json`; `windows-sys` on Windows; `libc` on Unix; optional `gpui`/`gpui_platform` for the `panel` feature. `Cargo.lock` is committed.
- Release profile uses thin LTO, one codegen unit and strip.

## 5. Merge modes

Pick one mode before changing code. Mode A has the least risk.

| Mode | How | Best for | Main work |
|---|---|---|---|
| A. Sidecar process | Keep `fbx.exe` and `fbx-board.exe` as separate binaries. The host product starts or links to `fbx panel` and talks to the token-gated HTTP API or CLI. | Fastest merge; different language or UI. | Start/stop the sidecar, keep its token secret, choose port and data folder, test the API handshake. |
| B. Rust library | Add the `fbx` crate as a path or git dependency. Call `fbx::server`, `fbx::store`, `fbx::launch` and other modules from host code. Keep the CLI binary if useful. | Host product is Rust and wants one binary. | Rename crate or binary on collision; change hardcoded config folder, env prefix, ports, route prefix and token header; keep embedded UI and existing API tests. |
| C. Full product merge | Rebrand and fold code, UI, docs, board and site into the host product. One auth, one data folder, one entry point. | One product with a shared UI and identity. | Mode B work plus auth bridging, data migration, docs and site merge, board move, renamed product strings (`bufferx`, `fbx`, `Bufferx`). |

### Collision list for modes B and C

| Item today | Where | Change if needed |
|---|---|---|
| Crate name `fbx`, lib name `fbx` | `Cargo.toml` | Rename crate/lib and imports. |
| Binaries `fbx`, `fbx-board`, optional `fbx-panel` | `Cargo.toml` | Rename or keep side by side. `Start Bufferx.cmd` and packaging refer to `fbx.exe`. |
| Config folder `fbx` | `store::config_dir` in `src/store.rs` | `%APPDATA%\fbx` on Windows, `~/.config/fbx` on Unix, fallback `<profiles>/.fbx`. Change in one function and migrate old data by copy, not by moving profiles or logins. |
| Profiles folder `profiles/` | `store::root` (default `./profiles`) | Keep per-PC. It holds Freebuff logins. Never copy to another PC or commit. |
| Env prefix `FBX_` | many modules and `src/main.rs` | Keep or rename. Full list in section 6. |
| Ports 8787 and 8788 | `server.rs`, `main.rs`, docs | `--port` exists. Sync startup shortcut args, firewall rule and join link. |
| Routes `/api/*`, `/hello`, `/join*`, `/j/<code>`, `/` | `src/server.rs` | Add a host prefix or proxy. Keep the token gate on every API route. Keep POST JSON and Origin checks. |
| Header `X-FBX-Token` and `X-FBX-Pair-Token` | `server.rs`, `agent.rs`, `direct_transfer.rs`, `dashboard.html` | Change in one server client layer and probe tests. |
| `/hello` app value `bufferx` | `server.rs` | Update LAN panel probe and docs if rebranded. |
| Browser storage keys `fbx_token`, `fbx_*` | `src/dashboard.html` | Rename together; old saved values are harmless user preferences. |
| Project markers `.freebuff/fbx-policy.json`, `.freebuff/fbx-needs.json`, `.freebuff/fbx-writer-lock.json` | `policy.rs`, `needs.rs`, `live_copy.rs` | These live in user project folders. Renaming needs a migration path for existing projects. `.freebuff/project-id` is Freebuff's own marker; do not rename it. |
| Startup shortcut `Bufferx Panel.lnk` | `packaging.rs` | Update name and args if the product is renamed. |
| Public text and URLs | `README.md`, `site/src/index.html`, `docs/`, `tools/board.rs` | Rebrand only in the host repo. Keep private docs off public pages. |

## 6. Data, files and environment

### Per-user config folder

Windows `%APPDATA%\fbx`; Linux `~/.config/fbx`; fallback `<profiles>/.fbx`.

| File or folder | Content |
|---|---|
| `registry.json` | PCs, profiles, accounts, projects, copies, needs, tool scan state. |
| `accounts.json` | Account id to label, person and profile map. |
| `panel_token`, `panel-link.txt`, `join-link.txt`, `join-long-link.txt` | Panel secret and saved links. Mode 0600 on Unix. Never commit or log. |
| `pairing.json`, `agent-pair-<id>.json` | Join tokens and paired PC secrets; only SHA-256 hashes are kept on the coordinator. |
| `coordinator.json`, `job_results/` | Command center PCs, jobs and returned snapshot bodies. |
| `filemap.json`, `filemaps/<pc>.json` | File map for this PC and for agents. |
| `metrics.jsonl`, `audit.jsonl` | Append-only metrics and audit log. Tokens are redacted on export. |
| `tasks.json` | Human-created tasks. No prompt text. |
| `tool-scan.json`, `probe.json`, `hooks.json` | Tool scan, probe result and hook registry state (override paths exist). |
| `transfers/`, `direct-transfers/` | Transfer queue, inbox and resumable direct transfer offers and parts. |
| `live-copy/`, `local-edit/` | Live copy records, writer locks and local edit checkouts. |
| `hub/` | Hub snapshot workspaces. |
| `transfer-sources.json` | Kept-source records for delete and rollback. |

Other config files exist (for example the transfer speed history and panel state); check the module headers in `src/` before a migration. Override environment variables exist for tests (section below).

### Project folder files

| Path | Owner | Purpose |
|---|---|---|
| `.freebuff/project-id` | Freebuff | Stable project id. Bufferx reads it; never edits it. |
| `.freebuff/fbx-policy.json` | Bufferx | `exclusive` or `shared`, allowed account ids. File wins over cached registry value. |
| `.freebuff/fbx-needs.json` | Bufferx | Tool, GPU, OS and resource needs. |
| `.freebuff/fbx-writer-lock.json` | Bufferx | Writer lock on the live copy. |

### Environment variables

- Core: `FBX_PROFILES`, `FBX_MAX`, `FBX_DISK_FLOOR_GB`, `FBX_MEM_WARN_GB`, `FBX_TIMEOUT`, `FREEBUFF_EXE`, `FBX_HUB_DIR`, `FBX_URL`, `FBX_TOKEN`, `FBX_JOIN_TOKEN`, `FBX_NO_OPEN`, `FBX_LINUX_BIN`.
- Subsystems and tests: `FBX_MAIN_STATE`, `FBX_SCAN_ROOTS`, `FBX_AUDIT_FILE`, `FBX_TASKS`, `FBX_TOOL_SCAN`, `FBX_PROBE`, `FBX_HOOKS_FILE`, `FBX_PAIRING_FILE`, `FBX_AGENT_PAIR_DIR`, `FBX_LIVE_COPY_DIR`, `FBX_LOCAL_EDIT_DIR`, `FBX_DIRECT_DIR`, `FBX_TRANSFER_SPEED`, `FBX_TRANSFER_SOURCE_FILE`, `FBX_STARTUP_DIR`, `FBX_SHORTCUT_*`.
- Standard: `APPDATA`, `HOME`, `XDG_CONFIG_HOME`, `LOCALAPPDATA`, `TEMP`/`TMP`/`TMPDIR`.

## 7. What is ready and what is still open

### Ready to reuse

- Profile isolation, start/stop/restart, full process-tree stop, ready detection, port, memory, logs and lock clearing.
- Discovery of Freebuff accounts, projects and policies; project needs and policy enforcement before start; scoped unlock.
- Command center: panel and coordinator, local and remote agents, paired PCs, human-confirmed jobs, file map, snapshot Apply/Discard, wait estimate, metrics and audit.
- Home and Drive views, responsive layout (one column on narrow screens), keyboard focus, needs strip, details drawer, PC filter and remote profile actions from a paired PC.
- Network scan, ping, clipboard text, file send/fetch/relay, direct PC-to-PC transfer with resume and stop.
- Live copy model, writer lock, copy guard with three options, archived read-only copies, transfer plan, verify, keep-source, delete-source and rollback, guarded local edit.
- Tasks, Where suggestion core, router, waiting list, Move workflow, Recap and journal, packaging (portable zip, startup shortcut, uninstall), hooks registry.
- Hub snapshot pack, verify, return and apply (local side). The hub-side runner is not built.
- Board generator, public site build and CI checks.

### Not built, partial or unverified

- **Tiles view** (real Freebuff windows tiled with tabs) is planned, not built.
- **Phone view** (remote over Tailscale, QR pairing) is planned.
- **Where bar UI** and full action routing are partly built: the Where engine, `fbx where`/`fbx route` and `/api/where`/`/api/route` exist; UI rows remain Next/Later in SPEC.
- **Login expiry detection and one-click sign-in** are planned. **Account list colour/edit** is partial.
- **Tool Hub**: snapshot local commands exist; hub job runner, thin tools, GPU lease, hub desk and capsules are planned.
- **Cross-person shares** stay off until Freebuff answers (Q12).
- **Real hardware runs**: two-PC LAN job, clipboard and transfer; real Freebuff window focus and multi-account sign-in; 8-hour soak (`T175`); second-PC network/clipboard checks; real Linux/Omarchy run. These need the user and real PCs.
- **Open PRs** (not merged on `main`): #46 for `agent/local-buffy/T032` (compact Drive layout and 800 ms refresh), and #45 draft for `agent/local-buffy/T175` (safe soak harness).
- **Known CI issue** (Dec 16): `test (windows-latest)` fails on `main`; `test (ubuntu-latest)` passes. Recheck before you rely on Windows CI.
- **Open decisions**: D2 (architecture), D3 (phone transport), D4 (phone scope), D5 (Omarchy worker), D6 (co-driver depth), D8 (share model), D11 (editing model), D15 (new feature meaning). **Open questions**: Q12, Q13, Q16, Q17, Q19, Q21, Q22. Lists live in [SPEC.md](SPEC.md) sections 9 and 11.

## 8. Merge checklist

1. **Pick the mode** (A, B or C) and name the owner for each item: crate, binaries, product label, config folder, env prefix, port, route prefix, token header.
2. **Check the target stack.** If Rust, match the toolchain and merge `Cargo.toml` dependency versions. If not Rust, use mode A.
3. **Decide auth.** Keep the shared token gate, or put a host auth proxy in front of every `/api/*` route. Never leave an unauthenticated API. Keep the POST JSON and same-origin `Origin` checks. If you add per-user auth, update `docs/SECURITY.md`.
4. **Decide state ownership.** Copy or migrate `%APPDATA%\fbx` data by copy. Never move `profiles/` or logins between PCs or into a repo. Keep data per PC.
5. **Resolve collisions** from the table in section 5: binary/crate names, config folder, env prefix, ports, routes, headers, browser storage keys, project marker names and product strings.
6. **Keep the safety rules** in section 3 and the guard tests. Do not add a prompt box, endpoint calls, synthetic input, auto-start or bypass code.
7. **Move the docs or link them.** Keep `SPEC.md`, `HANDOFF.md`, `SECURITY.md` and this page reachable from the host docs. If the host has its own board, move cards and then retire `fbx-board`; otherwise keep `board/board.json` as the source and regenerate views. Never copy board totals into hand-written docs.
8. **Rebuild and check** with the commands in section 9. Fix failures; do not hide them.
9. **Decide the public surface.** Keep the private repo private until Freebuff answers in writing. Keep private docs, tokens, profiles and board details off public pages. Update or retire the Bufferx site and launch note only from the product owner's instruction.
10. **Cut over with a back path.** Keep the old `fbx.exe` and data folder until the merged build passes. The sidecar mode is the easiest rollback.

## 9. Commands to check the merged result

Run from the repo root. All commands below are the same checks the repo CI uses.

```bash
cargo test --lib
cargo test --bin fbx-board
cargo check --all-targets
cargo run --release --quiet --bin fbx-board -- --check
bun tools/check-dashboard.js
bun tools/build-site.js --check
cargo build --release --bin fbx --bin fbx-board
```

Smoke test a temp panel without touching real profiles:

```bash
# In Git Bash; use a temp APPDATA and FBX_PROFILES folder.
./target/release/fbx.exe panel --port 8799
# Open the printed link, or test the API:
curl -i http://127.0.0.1:8799/hello
curl -i http://127.0.0.1:8799/api/state
# The second call must return 401 without the token.
# With the token header from the printed link it must return 200.
```

Board commands:

```bash
cargo run --release --quiet --bin fbx-board -- --claim T123 --agent <name>
cargo run --release --quiet --bin fbx-board -- --done T123 --agent <name>
```

Linux static build: see [LINUX.md](LINUX.md). New user setup: [NEW-USER.md](NEW-USER.md). Hub PC handoff: [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md).

## 10. Questions for the merge owner

Answer these before a deep merge. None blocks a sidecar proof.

1. What is the target product and repo? Is it Rust?
2. Do we keep the names `fbx` and Bufferx, or rebrand?
3. Sidecar, library, or full merge?
4. Does the host have its own auth? Should Bufferx use it, or keep the shared token as the local service secret?
5. Which config folder, env prefix, port, route prefix and header names should the merged product use?
6. Does the host have a board, docs folder and public site? Move Bufferx cards and docs into them, or keep both?
7. Who keeps the Freebuff policy answers and the private-repo decision?
8. Which existing Bufferx features must work on day one, and which can stay on the board?

## 11. First hour for the receiving agent

1. Read `README.md`, `docs/SPEC.md` section 5.1 and `docs/HANDOFF.md` (facts not to learn twice).
2. Run the checks in section 9 and note what passes or fails.
3. Start a temp panel on a spare port with a temp `APPDATA` and `FBX_PROFILES`. Check `/hello`, `/api/state` without a token (must be 401), and with the token (must be 200).
4. Pick the merge mode and list every collision to rename.
5. Answer or send the questions in section 10 to the merge owner.
6. Make one small end-to-end proof: host reads `/api/state` from a temp panel, or calls one `fbx::` library function. Then report what you checked and what you could not check.
