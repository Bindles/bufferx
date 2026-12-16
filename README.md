# Bufferx (`fbx`)

The control room for Freebuff work across your own accounts and PCs. Run several real Freebuff accounts on one PC, each with its own login. No extra Windows users for isolation.
Bufferx is for different people, each with their own account. Freebuff allows one free account per person, and free accounts on one device share the daily pool. Bufferx drives the official Freebuff apps only: every session and prompt is started by a human. Read [SPEC 5.1](docs/SPEC.md) before you plan accounts or sharing.

The finished product in the spec has two views:
- **Drive view (default):** the small panel for steering 2 to 4 accounts. One lane per account, state, project, last line, one main action. Keyboard first.
- **Tiles view (opt-in):** the real Freebuff windows for each account, tiled with tabs, like opening them by hand.

Today: the CLI works on Windows; a static Linux binary builds; the **Command center** works: `fbx panel` opens a local dashboard and coordinator, `fbx agent` joins another PC, and the panel opens on the built **Drive view** (default tab: account lanes for this PC and every paired PC, a PC filter, needs-you strip, details drawer, per-PC Start all / Stop all, keyboard 1-4 and Enter; Start, Stop, Restart and **Open window** act on the PC that owns the account and the real Freebuff window opens there). The panel also shows accounts, jobs, file map, fleet, live PC stats and metrics. With no terminal command, double-click `fbx.exe` or `Start Bufferx.cmd`: the simple **Home** screen opens in your browser by default, and **Show all tools** reveals the full tabs. The **Network** tab finds other Bufferx panels on the LAN (it scans once by itself on first open), pairs PCs, and moves clipboard text and files between joined PCs (send, fetch with Download, or relay; 0 to 16 MB per file). Existing Freebuff accounts and projects can be moved in from the **Move workflow** tab; see [docs/MOVE-WORKFLOW.md](docs/MOVE-WORKFLOW.md). The **Recap** tab shows what got done today, last session and this week, and exports Markdown or a shareable HTML page; see [docs/RECAP.md](docs/RECAP.md). The 3060 hub can join with one line as a systemd user service; see [docs/HUB-TOOLS.md](docs/HUB-TOOLS.md). The GPUI panel is an earlier optional window. Tiles view, phone, Where engine and hub capsules are planned in the spec and board. Do not open a prompt box in Bufferx: every prompt goes in the real Freebuff window. Other PCs that joined before v2.13 run an old agent: their accounts stay hidden in Drive and account control is refused with an update message. Agents from before v2.12 also cannot send files or pull their clipboard to the panel; they still receive clipboard text. On that PC, run the join script again to update the agent.

## Start here

| Read this | What it gives you |
|---|---|
| [AGENTS.md](AGENTS.md) | Rules for multiple agents working at once: shared kanban, claim, done, block and release commands, hot files, checks and pull request style |
| [docs/SPEC.md](docs/SPEC.md) | Complete product spec v2.57: Command center, Drive view, Network view, Pair a PC join flow, clipboard and file transfers, Move workflow, Recap and journal, live PC stats, Tiles view, Where engine, live copy, phone, fleet, Tool Hub (Workshop mode), honest use, Freebuff upstream policy |
| [docs/SECURITY.md](docs/SECURITY.md) | Security review: trust model, token gate for every route, old-agent guard, path and command checks, what is fixed and what remains |
| [docs/board.html](docs/board.html) | **Board website:** Kanban board, estimates, days left, finish dates, filters, needs-you list |
| [docs/TASKS.md](docs/TASKS.md) | Board agent view (same data as the website). Pull the top Ready card |
| [docs/BOARD.md](docs/BOARD.md) | How the Kanban works: columns, estimates, update rules, generator commands |
| [docs/FREEBUFF.md](docs/FREEBUFF.md) | Freebuff source and license register, Terms rules, upstream asks, draft email |
| [docs/SETUP.md](docs/SETUP.md) | Your setup today: PCs, emails, projects, project rules, open questions |
| [docs/NEW-USER.md](docs/NEW-USER.md) | Steps for another person to set up a PC, with every command |
| [docs/MOVE-WORKFLOW.md](docs/MOVE-WORKFLOW.md) | Move existing Freebuff accounts and projects into Bufferx: checklist, sign-in, scan files, daily work and retire the old workflow |
| [docs/RECAP.md](docs/RECAP.md) | Recap and journal: today, last session, this week, notes, share/download, privacy and API |
| [docs/HUB-TOOLS.md](docs/HUB-TOOLS.md) | Omarchy hub: one-line agent service, tool install stages, test jobs and what is still planned |
| [docs/TOOLHUB.md](docs/TOOLHUB.md) | Tool Hub contracts: every field and file owner for capsules, hub jobs, snapshots, wrapper, quota, audit, Where, auth, port forward and desk |
| [docs/HANDOFF.md](docs/HANDOFF.md) | What works now, facts not to learn twice, and how to continue |
| [docs/SPEED.md](docs/SPEED.md) | Speed experiment: numbers, what changed, what is left |
| [docs/LINUX.md](docs/LINUX.md) | Build and run fbx on Linux (Omarchy) |
| [docs/HUB-OMARCHY-HANDOFF.md](docs/HUB-OMARCHY-HANDOFF.md) | Handoff for the 3060 hub PC: wipe Windows + Dell recovery, Omarchy-only install, Wi-Fi/NVIDIA checks, Deskflow input, energy plan, agent communication |

