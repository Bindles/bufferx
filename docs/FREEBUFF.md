# Freebuff source, license and upstream register

Checked Dec 15, 2026. Recheck monthly (FR-E1) and after each Freebuff desktop update.

## What is open, what is not

| Part | Source | License | Notes |
|---|---|---|---|
| Freebuff repository | https://github.com/CodebuffAI/freebuff | Apache-2.0 at the root | CLI, agents, runtime, SDK, docs, evals |
| `freebuff/` folder | same repo | MIT (its own README) | CLI build, e2e tests, website tooling |
| `packages/` | same repo | Apache-2.0 (root) | `agent-runtime`, `code-map`, `llm-providers` |
| Freebuff Desktop app | Not in the public repository | Closed (installed binary) | Installers are signed; source not published as of Dec 15, 2026 |
| Freebuff website / trust page | https://freebuff.com/trust | - | Says "CLI, agents and SDK are open source under Apache-2.0"; Desktop listed as a separate product |

Consequence: Bufferx can contribute to and fork the open repository. It cannot modify Freebuff Desktop's source, because we do not have it. Patching, decompiling or injecting the installed Desktop app is forbidden by the Terms and is not done (SPEC 5.4, D9).

Repo visibility (D19, Dec 15, 2026): keep this repo, the docs and the draft email private for now. Revisit a public release in a few months, after Freebuff answers Q12 and Q13 in writing. A private repo does not change the Terms: they apply to use, not only to publication, and the proxy/relay and device clauses still apply to a private tool.

## Terms of Service (read Dec 15, 2026)

Two texts exist:
- https://freebuff.ai/terms-of-service - updated 09/02/2026, effective September 2, 2026. This is the text in force on Dec 15, 2026.
- https://freebuff.com/terms-of-service - updated November 25, 2026, effective December 26, 2026.

The quote table below comes from the November 25 text (effective Dec 26, 2026). Its headings match the September 2 text as seen in search results, but this register has not quoted the September 2 text word for word. Apply the stricter reading now. Before relying on a clause, open the text in force and confirm the exact wording.

| Rule | Quote |
|---|---|
| One account per person | "Each person may hold one free account, which may be used across our products. Duplicate, alternate, secondary, or shared accounts are not allowed, and you may not let another person use your account." |
| No providing access to others | "Resell, rent, proxy, relay, or otherwise provide access to Service, or to the free access it offers, to other people, applications, or services, whether or not you charge for it." |
| Official product only | "Access free AI model inference except through normal use of an official Company product that offers it. You may not call the underlying servers or endpoints directly or through scripts, custom clients, wrappers, integrations, or third-party software." |
| Human present | "Use a bot, script, macro, headless browser, autonomous agent, or similar automation to operate our products or submit requests. A human must initiate each session and remain actively present while it runs. Automation performed by our products after a human starts a session is allowed." |
| Identity lock | Verify only with your own genuine identity. A false or duplicate identity can suspend every associated account, including accounts on the same device. |
| Device signals | Device and network signals (Fingerprint, application identifiers, networks) detect duplicate, shared and automated accounts. Accounts may be limited, asked to verify, or suspended. |
| No reverse engineering | "Reverse engineer, decompile, or derive Service's source code or underlying components, except where law permits." |
| Paid plans | Paid plans add usage on top of free; plan limits and prices can change. They do not change the one-person rule or allow sharing. |

## What Bufferx does with these rules

Believed allowed (L0, L1) - written confirmation requested (T118, T122).
This is our reading, not Freebuff's confirmation. The multi-profile pattern and cross-person use carry risk under the proxy/relay and device-signal clauses. Keep them opt-in and wait for the written answer.

- Launch, stop and isolate the official desktop app: `Freebuff.exe --user-data-dir=...`, separate state prefix, own TEMP.
- Use separate data folders so one account's profile never mixes with another (one account = one profile per PC; accounts belong to different people per D7).
- Read local state files to show profiles, projects, ports, memory and logs.
- Move, resize, show and hide the real Freebuff windows for Tiles view. The human types in the real app.
- Start and stop sessions on a human click or tap. Show state and logs on the phone.
- Hand chat to the official Freebuff mobile app; offer a remote-desktop guide as fallback.
- Contribute to the open repository and ask for Desktop features in writing.

Forbidden (never build):
- Any call to Freebuff or model inference endpoints, local or remote. No custom client, wrapper, proxy or relay.
- Any synthetic input: no typing into Freebuff, no clipboard+paste macro, no UI automation, no post/submit prompt, no auto-approve, no browser/electron injection.
- Any auto-start, scheduled start, unattended queue execution, or auto-retry that submits work. A "waiting list" waits for a human click.
- Any account creation, rotation, lending, or one person operating several accounts.
- Any patch, decompile, repack, DLL injection or hook of the closed Desktop app.
- Any hiding of Bufferx or another process from Freebuff, token extraction, or telemetry tampering.
- Cross-person sharing before Freebuff answers Q12 in writing (FR-F14).