## Quick check

```bash
cargo build --release
./target/release/fbx.exe doctor
./target/release/fbx.exe discover
./target/release/fbx.exe panel
```

**No terminal needed:** double-click `fbx.exe` (or `Start Bufferx.cmd` in this folder). With no command, `fbx.exe` starts the panel on your home network, opens the simple **Home** screen in your browser by itself, and reuses the saved link if the panel is already running. Press **Add account**, then **Sign in / Start**. The **Show all tools** button opens the full set of tabs.

All commands and the full first-run steps are in [docs/NEW-USER.md](docs/NEW-USER.md).

## Command center (built)

`fbx panel` starts the local dashboard and coordinator on `http://127.0.0.1:8787` (use `--port <n>` if that port is busy). The local PC is also a worker. Every panel mode uses a shared token: if you do not give `--token`, it loads the saved token from `%APPDATA%\fbx\panel_token` or creates one. Open the printed link (it includes the token); the page opens on the simple **Home** screen (big account cards and three plain steps), and **Show all tools** shows Drive, Overview, Move workflow, Accounts, Work, Files, Network, Fleet and Recap. `--open` opens the panel link in your browser when the panel is ready.

```bash
# one PC
./target/release/fbx.exe panel

# home LAN: binds 0.0.0.0, creates or reuses a saved token, saves panel and join links
./target/release/fbx.exe panel --lan --port 8788

# easiest join: type the short Pair a PC link (http://<panel-ip>:8788/j/<8 digits>) on the other PC
# pair a PC: make a one-time join token on the panel PC, then start the agent with it once
./target/release/fbx.exe pair token
./target/release/fbx.exe agent --coord http://192.168.1.20:8788 --token "<secret>" --join-token "<join token>" --tags rust,node
# list paired PCs or revoke one (its old token is refused and it drops from the PC list)
./target/release/fbx.exe pair list
./target/release/fbx.exe pair revoke <pc-id>
# same binary, explicit mode names (T108)
./target/release/fbx.exe serve agent --coord http://192.168.1.20:8788 --token "<secret>" --join-token "<join token>" --tags rust,node
./target/release/fbx.exe serve coordinator --lan --port 8788

# map files on this PC (or pass folders)
./target/release/fbx.exe files scan
./target/release/fbx.exe files scan C:/Project/typex
./target/release/fbx.exe files find note

# see PCs and phones on this network (scan wakes ARP; ping gives latency/TTL)
./target/release/fbx.exe net --scan
./target/release/fbx.exe net --ping 192.168.1.1

# one live PC list from the running panel: state, copies, sizes, last sync
./target/release/fbx.exe pcs
./target/release/fbx.exe pcs --json

# direct PC-to-PC file pull over HTTP (resumable, progress and stop)
./target/release/fbx.exe transfer-direct send typex --file C:/Project/typex/assets.zip --to second
./target/release/fbx.exe transfer-direct list
./target/release/fbx.exe transfer-direct stop D001
./target/release/fbx.exe transfer-direct resume D001
# verify a finished transfer: file count, SHA-256 checksums, git fsck and open test
./target/release/fbx.exe verify-transfer typex --from C:/Project/typex --to D:/Backup/typex
# task objects: visible before start; Where suggests a PC first; no prompt text
./target/release/fbx.exe task create C:/Project/typex --account main --action build --note "run tests"
./target/release/fbx.exe task list
./target/release/fbx.exe task start TK001 --confirm-human
./target/release/fbx.exe task cancel TK001
./target/release/fbx.exe route TK001
./target/release/fbx.exe route C:/Project/typex --account main --action build
# supported Freebuff hooks: source, checked date and recheck after an app update
./target/release/fbx.exe hooks
./target/release/fbx.exe hooks --check
# live copy guard: held lock or offline home PC, with wait / move / read-only options
./target/release/fbx.exe copy-guard typex write --holder bob
./target/release/fbx.exe copy-guard typex transfer
./target/release/fbx.exe copy-guard typex open
# local edit: explicit checkout, visible sync-back-before-run state and guarded sync
./target/release/fbx.exe local-edit typex checkout --holder alice --checkout-pc laptop --checkout-path D:/work/typex
./target/release/fbx.exe local-edit typex status
./target/release/fbx.exe local-edit typex run-check
./target/release/fbx.exe local-edit typex sync --holder alice
./target/release/fbx.exe local-edit typex cancel --holder alice
```