## Phone path

The open repository README states that Freebuff's iOS and Android apps let you "follow and continue your chats from your phone, including chats running on your computer while Freebuff Desktop is open." That is the honest chat path:
- Bufferx phone view: state, needs-you, start and stop sessions, focus. No prompt box.
- "Continue in Freebuff": links to the official app.
- Fallback: RDP or VNC to the real PC window over the private network (human drives; Bufferx sends no input).

## Supported-hook registry (Dec 16, 2026; T123)

`src/hooks.rs` (`fbx hooks`) lists only the Freebuff integration points Bufferx uses. Each entry has a source, a basis and a checked date:

| Hook | Kind | What Bufferx does | Source | Basis | Checked |
|---|---|---|---|---|---|
| `flag.user-data-dir` | flag | Starts the official app with one data folder per profile (`--user-data-dir=<profile>/userdata`) | docs/FREEBUFF.md, src/launch.rs | tested-local | 2026-12-16 |
| `env.desktop-state-path` | env | Keeps each profile state prefix separate (`FREEBUFF_DESKTOP_STATE_PATH=<profile>/state`) | docs/FREEBUFF.md, src/launch.rs | tested-local | 2026-12-16 |
| `env.temp-isolation` | env | Gives each copy its own TEMP, TMP and TMPDIR (`<profile>/tmp`) | docs/FREEBUFF.md, src/launch.rs | tested-local | 2026-12-16 |
| `state.main-state-file` | state | Reads the main app state file to clear only accountId/apiHost for allowed projects, with a backup (`~/.config/freebuff-desktop/state.json`) | src/lock.rs, docs/HANDOFF.md | tested-local | 2026-12-16 |
| `state.profile-state-prefix` | state | Reads profile project locks and policy (`<profile>/state`, app writes state.json and backups) | src/store.rs, src/lock.rs | tested-local | 2026-12-16 |
| `mobile.ios` | mobile_app | Links to the official iOS app to follow or continue chats; Bufferx never automates it | https://github.com/CodebuffAI/freebuff README (mobile apps) | documented-official | 2026-12-16 |
| `mobile.android` | mobile_app | Links to the official Android app to follow or continue chats; Bufferx never automates it | https://github.com/CodebuffAI/freebuff README (mobile apps) | documented-official | 2026-12-16 |

The Desktop app source is closed, so the five flag, env and state entries are marked `tested-local`, not official published hooks. The two mobile apps are named in the open repository README recorded above. No undocumented automation is listed.

`fbx hooks --check` records the app signature (path, size and modified time) plus optional `FREEBUFF_VERSION` in `<config_dir>/hooks.json` (override `FBX_HOOKS_FILE`); when the app changes it marks every hook for recheck and exits 1 until a human rechecks and runs `fbx hooks --confirm`. `fbx hooks --disable <id> --reason TEXT` turns off only that hook's feature, and `--enable <id>` turns it back on.

## Open repo survey (Dec 15, 2026; T142)

Cloned `https://github.com/CodebuffAI/freebuff` at commit `b81bf46ac5bc4644f453b008d22497674b381a10` to a temp folder on LEGIONPC. `CONTRIBUTING.md` says this is a public mirror of a private source tree: accepted PRs are ported into the private repo and exported back, so a PR is not merged in place. Accepted public paths: `cli/`, `sdk/`, `common/`, `agents/`, `packages/agent-runtime/`, `packages/code-map/`, `packages/llm-providers/`, `freebuff/` (excluding the private web app), `scripts/tmux/` and public docs. Do not add backend, database, billing, deployment or secret-management code.

### Code areas

| Path | What is there | Upstream use |
|---|---|---|
| `cli/src/` | Terminal CLI: `entry.ts`, `index.tsx` startup, `cli-args.ts`, command router and commands, config dir, terminal title, login loopback server, update-restart helpers | Main place for CLI flags, commands, docs and tests |
| `cli/scripts/build-binary.ts`, `freebuff/cli/build.ts` | Compile the CLI binary for `linux-x64`, `linux-arm64`, `darwin-x64`, `darwin-arm64` and `win32-x64` | CLI build and Linux CLI binary; not the Desktop app |
| `sdk/src/`, `sdk/scripts/build.ts` | `@codebuff/sdk` ESM/CJS bundles and `.d.ts` generation | SDK changes and SDK build |
| `packages/agent-runtime/` | Agent loop, prompts, compaction, tools, task checks | Runtime changes |
| `packages/code-map/`, `packages/llm-providers/` | Code-map parsers and model providers | Parser/provider changes |
| `agents/` | Agent definitions (base2/base3, file-explorer, browser-use, reviewer, etc.) | Agent prompt and tool changes |
| `common/src/` | Shared code and desktop-cloud constants/types | Shared contracts; comments point at closed `freebuff-desktop` paths |
| `freebuff/` | CLI build/release, e2e tests, release wrapper; `freebuff/web/` is not exported | CLI release and e2e only |
| `docs/`, `README.md`, `WINDOWS.md` | Public guides, Windows notes, testing policy | Docs and launcher guidance |
| `freebuff-desktop/` | **Not in the public clone** | Desktop source is still closed; requests need T122/T118 |

### Where each upstream ask would live

1. **Multi-window / multi-account mode:** Desktop source is absent, so this is a written request (T122), not a public PR. The CLI already isolates settings and logins with an absolute `FREEBUFF_CONFIG_DIR` (`cli/src/utils/config-dir.ts`, exposed in `cli/src/utils/env.ts` and `cli/src/types/env.ts`); it is not documented in the public README. A docs/test change for that env var could live in `README.md`, `cli/src/utils/__tests__/config-dir.test.ts` and the CLI env tests. CLI multi-process use does not add Desktop multi-window.
2. **Account label in the window title:** CLI terminal titles live in `cli/src/utils/terminal-title.ts` (prefix `Freebuff: `) and are set on submit in `cli/src/chat.tsx` (`setTerminalTitle(draft)`). A CLI profile/account label would go there plus a new test beside `cli/src/utils/__tests__/terminal-*.test.ts`. The Desktop window title needs closed source.
3. **Open-project deep link or flag:** CLI already has `--cwd <directory>` in `cli/src/cli-args.ts`; startup applies it in `cli/src/init/init-app.ts` (`process.chdir`), and the project picker is in `cli/src/index.tsx`. A new project flag or validation would live in `cli-args.ts`, `init-app.ts` and `cli/src/__tests__/cli-args.test.ts`. A Desktop deep link needs closed source.
4. **Linux Desktop build:** Desktop is closed. The CLI already targets Linux through `cli/scripts/build-binary.ts` (`linux-x64`, `linux-arm64`) and `freebuff/cli/build.ts`; that is a CLI binary, not a Linux Desktop app.
5. **Documented local read-only API:** the public repo has no general local state API. The only local HTTP server found is the login loopback server in `cli/src/login/loopback-server.ts` (`Bun.serve`). CLI run state is stored under the config dir (`cli/src/utils/run-state-storage.ts`) but has no documented read-only API. A CLI status command or loopback endpoint would live in `cli/src/commands/` and a new module, wired in `cli/src/index.tsx`; the Desktop local status API needs closed source.
6. **Per-profile auto-update opt-out:** the npm launcher updates in `cli/release-core/launcher.js` (`checkForUpdates`); a search for `NO_UPDATE`, `DISABLE_UPDATE` or `SKIP_UPDATE` found no opt-out. A CLI opt-out would live in `launcher.js`, `cli/release-core/README.md` and the launcher tests under `cli/src/__tests__/` and `cli/src/__tests__/release/`. The Desktop updater is closed.
7. **Launcher guidance:** public docs only (`README.md`, `WINDOWS.md`, `CONTRIBUTING.md`, `docs/testing.md`). The Terms question and cross-person sharing answer are not code; wait for T118/T122 and FR-F14.

### Build steps tried on LEGIONPC (Windows, Dec 15, 2026)