What works: one live PC list with state (free, busy, stale or offline), copies, sizes and last sync (`fbx pcs`, `GET /api/pcs`, Fleet tab); paired PCs with one-time join tokens and revoke (`fbx pair token`, `fbx pair list`, `fbx pair revoke <pc>`; unpaired PCs are refused); Drive lanes for this PC and every paired PC with a PC filter, keyboard 1-4, Enter, Esc, needs-you strip, details drawer, PC and offline chips, remote start/stop/restart/open-window and per-PC Start all / Stop all; add and edit accounts; start, stop, restart and open the real window (Open window focuses a running profile's visible window on Windows); queue a human-confirmed shell/tool command on `auto` or a named PC; require tags; send a copy of a project and return only changed files for Apply or Discard; search the file map across PCs; see wait estimates with their basis; see 14-day metrics, charts and attention lines; copy the agent command from Fleet; see live CPU, RAM, disk, uptime and tool tags for every joined PC; add journal notes and export a recap from the **Recap** tab (`fbx recap` in the terminal); list every project with its policy, account, copies and home PC with `fbx projects`; show or change one project's policy with `fbx policy <project> [exclusive [account] | shared [account,...]]`, or open the **Change policy** dialog from Migrate project rows, the Drive Where bar or the Start blocked dialog to toggle accounts with a warning and an audit line; scan installed tools, OS, RAM and disk with `fbx tools [--refresh] [--json]`; run a real probe of tool versions, login state and GPU with `fbx probe [--json]`; show or edit project needs with `fbx needs <project> [add <tool> | remove <tool> | set gpu|os|ram|disk|notes <value> | clear <field> | version <tool> <ver> | remove-version <tool>]` and per-action rules with `fbx needs <project> action <action> gpu on|off | add <tool> | remove <tool> | notes <text> | clear` (detected from manifests plus `.freebuff/fbx-needs.json`; the Drive Where bar shows action needs and render adds a GPU need); show a transfer plan before any byte moves with `fbx plan <project> [--from PC] [--to PC] [--mode move|copy]`; record a live copy with its home PC, copies and last synced time and take, check or release its writer lock with `fbx live-copy <project> [home <PC> | add-copy <PC> <PATH> | lock <holder> | release <holder> | writable | synced]` (the lock file in `.freebuff/fbx-writer-lock.json` names the holder; only the home copy is writable); send a Git repo snapshot as a bundle plus working tree with excludes and verify the same commit and dirty files with `fbx transfer-git <project> [--from <path>] --to <path> [--apply]` (dry run by default); send a folder without Git as a zip or 7z archive with excludes and per-file SHA-256 checksums verified on the target with `fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply]` (dry run by default; `--format 7z` uses an installed 7-Zip); copy a folder once and then send only new or changed files with `fbx transfer-delta <project> [--from <path>] --to <path> [--apply]` (dry run by default; changed target files block the next transfer); pull a file straight from the panel PC to a paired PC in resumable HTTP chunks with progress and stop using `fbx transfer-direct send <project> --file <path> --to <pc>` (plus `list`, `stop <id>` and `resume <id>`; file bytes do not go through the browser or a phone); read or export the audit log of starts, stops, unlocks, transfers, jobs, deletes and policy changes with `fbx audit [--tail N] [--kind K] [--json] [--export FILE|-]`. Verify a finished local transfer with `fbx verify-transfer <project> [--from <path>] --to <path>` (file count, SHA-256 checksums, git fsck and open test; a passed check archives the old copy and the open guard warns on archived copies with `Open read-only` or `Move home here` (`fbx live-copy <project> open|move-home ...`). Check out a local edit with a visible sync-back-before-run state and guarded sync with `fbx local-edit <project> checkout|sync|run-check`. Keep the source with `fbx transfer-source keep <project> --from <path> --to <path>`; delete moved source files only after verification and your explicit yes with `fbx transfer-source delete-source <id> --confirm-source-delete`; undo with one click using `fbx transfer-source rollback <id>` (plain move vs copy words with `fbx transfer-source explain move|copy`; profiles, logins and secrets are never in the transfer list). Route a task or project to a PC with an allowed account, tools and a free copy slot with `fbx route <project|task-id> [--account A] [--action X]` (a full PC returns a waiting entry, and a PC without the project copy shows a transfer offer). Show the one waiting list across PCs with `fbx waiting` (per-PC copy cap, ready or waiting items; nothing starts by itself). Create visible human tasks with a Where suggestion before anything starts and start or cancel them by hand with `fbx task create|list|show|start|cancel` (no prompt text is stored or sent). The Network tab shows the local PC, router and devices on the same IPv4 subnet (phones appear as guesses from the MAC; private MACs are labeled `Private address`), with ping diagnostics and names for other Bufferx panels found on the LAN; use the **Pair a PC** card to open a short join link on the other PC (it shows an 8-digit code in the URL, so you do not copy the long token link; the long link stays under a details row). The page offers `Join-Bufferx.cmd` for Windows, a PowerShell one-liner, and a static Linux binary or `curl` one-liner. After a PC joins, **Clipboard between PCs** moves text from any PC to any PC (panel to PC, PC to panel, or PC to PC), and **Files between PCs** sends a file to another PC (`Downloads/Bufferx` there), fetches a file from another PC into the panel inbox with a Download button, or relays PC to PC. One file at a time up to 16 MB; clipboard text up to 512 KB. Each transfer shows its status, saved path and any error. PCs on an old agent show **Old agent** and **Copy join link**; their accounts stay off Drive until you rerun the join script there to update. Phones can be seen and pinged but cannot receive clipboard text or files. Clipboard text, files and the token cross the LAN over plain HTTP; use LAN mode only on your home network.

Jobs are tool commands, not Freebuff prompts. A human queues every job; there is no scheduler or auto-start. Jobs run as your OS user with your tools. The command center never stores a password and never submits a prompt. In LAN mode, treat the token like a password: anyone who has it can queue commands on this PC.

## Direct PC-to-PC transfer (built)

Send one file from the panel PC to a paired PC over your LAN or tailnet. The target PC pulls 256 KiB chunks directly from the panel PC with the shared token, so file bytes never go through the browser or a phone. A stopped transfer keeps its partial file and resumes from the same offset.

```bash
.\target\release\fbx.exe transfer-direct send typex --file C:\Project\typex\assets.zip --to second
.\target\release\fbx.exe transfer-direct list
.\target\release\fbx.exe transfer-direct stop D001
.\target\release\fbx.exe transfer-direct resume D001
```

The target agent must be updated (new `direct` capability) and online. Files are saved to `Downloads\Bufferx` on the target PC without overwriting. `profiles/`, secret or token files, logs and Bufferx data files are refused. Progress and stop are in the CLI and API only; the panel dashboard list and buttons are not built yet. The direction is panel PC to paired PC only for now; phone approval and real two-PC tests wait for later cards.

## Live copy guard (built)

One copy of a project is the live (writable) home copy; other copies are archived. A session, editor or other writer can hold the copy with a writer lock. While it is held, a second writer, a move or a transfer is refused with the holder's name and three options: wait for the holder, move the live copy after release, or open another copy read-only. If the home PC is offline, writes and transfers are refused with the home PC's name and the same three options: wait for it to come online, move the live copy, or open another copy read-only. No silent fork is made.

```bash
.\target\release\fbx.exe live-copy typex lock editor-alice --kind editor
.\target\release\fbx.exe copy-guard typex write --holder bob
.\target\release\fbx.exe copy-guard typex transfer
.\target\release\fbx.exe copy-guard typex open --json
.\target\release\fbx.exe live-copy typex release editor-alice
```

The guard checks also apply to transfer plans (`locked_by` and `guard_options`), direct transfer send and chunk routes, and `GET /api/copy-guard`. A read-only open never carries edits, so a stale copy cannot be edited by accident.

## Local edit (built)

Editing on another PC without moving the home copy is a local edit. The checkout is explicit and takes the home writer lock, so two writers never overlap. Status always shows whether sync back is required; build and run stay refused with `sync back before run` until the guarded sync copies the changed safe project files back, verifies the home copy and releases the lock. A changed home copy or changed checkout file stops sync. Cancel releases the lock and leaves the home copy unchanged. Profiles, logins, secrets and `.freebuff` control files never move.

```bash
./target/release/fbx.exe local-edit typex checkout --holder alice --checkout-pc laptop --checkout-path D:/work/typex
./target/release/fbx.exe local-edit typex status
./target/release/fbx.exe local-edit typex run-check
./target/release/fbx.exe local-edit typex sync --holder alice
./target/release/fbx.exe local-edit typex cancel --holder alice
```

`GET /api/local-edit?project=<name>` returns the visible state and `POST /api/local-edit` runs `status`, `checkout`, `sync`, `cancel` or `run-check`. Requirement FR-X6. Bufferx never runs AI or replaces Freebuff's editor.

## Tasks (built)

A task is a small human-created record: project, account, action, note and the PC that Where suggests. Create it first to see the Where suggestion before any file moves or any session starts. Bufferx stores no prompt text and never submits prompts or starts Freebuff; starting a task only records your start, then you do the work by hand in the real Freebuff window.

```bash
./target/release/fbx.exe task create C:/Project/typex --account main --action build --note "run tests"
./target/release/fbx.exe task create C:/Project/new-feature --account main --action start   # new path: Where first, no folder made
./target/release/fbx.exe task list
./target/release/fbx.exe task show TK001
./target/release/fbx.exe task start TK001 --confirm-human            # record your start
./target/release/fbx.exe task start TK001 --confirm-human --pc 3060-hub --job J003
./target/release/fbx.exe task cancel TK001
```

The Work tab also has a Tasks card with the same create form, suggestion lines and Start/Cancel buttons. The HTTP API adds `GET/POST /api/tasks`, `POST /api/tasks/start` and `POST /api/tasks/cancel`; starting needs `confirm_human: true`. Tasks live in `%APPDATA%\fbx\tasks.json` (override `FBX_TASKS`).

## Waiting list (built)

The waiting list is one list across all PCs. Each PC has its own copy cap. Running copies count first, then created tasks take the free slots in creation order. On a PC with cap 4, the first 4 tasks are ready and the 5th task waits. A waiting task shows its position, the full PC with used/max copies, and the next choices. If a slot frees up (a task is cancelled or a copy stops), the next build marks the waiting task ready. Bufferx never starts a task by itself; a human starts each ready item with `fbx task start <id> --confirm-human`.

```bash
.\target\release\fbx.exe waiting
.\target\release\fbx.exe waiting --json
```

The output lists every PC with used/max copies, running copies, ready tasks, free slots and full state, then each task in the one list as ready or waiting. `GET /api/waiting` returns the same list as JSON (token-checked).

## Verify a transfer (built)

After a local transfer, check the target before you trust or delete the source:

```bash
.	argeteleasebx.exe verify-transfer typex --from C:Project	ypex --to D:Backup	ypex
.	argeteleasebx.exe verify-transfer typex --from C:Project	ypex --to D:Backup	ypex --json
```

It checks the file count (missing and extra files), SHA-256 checksums for every included file, opens every target file and each `.zip` archive, and runs `git fsck` plus a HEAD commit match when the project is a Git repository. The first mismatch stops verification with the path and reason, and the command exits non-zero. Caches, profiles, logs and secret files are skipped on both sides.

## Keep the source and roll back (built)

Move and copy are explained in plain words: in move mode the source stays and becomes archived until you say it can be deleted; in copy mode the source is never deleted. Profiles, logins and secrets never move and are never in the transfer list.

```bash
.\target\release\fbx.exe transfer-source explain move
.\target\release\fbx.exe transfer-source keep typex --from C:/Project/typex --to D:/Work/typex --mode move
.\target\release\fbx.exe transfer-source list
# delete only transferred project files after verification and your explicit yes
.\target\release\fbx.exe transfer-source delete-source SRC001 --confirm-source-delete
# one-click rollback: source becomes home again; deleted files come back from the verified target
.\target\release\fbx.exe transfer-source rollback SRC001
```

`keep` runs verification first and refuses to record an unverified transfer. Deletion re-checks every target file, removes only the recorded project files from the source and leaves `profiles/`, logins, `.env`, keys, logs and caches in place. Rollback sets the source copy home again, marks the target copy archived in the live-copy record and refuses while a writer lock is held or if any file changed. The transfer plan (`fbx plan`) shows the same plain words, the kept-source note and the protected paths; `GET /api/transfer-source` lists records and `POST /api/transfer-source` runs explain, keep, delete-source or rollback.
After a passed check, the verified copy becomes the home copy and the old copy is marked archived in the live-copy record. A failed check changes nothing. Use `--from-pc`, `--to-pc` (default local PC) and `--no-archive` to control this.

Archived copies are read-only. Opening one for edit is refused with a warning, the home copy location and two choices: open read-only, or move home here (refused while a writer lock is active).

```bash
.\target\release\fbx.exe live-copy typex open LAPTOP C:\work\typex --read-only
.\target\release\fbx.exe live-copy typex open LAPTOP C:\work\typex          # edit request: refused with options
.\target\release\fbx.exe live-copy typex move-home LAPTOP C:\work\typex
```

`POST /api/live-copy` adds `open` (`pc`, `path`, `read_only`, `holder`) and `move-home` (`pc`, `path`). Bufferx never runs AI or replaces your editor.

## Supported hooks (built)

Bufferx uses only a small list of documented or tested Freebuff integration points: the `--user-data-dir` flag, the desktop state env vars, the main and profile state files, and the official iOS/Android apps. Each entry has a source and a checked date.

```bash
.\target\release\fbx.exe hooks
.\target\release\fbx.exe hooks --check
.\target\release\fbx.exe hooks --confirm
.\target\release\fbx.exe hooks --disable mobile.ios --reason "app link changed"
```

After a Freebuff update, `fbx hooks --check` exits 1 and marks every hook for recheck until you recheck and run `fbx hooks --confirm`. A broken hook disables only its feature. No prompt or input automation is listed.

## Packaging, startup and uninstall (built)

On a PC with the release build, make a portable zip for a new Windows PC:

```bash
cargo build --release --bin fbx --bin fbx-board
.\target\release\fbx.exe package zip --out bufferx-portable.zip
```

The zip holds `fbx.exe`, `fbx-board.exe`, `README.md`, `docs/NEW-USER.md` and `docs/SPEC.md` only. It never includes `profiles/`, logs, tokens or board files. Copy it to the new PC, unzip it to a folder such as `C:\Tools\fbx`, and run `.\fbx.exe doctor`. Rust and a linker are not needed on that PC.

Start the LAN panel at sign-in without admin rights:

```bash
.\fbx.exe package startup
.\fbx.exe package startup --remove
```

This writes `Bufferx Panel.lnk` to your Startup folder (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup`). The shortcut runs `panel --lan --port 8788` with the folder where you ran the command as its working folder.

Remove the program files later and keep your data:

```bash
.\fbx.exe package uninstall
```

Uninstall asks first (or use `--yes`). It removes only `fbx.exe`, `fbx-board.exe` and the Bufferx startup shortcut. `profiles/` (logins), project folders and fbx data in `%APPDATA%\fbx` stay.

Export the audit log to a file:

```bash
.\fbx.exe audit --export C:\Users\me\Documents\audit.txt
```

`--export` refuses `..`, secret or token file names, paths inside `profiles/`, the live audit log itself and an existing file without `--force`. Token-like values are redacted in text and JSON exports.

## Move your workflow

Existing Freebuff user? Bufferx reads the accounts and projects already on this PC and moves your daily work into the panel; the full guide is [docs/MOVE-WORKFLOW.md](docs/MOVE-WORKFLOW.md). Start the panel with `--lan`, open the panel link, then open the **Move workflow** tab. Create a **profile** (one separate Freebuff data folder and login for one account) for each account found, press **Sign in / Start** and sign in once in the real Freebuff window, then press **Scan project files**. Use **Accounts** (Start all, Stop all), **Work**, **Files** and **Network** for your day. When the tab shows **Ready to retire the old workflow**, stop using the old workflow. The terminal shows the same checklist: `fbx migrate` or `fbx migrate --json`.

## GPUI panel (optional earlier window)

The GPUI panel runs over the same core: profile list with state, port and memory; start, stop, restart, open folder; live log. It needs the Windows SDK 10.0.26100 (`fxc.exe` and `rc.exe`). Run it from the Bufferx project folder:

```bash
export GPUI_FXC_PATH="C:/Program Files (x86)/Windows Kits/10/bin/10.0.26100.0/x64/fxc.exe"
cargo run --release --features panel --bin fbx-panel
```

The binary is `target/release/fbx-panel.exe`. Profiles are read from `./profiles`, so start it from the project folder. The Drive view is built in the Command center (SPEC 5.11), not in the GPUI panel. Tiles view is specified in SPEC 5.5 and 6.4 and is not built yet.

## Tool Hub (Workshop mode)

The 3060 PC is the Tool Hub: the user reports Windows 11 and the Dell recovery partition are wiped and **Omarchy only** is installed (500 GB disk, no dual boot); see [docs/HUB-OMARCHY-HANDOFF.md](docs/HUB-OMARCHY-HANDOFF.md). It lends open-source tools, GPU time and a remote desktop. **Freebuff runs on each PC, not on the hub:** the hub holds no account or login. That limit is about the hub only; one Bufferx panel on your main PC can still see and control the accounts on every paired PC from the Drive view (SPEC 5.12). The hub can join today as a normal Bufferx worker with one line: the join page serves a token-checked `/join/hub-install.sh` that installs a systemd user service with live stats and tool tags. See [docs/HUB-TOOLS.md](docs/HUB-TOOLS.md) for the install stages and test jobs. Capsules, Where routing and the hub desk are still planned: SPEC 5.6, FR-H1..H15, epic E13, milestone M12. Contract fields and file owners for T145-T158 are in [docs/TOOLHUB.md](docs/TOOLHUB.md).

## Board and website

The task board has one source: `board/board.json`. The agent view (`docs/TASKS.md`) and the website (`docs/board.html`) are generated from it and always match.

```bash
cargo run --release --bin fbx-board             # regenerate both views
cargo run --release --bin fbx-board -- --check  # fail if views are stale
start docs/board.html                           # open the website on Windows
```

The generator and the website show live totals, remaining days, buffer and finish dates. Do not copy them into hand-written docs; they drift. Open `docs/TASKS.md` for the next Ready card.

## Work with more than one agent

All agents share one kanban in `board/board.json`. The rules are in [AGENTS.md](AGENTS.md). Each agent uses a stable name, claims one Ready card with `fbx-board --claim <id> --agent <name>`, works on its own branch, and finishes with `--done <id> --agent <name>`. One Doing card per agent. A blocked card keeps its claim and frees the Doing slot; the owner resumes it with `--claim` again. `--release <id> --agent <name>` works only for the claim owner. Generated views (`docs/TASKS.md`, `docs/board.html`, `site/src/board-summary.json`) are never edited by hand. A cloud agent starts by reading [AGENTS.md](AGENTS.md), getting access to the private repo, pulling `main`, and claiming a Ready card; one card is one pull request.

## Published

- **Live site:** https://bufferx-5d57ea.freebuff.site - public product page with roadmap totals from `board/board.json` only. No private docs, board links, profiles or tokens. Source: `site/src/index.html`; build: `bun tools/build-site.js`; deploy manifest: `site/dist/manifest.json`; site ID: `site/site-id.txt`.
- **Repository:** https://github.com/Bindles/bufferx is **private** for now (T162, D19). Do not make it public until Freebuff answers in writing. CI runs on GitHub Actions (`.github/workflows/ci.yml`).
- **Release:** `v0.2.0` with Windows `fbx.exe` and Linux static `fbx-linux` binaries on the GitHub Releases page.

Security: every panel mode (loopback too) needs its shared token for `/api/*`; POST calls also need `Content-Type: application/json` and refuse cross-origin `Origin`. LAN mode is for your home network only. See [docs/SECURITY.md](docs/SECURITY.md).

Read [docs/SETUP.md](docs/SETUP.md) first. Run `fbx discover`; it fills the map from the machine. Answer only what it marks unknown.