- Host: Bun `1.4.2`; repo pins Bun `1.3.14` in `.bun-version` and `package.json` (`engines.bun`, `packageManager`).
- `git clone --depth 1 https://github.com/CodebuffAI/freebuff.git` **worked**: commit `b81bf46`, 2,670 files.
- `bun install --frozen-lockfile` **worked** with Bun `1.4.2`: 666 packages in 80.9 s; lockfile unchanged.
- `bun run build:sdk` **failed** with Bun `1.4.2`: `dts-bundle-generator` 9.5.1 threw `TypeError: undefined is not an object (evaluating 'ts.sys.getCurrentDirectory')` in `check-diagnostics-errors.js` (TypeScript 5.5.4).
- `bun run build:freebuff` **failed at the same SDK step**; no `cli/bin/freebuff` binary was produced.
- Tried the pinned Bun: `bun x bun@1.3.14 --version` reported `1.3.14`; `bun x bun@1.3.14 install --frozen-lockfile` **worked** (139 packages, 14.9 s); `bun x bun@1.3.14 run build:sdk` and `run build:freebuff` **failed with the same `dts-bundle-generator`/`ts.sys` error**. The version pin alone did not fix it on this Windows PC.
- `bun up` from the README **ran Bun's dependency update**, not Docker services: it installed 139 packages and changed `package.json`/`bun.lock` in the temp clone. The public root `package.json` has no `up` script, so that README command is stale or belongs to the private tree.
- **Docker:** `docker` is not installed on this PC (`docker: command not found`), so Docker services and the README's local-development path were not tested.
- **`.env.local`:** the public clone has no `.env.example`, `.env.local.example` or `.env.local` (`.gitignore` allows the two example names but they are not exported). No secrets were created or read. The build failed before any missing-`.env.local` check; full services were not tested.
- **Not tried:** `bun dev` / `bun start-cli`, the full `bun test` suite, a Linux build, Docker Compose services, and an upstream PR (needs T124/T125).

Result: clone and dependency install work; the CLI build is blocked at the SDK declaration step on this Windows PC; Docker and `.env.local` are not available; Desktop source is still absent. Recheck the build on Linux/CI or with a working declaration step before opening any upstream PR.

## Upstream asks (for T122)

1. Supported multi-window, multi-account mode: let one install run several signed-in windows, each with its own data folder and session. Today Bufferx uses separate `--user-data-dir` copies, which works but is unofficial.
2. Account label in the window title or a documented local title source. Today the tile labels come from Bufferx's own map.
3. Open-project deep link or CLI flag: focus a project in a chosen profile window from a launcher.
4. Linux desktop build. Bufferx needs it for the Omarchy PC.
5. Documented local read-only API for state: version, profile, project, port, login state, session list. No prompt or inference endpoints needed.
6. Per-profile opt-out from auto-update, or an updater that respects `--user-data-dir`.
7. Published guidance for launchers that start several copies for different people on one PC: what is allowed, what triggers device checks, how to avoid false flags.
8. Written answer on cross-person PC sharing: one person's own account and own project, on another person's PC, with the PC owner's grant (Q12).

## Draft email (send yourself; T118 and T122)

To: support@freebuff.com
Subject: Questions about a local multi-profile launcher for separate people on shared PCs

Hello Freebuff team,

I am building Bufferx, a free local launcher and panel for Windows PCs shared by several people (roommates and family), each with their own Freebuff account. It does not call your servers; only the official app talks to Freebuff. It starts the official Freebuff desktop app with separate `--user-data-dir` folders and separate state files, one per person's account, shows state and logs, tilts and arranges the real app windows, and stops sessions. A human starts every session and types every prompt in the official app. We do not automate prompts, call inference endpoints, or modify the desktop app.

I want to stay within your Terms and would value your written guidance:
1. Is launching the official desktop app once per account with separate data folders, for different people who each have one free account on one shared PC, acceptable?
2. Is it acceptable for a person to use their own account and their own project on a friend's PC, with the PC owner's permission and with the friend using their own account too? (We will keep this feature off until you confirm.)
3. Does the desktop app support any documented local hooks for state or launch that a launcher should use?
4. Is the desktop app source available, or would you accept upstream contributions for multi-window support, a project deep link, a Linux desktop build, or per-profile auto-update control?
5. Any advice to avoid false device-sharing flags when several people use one PC?

Thank you for your time and for Freebuff.

[Your name]

## Guardrails review checklist (use before any Freebuff-related feature)

- [ ] No inference endpoint, no local orchestrator prompt POST, no WebSocket prompt send.
- [ ] No synthetic keyboard, mouse or clipboard input into Freebuff.
- [ ] No auto-start, scheduled start or unattended queue.
- [ ] No account creation, rotation or lending.
- [ ] No binary patch, decompile, injection or telemetry change.
- [ ] Only documented flags and the official mobile app.
- [ ] Sharing features are behind the written-answer gate (FR-F14).
- [ ] SPEC 5.1 updated if the Terms or Freebuff's answer changes.

## Sources

- GitHub repository: https://github.com/CodebuffAI/freebuff (read Dec 15, 2026). `freebuff/` README says MIT; root says Apache-2.0; `packages/` lists agent-runtime, code-map, llm-providers.
- Trust page: https://freebuff.com/trust (snippet read Dec 15, 2026).
- Terms: https://freebuff.com/terms-of-service (updated Nov 25, 2026, effective Dec 26, 2026) and https://freebuff.ai/terms-of-service (last updated Sept 2, 2026).
- README mobile apps and desktop worktrees: repo root README (read Dec 15, 2026).
