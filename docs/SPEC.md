# Bufferx spec

Version 2.52 - Dec 16, 2026. Status: living. This file is the product truth.
Task truth is `board/board.json`. It renders to [TASKS.md](TASKS.md) (agent view) and [board.html](board.html) (human view). The board rules are in [BOARD.md](BOARD.md).

**In one minute.** Bufferx is the control room for Freebuff work across your own accounts and PCs.
One login per profile, no extra Windows users. For different people; one free account per person (5.1).
The default **Drive view** is small: 2 to 4 accounts, state, project, last line, one main action. Steering 4 accounts should feel better than steering one.
The opt-in **Tiles view** shows the real Freebuff windows for each account, tiled with tabs, like opening them by hand.
Projects belong to accounts, not PCs. A **Where** engine picks the PC that has the tools for a job. Edits happen on the PC that holds the live copy.
The phone uses the official Freebuff mobile app for chat. Bufferx's phone view shows state and starts or stops sessions.
Bufferx drives the official Freebuff apps only. Every session and every prompt is started by a human. No bots, no custom clients, no limit bypass (5.1).
A **Command center** (5.7, built) is the local dashboard and coordinator: `fbx panel` shows every account, job, file map, PC and metric; `fbx agent` joins other PCs; a human queues a shell/tool command, a free PC runs it, and file changes come back for Apply or Discard. The local PC is also a worker. A **Network** tab (5.8, built) shows PCs and phones on the local network with basic diagnostics, finds other Bufferx panels by name, pairs another PC with a short join link and 8-digit code, and moves clipboard text and files between any two joined PCs. A **Move workflow** tab (5.9, built) imports the accounts and projects already on this PC, guides one sign-in per profile and a project scan, and shows when the old workflow can be retired. A **Recap & journal** tab (5.10, built) shows what got done today, last session and this week from local sessions, jobs and your notes; it exports Markdown or one self-contained HTML page for your website or a friend. Every PC now sends **live stats** (CPU, RAM, disk, uptime, tools) on register and heartbeat, so Fleet and Network show the other PCs, not just their names. The **Drive view** (5.11-5.12, built) is the default tab: account lanes for this PC and every paired PC, a PC filter, remote control of accounts on their own PC, a needs-you strip, a details drawer and keyboard control; Tiles view, phone, Where and hub capsules remain planned.
A **Tool Hub** (Workshop mode, 5.6) lets one PC lend its open-source tools to the other PCs on the home LAN: remote jobs, thin CLI wrappers and a remote desktop for GUI tools. Freebuff runs on each PC; the hub never holds accounts. One panel can still see and control the accounts on every paired PC (5.12).

## 0. How this file stays alive

1. This file is the single truth for what the product is. `board/board.json` is the single truth for what remains.
2. Every requirement has an id, one acceptance test, and a status: `Built`, `In progress`, `Next`, `Later`, `Decision`, `Dropped`. `Later` means planned, not dropped.
3. Every task names requirement ids (FR-*) and a milestone. A task is done only when its "Done when" line is true. Setup and decision tasks name a question (Q*) or a decision (D*).
4. Estimate = focused days. One focused day = 6 hours. The board adds a 25% buffer and shows calendar weeks and finish dates.
5. Change a decision only in section 9, with a date. Do not rewrite history silently.
6. SETUP.md holds the real machines, emails and project rules. Link to it; do not copy it.
7. The board has one source: `board/board.json`. `docs/TASKS.md` and `docs/board.html` are generated; never edit them by hand. Run `cargo run --release --bin fbx-board` after a board change.

## 1. What Bufferx is

A control room for Freebuff work across your own PCs and the accounts of different people.
It launches one real Freebuff desktop copy per profile, checks project rules before a start, shows the state of every account, and moves projects between PCs when that is worth the cost.
Two views share one core:
- **Drive view (default).** The minimum needed to run 2 to 4 accounts. One lane per account. State, project, last line, main action. Details on demand. Keyboard first.
- **Tiles view (opt-in full view).** The real Freebuff windows, moved into a tile grid or tabs by Bufferx. You see and use the same app you would open by hand. Bufferx does not embed, redraw or inject into it.

A project has needs (tools, versions, GPU, OS). A PC has tools. The **Where** engine matches them, explains the choice, and steers you to the right PC for start, edit, build or run.
Editing follows the files: one live copy on one home PC. You edit there through a remote editor; Freebuff does the code edits. Copies do not drift.
The phone is a remote. Chat goes through Freebuff's official mobile app. Bufferx shows state and starts or stops sessions on a human tap.
All of this runs inside Freebuff's rules (5.1). Bufferx never replaces Freebuff, never calls its inference, and never operates it by script.
One PC can be a **Tool Hub**: it lends open-source tools, GPU time and a remote desktop to the other PCs on the home LAN. The hub lends tools, not accounts (5.6).

## 2. Who it serves

The real setup is in [SETUP.md](SETUP.md). Jobs:

| Job | Success looks like |
|---|---|
| J1 Two people, one PC | Two real windows, two logins, no extra Windows users, no lock errors. Three is the stretch test (5.1) |
| J2 Keep exclusive projects exclusive | A project owned by one account refuses other profiles with a clear message and a fix |
| J3 Work from the phone | Read state, start or stop a session, and continue chat in the official Freebuff app; files and tokens stay home |
| J4 Change the PC | "Bring this project here" with cost, progress, verify, rollback |
| J5 Know what needs me | One queue across accounts and PCs: login expired, stopped, blocked, disk low, offline |
| J6 Add a person or a PC | Guide plus wizard; 20 minutes to two accounts |
| J7 Use another person's PC | With the PC owner's grant, a person runs their own project with their own account; ownership stays with the project |
| J8 Steer 4 accounts | Start, see, switch and stop 4 accounts from Drive view with no terminal and no clutter |
| J9 Full view | Opt in to Tiles view; the 4 real Freebuff windows sit in a grid with tabs; typing goes to the real app |
| J10 Right PC for the job | Ask for a task; Bufferx names the PC with the tools, why, and one button to go there |
| J11 Edit on the right PC | Edit a project on its home PC through a remote editor; no stale copies |
| J12 Improve Freebuff | Work upstream in the open repo; request Desktop features in writing; never patch closed binaries |
| J13 Share the hub's tools | The 3060 PC holds the open-source tools; other PCs run builds, tests, GPU jobs and CLI commands there and use a remote desktop for GUI tools; Freebuff runs on each PC and the hub holds no accounts; one panel can still control accounts on every paired PC (5.12) |

## 3. Words

| Word | Meaning |
|---|---|
| Account | One Freebuff login (an email) |
| Profile | One account on one PC: own data folder, own login, own copy |
| Project | A folder you work on. Identity = `.freebuff/project-id`, not the path |
| Copy | One project's files on one PC |
| Live copy / home PC | The one writable copy of a project and the PC that holds it (5.2) |
| Session | A running Freebuff copy working on a project |
| Policy | Which accounts may open a project: `exclusive` (one) or `shared` (many) |
| Drive view | The default panel: small lanes per account, keyboard first |
| Tiles view | The opt-in full panel: real Freebuff windows in a grid or tabs |
| Tile | One real Freebuff top-level window moved into a rectangle by Bufferx |
| Need | What a project or action requires: tool, version, GPU, OS, RAM, disk |
| Tool scan | The list of tools and versions on a PC, with GPU and resources |
| Where engine | Matches needs to tools on each PC and suggests the best PC |
| Where bar | The small panel strip that shows the suggested PC, the reason and Change |
| Share | A PC owner's grant that lets a named person run their own project on that PC |
| Task | A work item: project, account, action, suggested PC. Started by a human (5.1) |
| Transfer | Moving or copying a project between PCs |
| Panel | Desktop window, the control room |
| Phone | Responsive web UI over the same data; chat hands off to the official app |
| Co-driver | The pane that explains state and offers the next action |
| Board | `board/board.json`: the Kanban source for agents and humans |
| Tool Hub / Workshop | The PC with role hub that hosts tool capsules, jobs and a remote desktop |
| Capsule | A versioned, open-source-only tool environment: a Linux container for CLI/GPU tools, or the Omarchy desktop session for GUI tools |
| Tool manifest | The list of tools, versions and licenses a project or capsule needs |
| Hub job | A human-started command or batch job that runs in a capsule on the hub and returns logs, artifacts or a patch |
| Thin tool | An opt-in local wrapper named like a CLI tool (`cargo`, `node`) that forwards one command to the hub capsule |
| Hub desk | A remote desktop session to the hub for GUI tools, on a locked snapshot of the project |
| Command center | The local dashboard plus coordinator started by `fbx panel`; the local PC is also a worker |
| Job | A human-started shell/tool command with a target PC, tags, project folder, timeout and returned files |
| Worker | The local worker thread or a remote agent that claims one job at a time |
| File map | Per-PC list of project roots and files: pc, project, root, relative path, size, modified, extension |
| Wait estimate | Estimate with basis: average job time, samples, busy worker time, jobs ahead, eligible workers |
| Metrics event | One local line: time, kind, profile, PC, job, title, duration, detail; never a secret or file body |

## 4. Data model

| Entity | Fields that matter |
|---|---|
| PC | id, name, os, cpu, gpu, ram, free disk, role (main/work/server/hub), online, agent version, cap, last seen, tools (5.3), tool scan time; for a hub: capsules, OS/container runtime, queue, hub address |
| Tool | name, version, path, ok (probe result); for GPU: model, VRAM, CUDA |
| Account | id (Freebuff account id), email/label, person, colour; never a password |
| Profile | id (PC + account), data folder, login state (ok / expired), last started |
| Project | id, name, policy, allowed accounts, needs, home PC, notes, preferred PC |
| Copy | project id, PC, path, bytes, git status, last synced, state (home / archived) |
| Session | id, profile, project, state, port, pid, attention, started at |
| Task | id, project, account, action (start/edit/build/run), suggested PC, note, state, created by, started by (human), log link |
| Transfer | id, project, from PC, to PC, mode, bytes, method, state, verify result |
| Share | id, PC, person, allowed project ids, limits (sessions, days, window, disk), state, granted by, revoked at |
| Approval | id, kind, target, requested at, device, decision. Bufferx does not approve things inside Freebuff |
| Device | id, name, public key, last seen, revoked |
| Policy store | `<project>/.freebuff/fbx-policy.json`: project id, policy, allowed account ids, updated at, updated by |
| Needs store | `<project>/.freebuff/fbx-needs.json`: tools, versions, gpu, os, min ram/disk, notes |
| Account map | `%APPDATA%\fbx\accounts.json` (Windows) or `~/.config/fbx/accounts.json` (Linux): account id, label/email, person, profile |
| Registry | `%APPDATA%\fbx\registry.json` (Linux: `~/.config/fbx/registry.json`): PCs, tools, profiles, accounts, projects, copies, shares |
| Board | `board/board.json`: epics, milestones, tasks, estimates; rendered to TASKS.md and board.html |
| Tool capsule | id, name, version hash, kind (cli / gpu / gui), base image or desktop, tools (name, version, license), warm state, size, owner |
| Tool manifest | project id, tools (name, min version), license rule (open source only), capsule hint, updated at |
| Hub job | id, project, person, mode (snapshot / thin tool / gui desk), command, capsule, state, queued, started, ended, exit, bytes synced, log, artifacts, quota used |
| Hub quota | person, max CPU cores, RAM, GPU minutes, disk GB, concurrent jobs; used now |
| Command center state | `%APPDATA%\fbx\coordinator.json`: PCs, jobs, next job id, updated; local only |
| Job result | `%APPDATA%\fbx\job_results\<jobId>\snapshot.json`: returned files, base64 bodies, paths; deleted on Discard |
| File map store | `%APPDATA%\fbx\filemap.json` for this PC; `%APPDATA%\fbx\filemaps\<pc>.json` for agents |
| Metrics store | `%APPDATA%\fbx\metrics.jsonl`: append-only events; 14-day summaries in the panel |

Rules:
- A project id does not change when the folder moves or the PC changes.
- A profile belongs to exactly one account and one PC. A copy belongs to exactly one PC.
- A project has one home PC and one live copy (5.2).
- Account ids are not emails. The map is filled once; nothing asks for what discovery already knows.

## 5. Core rules

### 5.1 Honest use and account limits (read before M1)

Freebuff's Terms of Service and the open repository set hard limits. Two texts exist: the Sept 2, 2026 text (in force on Dec 15, 2026) and the November 25, 2026 text (effective Dec 26, 2026). We read the November text on Dec 15, 2026 and apply the stricter reading now; verify exact wording against the text in force before relying on a clause. The register and quotes are in [FREEBUFF.md](FREEBUFF.md). These are facts, not choices:

| Fact | Source |
|---|---|
| Free limits apply to each person, not each account. "Each person may hold one free account... Duplicate, alternate, secondary, or shared accounts are not allowed, and you may not let another person use your account." | Terms, Free Access and Human Use |
| No resale, rent, proxy, relay, or other provision of access to the Service or its free access, to other people or applications, paid or not. | Terms |
| Free AI inference only through normal use of an official Freebuff product. No direct calls to servers or endpoints, scripts, custom clients, wrappers, integrations, or third-party software. | Terms |
| No bot, script, macro, headless browser, autonomous agent or similar automation to operate the products or submit requests. "A human must initiate each session and remain actively present while it runs." Automation performed by Freebuff's own product after a human starts a session is allowed. | Terms |
| Identity lock: identity verification is one person, one account. A false or duplicate identity can suspend every associated account, including accounts on the same device. | Terms, Identity Verification |
| Device and network signals detect duplicate, shared and automated accounts. Free accounts on one device share the daily pool. | Terms; FAQ; 5.1 facts from Dec 14 |
| The desktop app is single-instance by default. The lock is per data folder, so separate `--user-data-dir` folders run separate copies. An account switch retires the old device session. | App code (Dec 14) |
| No reverse engineering, decompiling or deriving source or components, except where law permits. | Terms, Prohibited Uses |
| Open source: `github.com/CodebuffAI/freebuff`, Apache-2.0 at the root; CLI folder says MIT. It contains the CLI, agents, runtime and SDK. As of Dec 15, 2026 the Desktop app source is not in that repository. | GitHub, read Dec 15, 2026 |
| Freebuff's own mobile apps (iOS and Android) can follow and continue chats running on your PC. Freebuff Desktop runs parallel agents in git worktrees. | Repo README, read Dec 15, 2026 |
| Paid plans add usage on top of free. They do not change the one-person, one-account rule or allow sharing. | Terms, Subscriptions |

What this means for Bufferx:
1. **Official app only.** Bufferx launches, stops, finds and arranges the real Freebuff desktop app. It never calls Freebuff inference or local inference endpoints, and never builds a custom Freebuff client or headless agent.
2. **No synthetic input.** Bufferx does not type into, inject scripts into, or post prompts for you. No macros, no UI automation, no prompt box that submits to Freebuff. A human types in the real app or in Freebuff's official mobile app.
3. **Human in the loop.** A human starts every session and stays present while it runs. Bufferx may start the app on a click or tap, focus its window, and show state and logs. It does not schedule starts, auto-start a queue, auto-retry prompts, or start a session on its own. "Waiting list" means a list a human starts.
4. **One person, one account.** Bufferx never creates, rotates, shares or operates accounts. D7 = A: the 4 groups belong to different people (girlfriend and roommates), two per PC. One PC shares its free daily pool.
5. **Phone chat goes through the official Freebuff mobile app.** Bufferx's phone view shows state and starts or stops sessions on a human tap. "Continue in Freebuff" opens the official app. A remote-desktop link to the real PC window is the fallback. Bufferx does not submit prompts.
6. **Cross-person shares are gated.** A share lends a PC, not an account: each person uses their own account, with both people's consent. Ask Freebuff in writing first (Q12). The device-sharing signals apply; a PC owner can see files on their own disk. Share stays off until that answer is recorded (D14, FR-F14).
7. **Paid plan is fine for your own account.** It does not buy extra accounts, account lending, or automation.
8. **Freebuff changes go upstream.** Work in the open Apache-2.0 repo, send Desktop feature requests in writing, use documented hooks only. Never patch, decompile or inject the closed desktop app (5.4).
9. **Editing is done by Freebuff's agents.** Bufferx never runs its own AI. It opens the right project on the right PC and arranges the window.
10. **Rules change.** Re-read the Terms each month. If a rule blocks a feature, the feature is gated or dropped, not worked around.
11. **Confirmation is pending.** The multi-profile launch pattern and cross-person use are our reading of the rules, not Freebuff's written confirmation. We asked in writing (T118, T122). Keep both opt-in and change the spec if the answer says otherwise.
12. **The hub lends tools only.** Freebuff profiles, logins, tokens and accounts never run on or move to the Tool Hub. A hub job is a tool job, not an AI session (5.6).

### 5.2 Files, live copy and editing

1. Every project has one **home PC** and one live copy: the writable copy. Other copies are archived read-only copies.
2. You edit on the home PC. The editor goes to the files: VS Code Remote-SSH over the private network (Tailscale), or a browser editor on the home PC. On the home PC itself, the normal editor opens.
3. Freebuff does the code edits. Bufferx opens the right folder, window or editor, and shows logs and state. It is not an AI editor and does not replace Freebuff.
4. While a session, edit or transfer holds the live copy, no second writer and no move starts. The lock is a file in the project (`.freebuff/fbx-writer-lock.json`) and names its holder, kind, PC and expiry; the matching record lives in the app config folder (`live-copy/`). Stale locks expire after their TTL (default 4 hours).
5. Moving the live copy = a transfer with plan, verify and rollback (6.7). The old copy becomes archived after verify. No silent two-way sync.
6. Editing on another PC without moving the home is "local edit": a guarded, explicit checkout that must sync back before a build or run. Later phase (FR-X6).
7. Small changes from the phone happen in the official Freebuff mobile app; files stay on the PC.

### 5.3 Needs, tools and the Where engine

1. **Needs** come from the project (auto-detected from `package.json`, `Cargo.toml`, `.nvmrc`, `pyproject.toml`, `Dockerfile`, `rust-toolchain.toml`, and `.freebuff/fbx-needs.json`) plus the action: start, edit, build/test, render.
2. **Tools** come from a tool scan on each PC: name, version, path; GPU model and CUDA; OS, RAM, free disk, online state, load. The scan is cached in the registry with its age.
3. **Match.** Hard filters first: OS, required tool present, minimum version, GPU, RAM, disk, allowed account on that PC, cap. Then score by: project already home there, PC warm, free capacity, transfer cost, last used. Explain with two short reasons.
4. **Probe before you go.** On the target PC run a real check: `node --version`, `rustc --version`, `nvidia-smi`. "Installed" is not "works".
5. **No match.** Show the missing list and three actions: install it on a PC (guide or command), move the project to a PC that has it, or pick another PC anyway with a warning.
6. **Where bar.** In Drive and Tiles views, the selected project or action shows the suggested PC, the reason, Change, and one primary button. It never starts anything on its own.
7. **Actions.** Start goes to a PC with an allowed account, capacity and tools. Edit goes to the home PC. Build/test/run go to the PC with the tools. A new task or project suggests the PC before files are created.
8. **Rules.** Policy and the human-in-the-loop rule always win over the score. A blocked profile is never suggested. Nothing is auto-started.

### 5.4 Freebuff source and extension policy

| Level | What | State |
|---|---|---|
| L0 | Launch the installed app, isolate profiles, read state and logs, arrange windows, use documented flags | Allowed; current design |
| L1 | Contribute to the open repo (Apache-2.0) and send Desktop feature requests in writing | Allowed; do this |
| L2 | Build a fork of source we have a license for, with written permission where needed | Gated: Desktop source is not public (Dec 15, 2026); revisit only on a written yes (D9) |
| L3 | Patch, decompile, inject or automate the installed closed Desktop app | Never. Breaks Terms and risks every account |

The live register, quotes, allowed and forbidden actions, upstream asks and a draft email are in [FREEBUFF.md](FREEBUFF.md).

Rules:
- No auth bypass, no limit or identity bypass, no hiding Bufferx or another process from Freebuff, no telemetry tampering, no credential extraction.
- Use only documented hooks: official flags, the official mobile app, documented state files. Check each after an app update.
- Upstream asks, in order: supported multi-window/multi-account mode; account label in the window title; open-project deep link; Linux desktop build; a documented local API for state and launch; option to disable auto-update per profile.
- Any contribution follows the repo: Bun, tests, small pull requests, license headers.
- `fbx` code must not contain endpoint calls, input synthesis, or bypass logic. A guard test checks this (FR-E9).

### 5.5 Two views (D10)

- **Drive view is the default.** Minimal information, 2 to 4 accounts, keyboard first. No project list or PC rail unless needed. It opens in under 2 s.
- Drive view is a launcher, status and focus surface. Work input (prompts, approvals) happens in the real app or the official mobile app (5.1). Its edge over steering one account is: every account visible, one key to cycle lanes and focus any real window, batch start/stop, and one needs-you strip.
- **Tiles view is opt-in.** One click or Ctrl+2. Shows the real Freebuff windows tiled with tabs. It is remembered per user and per PC.
- Both views share the same state, the same actions and the same core. Switching views never stops a session.
- Tiles view moves and resizes real top-level windows with the operating system. It does not embed, capture or redraw them, and it does not send input. Typing goes straight to the real app.
- **Tiles dock (D18).** Real Freebuff windows are normal top-level windows, so on one monitor they would cover the Bufferx panel. In Tiles view the Bufferx window becomes a slim dock pinned to the top edge and kept above the tiles: title, Drive/Tiles toggle, layout buttons, tab strip and Where bar. The tile work area is the screen area below the dock. Tiles never overlap the dock. On two monitors the full panel can stay on one screen and the tiles fill the other (FR-G8). Leaving Tiles restores the full panel.

### 5.6 Tool Hub: lend the tools, not the account (D19-D27)

Contract fields, wire shapes and file owners for T145-T158 are in [TOOLHUB.md](TOOLHUB.md) (T144). That page is the contract truth; this section is the product truth.

Decided Dec 15, 2026 from the user's answers:
- **Freebuff stays on each PC (D23).** The hub never runs Freebuff profiles, logins or accounts. A hub job is a tool job, not an AI session. Freebuff's daily pool and identity stay per PC. This is about where accounts and windows run, not about the panel: the hub holds no account or login, while one Bufferx panel can show and control accounts on every paired PC (5.12).
- **Hub PC (D21 revised, Dec 15, 2026):** the 3060 PC (i5-12400, RTX 3060, 500 GB disk, Killer Wi-Fi 6E AX1675x = Intel AX210, Killer E3100G Ethernet). **Omarchy only:** Windows 11 and the Dell recovery partition are wiped by an agent on the hub PC; no dual boot. Omarchy (Arch-based) runs native Linux containers for CLI/GPU tools and a Wayland desktop session for GUI tools. Use wired Ethernet for the install; daily networking is Wi-Fi. This supersedes the earlier Windows 11 + WSL2 and Linux dual-boot plan.
- **Scope (D20):** remote tool use (builds, tests, GPU batch jobs, CLI tools) and a remote desktop for GUI tools. Cache mirrors are optional later (FR-H9).
- **Open-source tools only (D22):** user-facing tools and libraries must be open source (for example Rust, Node, Python, Git, Docker, PyTorch, Blender, Godot). The platform layer is a base prerequisite, listed separately in the manifest: Omarchy/Linux, the NVIDIA driver, the CUDA runtime and the Docker or Podman engine. Model weights must be open or free for shared use. No licensed or per-seat tools (Unity, JetBrains, Visual Studio, Epic/UEFN) on the shared hub. Each capsule manifest records every tool and its license; a non-open-source user-facing tool is refused.
- **Network (D25):** same home LAN for v1; the hub can stay on. No internet exposure. Tailscale or Wake-on-LAN can come later.
- **Fallback (D24):** each PC keeps a small local toolbelt (git, editor, Node, Rust). If the hub is off, local tools still work and a hub job says "hub offline"; nothing loops and waits.
- **Budget (D26):** existing PCs only for the pilot; no new hardware.
- **Hub power, input and encryption (D27):** the hub stays on with the monitor auto-off and shares the Z760 host's keyboard and mouse. Mouse Without Borders is Windows-only, so Deskflow (open-source, Windows host + Linux/Wayland client) replaces it; fallback is a USB keyboard/mouse or hardware KVM. Skip LUKS on this home-LAN hub at install (no dedicated keyboard at the boot prompt), or keep a USB keyboard and use LUKS/TPM unlock. Measure idle watts, use power-saver and monitor DPMS off, and add an overnight suspend/wake plan only after wake is tested (Wake-on-LAN over Ethernet is reliable; Wake-on-WLAN is not). See `docs/HUB-OMARCHY-HANDOFF.md`.
- **Private repo (D19):** keep the Bufferx repo, docs and email draft private for now. Revisit a public release in a few months only after Freebuff answers Q12 and Q13 in writing. A private repo does not change Freebuff's Terms: 5.1 applies to use, not only to public release.

How it works:
1. **Capsules.** A capsule is a versioned tool environment on the hub: a Linux container image (Docker or Podman) for CLI/GPU jobs, or the Omarchy Wayland desktop session for GUI tools. The hub keeps warm copies. A project's tool manifest names tools and versions; Where resolves it to a capsule id.
2. **Snapshot job.** The project stays on its home PC. Bufferx sends a snapshot (git bundle plus working tree, excludes, archive fallback) to a hub workspace, runs one command in a capsule, streams logs back with local path mapping, and brings back artifacts or a patch. The home copy changes only when the human accepts.
3. **Thin tools.** On an opted-in project, a wrapper named `cargo`, `node` or `python` sits before the local tool in PATH. It sends the command and changed files to the hub capsule, streams the real output, and brings changed files back. Local Freebuff can run `cargo test` as usual and use hub tools while Freebuff stays local. Rules: never intercept `freebuff`; one-shot CLI only (no GUI or interactive TTY); kill switch; explicit "hub offline" message; open, audited wrapper source. It is a tool wrapper (like sccache), not a change to Freebuff.
4. **Dev server port forward.** A hub job that listens on a port gets a local port on the PC over the LAN; the local browser opens it. Stopping the job frees the port.
5. **Hub desk.** For GUI tools (Blender, Godot): snapshot the project to the hub, lock the home live copy, open the graphical session on the Omarchy hub desktop, and connect with Moonlight/Sunshine or another Linux remote desktop. One person at a time per GPU. Results return through the snapshot; the home copy changes on confirm. Freebuff is not running on the hub during a desk session.
6. **Queue and quotas.** One queue. A human starts each job. Per-person caps: CPU, RAM, GPU minutes, disk, concurrency. Show wait time and sync size. No scheduler, no unattended farm.
7. **Safety.** No Freebuff profiles or tokens on the hub. Separate project workspaces; containers are non-root; no admin for guests; firewall accepts LAN only; every hub call needs a per-person paired key (SSH tunnel or signed request), while the local Freebuff control API stays loopback-only (FR-S6, FR-H10); audit lines for job start, stop, sync and apply; the hub owner can see files on the hub disk and the UI says so. Guest access stays behind FR-F14.
8. **Where engine.** A hub is a PC with tool capsules. Where lists local and hub providers, prefers local when the tool exists and the job is small, and names the hub when the tool is missing or a GPU is needed. It never starts anything without a human click.
9. **Transport, auth and paths.** The hub API answers only paired keys over SSH or signed requests; there is no anonymous LAN access. Inside the capsule paths are POSIX; the path map turns hub paths back to local paths in logs and patches. Line endings follow the project's `.gitattributes` and git config; executable bits come from the git index; symlinks that point outside the project are refused; returned files are owned by the local user. Non-git folders use a deterministic tar archive with the same excludes (`.git`, `target`, `node_modules`, build caches, secrets).

#### 5.6.1 Components and trust boundaries

| Component | Runs on | Holds | Never holds |
|---|---|---|---|
| Local Freebuff | Each PC | The account, profile, prompts, chat | Hub credentials |
| Local Bufferx panel/coordinator | Main PC | Profiles, jobs, file map, metrics | Freebuff passwords |
| Hub service | 3060 PC | Capsules, workspaces, queue, logs, quotas | Freebuff profiles, logins or tokens |
| Capsule | Hub, Linux container or Omarchy desktop | Open-source tools, project snapshot | Host home folder, Docker socket, Freebuff data |
| Thin tool wrapper | Each opted-in PC | One command's args and changed files | Freebuff prompts or inference calls |
| Remote desk | Hub Omarchy desktop | The GUI tool and snapshot | A second simultaneous GPU user |

Trust rules: the hub owner can read files on the hub disk, and the UI says so; a guest sees only their own workspace; the local Freebuff control API stays loopback-only; the hub listener is LAN-only and needs a paired key; a capsule cannot reach the host home folder or the Docker socket; no component submits a Freebuff prompt.

#### 5.6.2 Protocol v1 (hub)

1. **Pair.** The hub owner creates a one-time code; each person pairs a device key. The key is stored in the OS credential store or a 0600 file; revoke removes it. Every request carries the key id, a timestamp and a nonce; the hub rejects a timestamp older than 60 s or a reused nonce.
2. **Register.** A PC sends id, name, OS, CPU, RAM, GPU, free disk, tool scan, agent version and capsules it can use. The hub stores last seen and marks a PC offline after 20 s without a poll.
3. **Submit.** A human clicks Send. The request names project id, snapshot ref, command, capsule id, timeout, person, quota class and whether files return. The hub refuses without a human confirmation token from the panel.
4. **Snapshot.** The home PC packs a git bundle plus working tree, or a deterministic tar for non-git folders. Excludes: `.git` internals beyond the bundle, `target`, `node_modules`, `dist`, `build`, `.next`, caches, profiles, secrets, `.env*` unless the project explicitly allows it. The pack has a manifest of paths, sizes and SHA-256 hashes; the hub verifies it before running.
5. **Run.** The hub creates a fresh workspace, unpacks the snapshot, mounts it read-write in a non-root capsule, sets an allowlisted environment, applies CPU/RAM/GPU/disk limits and runs one command. Output streams as lines with a sequence number; the hub caps stored logs at 2 MB and truncates the middle, not the end.
6. **Return.** The capsule computes changed and new files against the manifest. The hub returns a patch plus artifacts, exit code, duration and a path map. Deletions are listed but never applied automatically. The home copy changes only when the human clicks Apply; Discard deletes the result.
7. **Cancel and timeout.** A human cancel sends a stop to the capsule process tree; the hub waits 5 s, then kills it. A timeout does the same and marks the job `timed_out`. A job that loses its worker is requeued once, then failed.
8. **Thin tool.** The wrapper resolves the hub, sends the command and a delta snapshot, streams real output, returns changed files, and exits with the real exit code. It bypasses `freebuff` and any interactive TTY. A kill switch restores the plain local tool. If the hub is offline, it prints one line and runs locally when the local tool exists.
9. **Desk.** The hub snapshots the project, takes the live-copy lock, opens the GUI tool on the Omarchy desktop, and grants one GPU lease. The human connects with Moonlight/Sunshine or another Linux remote desktop. Save returns through the snapshot and applies on confirm; the lock is released on stop or after the lease expires.
10. **Port forward.** A hub job that listens on a port gets a local loopback port on the requesting PC through an authenticated tunnel. Stopping the job closes the tunnel and frees the port. No inbound internet port is opened.

#### 5.6.3 Failure cases (must be handled)

| Case | Behavior |
|---|---|
| Hub offline | One clear message; local toolbelt runs; no retry loop |
| Hub queue full or quota exceeded | Refuse with numbers (CPU, RAM, GPU minutes, disk, concurrency) and the wait estimate |
| Snapshot too large | Refuse before upload with size and limit; offer a smaller folder or local run |
| Tool missing in capsule | Refuse with the missing tool and version; offer a capsule build or local run |
| GPU busy | Wait for the single GPU lease; show the holder and estimated release |
| Job timeout or cancel | Kill the process tree; mark timed_out or canceled; keep logs |
| Worker crash | Requeue once; fail after two attempts; never loop |
| Partial transfer | Resume from the manifest; verify hashes; never apply a partial result |
| Home copy changed during the job | Refuse Apply; show the changed paths; offer a fresh snapshot or manual merge |
| Path escape or unsafe symlink | Refuse the file and the job; log the path |
| Auth failure or replay | 401; no retry with the same nonce; the panel says to re-pair |
| Disk low on hub or home | Refuse before writing; show free space and the needed size |
| Hub restart | Running jobs are marked interrupted; requeue once if the worker is gone; no duplicate apply |

#### 5.6.4 Staging (build order)

| Stage | Scope | Acceptance | State |
|---|---|---|---|
| S0 | Local command center: panel, local worker, remote agent, file map, snapshot jobs, ETA, metrics | One PC runs a job; a second agent on the same PC runs a job; Apply/Discard works | **Built (5.7)** |
| S1 | Hub contracts, scan, capsules, queue, quotas, safety | Hub appears in Fleet; a capsule runs one command; no Freebuff data on hub | In progress: hub joins as a normal agent with live stats/tools and a systemd user service (5.10); contracts defined in TOOLHUB.md (T144); capsules and Where routing next (T145-T150, T155-T156) |
| S2 | Snapshot jobs to hub with logs, path map and Apply | A real `cargo test` runs on the hub; home copy unchanged until Apply | Next (T147-T148) |
| S3 | Thin tools for cargo, node, python; kill switch; local fallback | A local Freebuff session runs `cargo test` through the hub wrapper | Next (T151-T152, T159) |
| S4 | Hub desk for GUI tools with one GPU lease | Blender or Godot opens the snapshot; save returns on confirm | Next (T154) |
| S5 | Cache mirrors | Optional; only after S1-S4 pass | Later (T160) |

Non-goals for every stage: no Freebuff account, profile or token on the hub; no prompt submission; no licensed or per-seat tool; no internet exposure; no unattended scheduler; no silent home edit.

### 5.7 Command center: one panel, many PCs (built)

`fbx panel` starts a local dashboard and coordinator. The local PC is also a worker, so one PC works with no second machine. `fbx agent` joins another PC to the same coordinator. One binary runs both sides (T108): `fbx serve agent ...` runs the worker loop and `fbx serve coordinator ...` (or plain `fbx serve`) runs the panel and coordinator. The panel is the human surface; the coordinator is the queue and state store.

1. **Local first.** The default bind is `127.0.0.1:8787`. `fbx panel --lan` is the short LAN mode: binds `0.0.0.0`, reuses or creates a 48-hex token in `%APPDATA%\fbx\panel_token`, and saves the panel and join links in `panel-link.txt` and `join-link.txt`. A non-loopback bind with `--bind` also needs a token and loads or creates the same saved token if `--token` is not given. Every panel mode loads the saved token or creates one if no `--token` is given; loopback mode reuses `panel_token` too. Every `/api/*` call needs `X-FBX-Token`; POST `/api/*` calls also need `Content-Type: application/json` and a same-origin `Origin` header when one is sent (missing JSON type gets 415, cross-origin gets 403). The dashboard accepts `?token=...` once and keeps it in sessionStorage; a wrong token shows a clear message and never reloads into a broken loop.
2. **Profiles.** One account = one profile = one data folder. Add, edit label/email/person/note, start, stop, restart, open folder and read the log from the panel. Sign in opens the real Freebuff window; the human types the password there. Bufferx never stores a password and never submits a prompt.
3. **Jobs are tools, not prompts.** A job is a shell/tool command with a title, target PC (`auto` or an id), required tags, optional project folder, optional send-files, and a timeout (default 300 s, clamp 5 to 3600 s). `POST /api/jobs` requires `confirm_human:true`; the panel sends it only from the Queue job button. There is no scheduler, no auto-start and no auto-retry loop.
4. **Workers.** The local worker thread and every remote agent claim one job at a time. A PC is online when it is local or its last heartbeat is at most 20 s old. An agent sends a heartbeat every 5 s while a long job runs, so the coordinator does not requeue a running job. A job whose PC really goes offline is requeued once, then failed after two attempts. An agent that re-registers after a network blip does not requeue the job it is still running; a fresh agent process does. A failed result send is retried with backoff.
5. **File map.** `fbx files scan` maps project roots and files on this PC; an agent with `--scan` pushes its map every 5 minutes. Explicit roots replace discovery roots. Skips: `.git`, `node_modules`, `target`, `dist`, `build`, `.next`, `.nuxt`, `.venv`, `venv`, `__pycache__`, `.cache`, `.turbo`, `.parcel-cache`, `.fbx`, `profiles`. Caps: 2500 files per root, 10,000 total, depth 10; symlinks are skipped; a truncated root is marked. Search ranks exact name, prefix, name contains, path contains, project contains.
6. **Send a copy.** With send-files on, the coordinator packs the project root (up to 5 MB and 1200 files), skipping secret files (`.env*`, private keys, `.npmrc`, `.pypirc`, credential stores), sends it to the worker, runs the command in a temp copy, and returns only changed and new files. A project folder that exists only on another PC can run there without send-files; auto routes it to the PC whose file map holds it. The home copy stays untouched until a human clicks Apply. Apply is refused if a home file changed since the job started. Discard deletes the result. Deletions are listed but not applied. Unsafe paths and symlinks outside the root are refused.
7. **Wait estimate.** The estimate uses the last 50 finished jobs: a target-specific average when the job names a PC, otherwise all jobs. It adds the busy worker's remaining time and the jobs ahead, divides by eligible online workers, and shows the basis and sample count. With no history it says so instead of inventing a number. With a free worker it says `now`.
8. **Metrics.** `metrics.jsonl` records launches, ready time, stops, failures, job outcomes and durations. The panel shows a 14-day window: active accounts, focus time, sessions, success rate, average start, streak, active days, job outcomes and per-account time. No secrets, prompts or file bodies are recorded.
9. **Attention.** One line per real issue: not signed in, cap reached, failed job, offline PC, stale file scan, queued work. Each line names the next action; no dead ends. A stopped profile with a saved login is not an alert by itself.
10. **Performance.** State lives in memory; the dashboard refreshes every 3.5 s and pauses when the tab is hidden; file search is debounced; output is capped at 64 KB; the hot path starts no external process except the job itself. The panel caches passive network devices for 15 s and caches local network data with its own 15 s expiry (even after a Scan), caches parsed metrics events by file size and modified time, and reads only the last 512 KB of a log, widening the window only when it has fewer than the requested lines (one read per profile per refresh). The panel is one self-contained HTML file embedded in the binary.
11. **Limits.** Jobs run as the OS user with that user's tools and permissions. Queue only commands you trust. The shared token is trusted: anyone who has it can queue commands, register an agent id and update that id's file map. Cancel works for queued jobs; a running job ends at its timeout or when its worker stops. The command center never runs a Freebuff prompt, never pools accounts and never bypasses a limit.
12. **Pair a PC join flow.** When LAN mode is on (non-loopback bind), `GET /api/network` includes a `join` object with the LAN base URL, port, token-bearing join link, an 8-digit code and a short link `http://<panel-ip>:<port>/j/<code>`. The Network tab shows a **Pair a PC** card with the short link first: type or open it on the other PC, with no long token to copy. The long token link stays available under a details row and on the local PC card. When LAN mode is off, the card shows the `fbx panel --lan --port <port>` command instead. `GET /j/<code>` checks the code and serves the same self-contained join page; a wrong code gets a clear 401 page. The code changes every 10 minutes; 10 wrong tries from one IP in a minute get 429. It only opens the join page; it is not the panel token and cannot call the API. `join-link.txt` holds the short link and is rewritten when the code rotates, so the saved link stays current; `join-long-link.txt` holds the long token link. `GET /join?token=...` is token-checked and serves the join page with a Windows `Join-Bufferx.cmd` download, a PowerShell one-liner, a Linux static binary download and a Linux `curl` one-liner. `GET /join/join.cmd?token=...` returns a batch script that downloads the panel's own `fbx.exe` from `/join/fbx.exe` into `%TEMP%`, then runs `agent --coord <url> --token <token>` in the foreground; it needs no admin and the window must stay open. `GET /join/fbx-linux?token=...` serves `target/x86_64-unknown-linux-musl/release/fbx`. Every join route refuses a missing or wrong token. The agent registers its peer IP; the local PC IP is refreshed when it changes. On Windows, allow inbound TCP on the panel port for `LocalSubnet` only; home LAN plain HTTP, never expose the port to the internet.

### 5.8 Network view, pair a PC, clipboard and files (built)

The Network tab answers "what PCs and phones are on this network?" before deeper hub work, gives basic diagnostics, finds other Bufferx panels by name, pairs another PC with the short join link and code, and moves clipboard text and files between joined PCs.

1. **Discovery.** A passive view reads the OS neighbor table (ARP on Windows, `ip neigh` on Linux), filtered to the default-route adapter so VPN, Hyper-V, Docker or WSL entries do not leak in. Pressing Scan sends one tiny UDP datagram to each address in the local subnet (hosts .1 to .254 for a /24; smaller prefixes are exact; capped to /24), waits about 0.85 s for ARP replies, then reads the neighbor table again. It then asks only Bufferx's own ports (8787, 8788 and this panel's port) for `GET /hello`; a panel answers with the app name and hostname (no token or user data). Another Bufferx panel shows by name as `Bufferx panel · not paired`, with a Copy join link button. The Network tab runs this scan once by itself the first time it opens after a panel start; later opens use the cached result. Phones and other devices answer ARP without running Bufferx. No other ports are probed and no login is used.
2. **Info and guesses.** Each device shows IP, MAC, state, gateway/local flags and a best-effort vendor and type guess from the MAC prefix. Unknown prefixes stay `Unknown device`. A locally administered (random) MAC is marked `Private address · phone, tablet or laptop (guess)` instead of being forced into a vendor bucket; most modern phones use private MACs. Bufferx PCs are merged into the list and marked. The local PC, subnet, interface, default gateway and counts are shown in four simple summary cards.
3. **Diagnostics.** Ping sends one ICMP echo to a chosen device and shows reply or no reply, latency, TTL and hostname when the OS returns it. `fbx net [--scan] [--json] [--ping IP]` gives the same diagnostics and panel names in the terminal.
4. **Clipboard between PCs.** `POST /api/clipboard/transfer` with `{from, to, text?}` moves clipboard text between any two joined PCs; `POST /api/clipboard/send` with `{target}` still works as panel-to-target. From the panel PC, the server reads its clipboard (or uses explicit `text`), checks the target is registered and online, and queues the text in memory for that PC. From a remote PC, the server queues a `clipboard_get`; the source agent reads its clipboard on the next poll and posts to `POST /api/agent/clipboard/data`. When `to` is the panel PC, the coordinator sets its clipboard; when `to` is another remote PC, the text is queued for that target. Delivery results come from `POST /api/agent/clipboard/result` and show on the PC card as `Clipboard delivered` or `Clipboard copied from this PC`, with failures shown. Text limit is 512 KB; same-PC and offline targets are refused. Clipboard uses PowerShell (`Get-Clipboard`/`Set-Clipboard`) on Windows, `wl-copy`/`wl-paste` or `xclip`/`xsel` on Linux, and `pbcopy`/`pbpaste` on macOS. Queued clipboard items and requests expire after 10 minutes; they are memory-only and lost on restart. A failed agent reply is retried up to 4 times with short pauses, a request stays queued until its data arrives, and a repeated reply for a saved status succeeds.
5. **Files between PCs.** `POST /api/transfers` handles three paths with one file per request, from 0 bytes up to 16 MB: panel to remote (`from` is the panel PC; body has `name` and base64 `data`) pushes a file, which the agent saves in `Downloads/Bufferx` with a non-overwriting name and reports `saved_path`; remote to panel (`from` is a remote PC, `to` is the panel PC, body has `path`) pulls a file into the panel inbox and offers a Download button through `GET /api/transfers/download?id=...`; remote to remote relays the file through the panel. The agent reads the path the user types (or `~/...`) and posts base64 data to `POST /api/agent/transfer/data`; the target receives it on its next poll and posts to `POST /api/agent/transfer/result`. Names are stripped to safe file names, existing files are never overwritten, and the queue/payloads/inbox live under `%APPDATA%\fbx\transfers` (or `~/.config/fbx/transfers`). `POST /api/transfers/clear` removes finished items and inbox files; finished items are also pruned. A failed result or data reply is retried by the agent up to 4 times with short pauses, and repeated result or data posts for an applied item succeed. The Network tab shows From/To file controls (changing one select moves the other PC away from a same-PC pair), status (`waiting`, `sending`, `reading`, `done`, `failed`), saved path and Download for inbox files. Finished items and inbox files are cleaned on Clear and pruned after 40 finished items.
6. **Limits.** The scan is local-subnet only (IPv4 /24 cap), and panel detection needs the other panel to listen on the LAN (`--lan`). Wi-Fi client isolation can hide phones; asleep phones may not answer. Private MACs and unknown vendors stay labeled as guesses; the device list can miss or mislabel phones. Clipboard and file transfers work only between joined Bufferx PCs; phones and other LAN devices can be seen and pinged, not sent clipboard or files. A remote pull can read any file the agent user can read, so share the token only with trusted people on your home network. Clipboard text, files and tokens cross the home LAN over plain HTTP, not HTTPS. The shared token protects every `/api/*` endpoint except the read-only `/hello` name answer.
7. **Pair a PC and firewall.** The join flow in 5.7 item 12 gives a short link with an 8-digit code to open on the other PC; no long token needs to be copied. The panel PC must listen on the LAN (`fbx panel --lan`) and Windows Firewall must allow inbound TCP on the panel port from `LocalSubnet` (private/public profile as active). If the other PC cannot open the short link, check the firewall first, then that both PCs are on the same Wi-Fi. Pairing is done when the other PC appears with a green online dot; clipboard needs that online agent. The real two-PC check is still T174/T182.

### 5.9 Move workflow into Bufferx (built)

The Move workflow tab moves the user's daily Freebuff work into Bufferx. It reads existing discovery (accounts, project folders, policies, profile state) and the file-map summary. It never reads passwords or login tokens, never copies logins, never deletes project files and never changes the main Freebuff app.

1. **Plan and API.** `GET /api/migrate` (token-checked like every `/api/*` call) returns `accounts` (`id`, `short`, `projects`, `exclusive`, `project_names`, `linked_profiles`, `pending_profiles`, `suggested_id`, `suggested_label`), `projects` (`name`, `path`, `account_id`, `policy`, `exists`), `profiles` (`id`, `label`, `signed_in`, `running`, `account_ids`), `steps`, `summary` (`accounts_found`, `accounts_linked`, `profiles_total`, `profiles_signed_in`, project counts, `projects_on_disk`, `projects_mapped`, `projects_truncated`, `files_mapped`, `filemap_roots`, PC counts, `lan_enabled`, `ready`) and `warnings`. Accounts sort by project count, then id. Suggested profile ids are the lowest unused `acctN`, skipping existing profile ids; labels are `Account N` for the same number. `accounts_linked` counts discovered accounts whose id appears in at least one signed-in profile. `pending_profiles` are unsigned profiles whose note is `Move workflow: Freebuff account <short>` for that account; a signed-in profile with a different account is ignored. The steps are: `profiles` (every discovered account has a linked or pending profile; when no accounts exist, at least one profile exists); `signin` (`profiles_total >= need`, `profiles_signed_in >= need`, and every discovered account linked to a signed-in profile, when any account exists); `files` (every distinct existing discovered project folder appears in the file-map roots, or at least one mapped file when no project folder exists; folders cut off by the 10,000-file cap are counted in `projects_truncated` and flagged, not treated as fully searchable); and optional `pair` (at least two PCs known and two online). `summary.ready` is true when the three required steps are done. `fbx migrate [--json]` prints the same plan and changes nothing; its pair hint follows the saved panel link host (`lan_enabled=true` for a LAN link).
2. **Move workflow tab.** Overview links to **Move workflow** and **Accounts**. The tab shows the plan summary and progress, a **Create profile** form only for accounts with neither a linked nor a pending profile, with editable suggested id and label plus optional email and person (`POST /api/profile/add`, note `Move workflow: Freebuff account <short>`). A linked account shows its linked profile; a pending account shows `Profile acctN created · sign in below` and no second form, so one account row cannot create duplicate profiles by mistake. The tab also has **Sign in / Start** on each stopped unsigned profile (`POST /api/profile/start`, one real Freebuff window), **Scan project files** (`POST /api/files/scan`), project folders grouped by account short id and policy, links to Accounts/Work/Files/Network, and the optional pair hint. When `summary.ready` is true it shows **Ready to retire the old workflow**; if `projects_truncated > 0`, the ready card, step details, chips and Notes say the file-map cap cut folders off and Files search may miss files in them. The tab loads when opened, on manual refresh, and after its actions; the 3.5 s auto refresh does not re-render it, so typed profile fields stay. Guide: `docs/MOVE-WORKFLOW.md`.
3. **Batch controls.** Accounts has **Start all** (`POST /api/profiles/start-all`) and **Stop all** (`POST /api/profiles/stop-all`, confirmed in the panel). Start all skips running profiles and sends each stopped profile through the normal start path in order, so the copy cap and per-profile errors still apply. A process-wide batch lock serializes overlapping Start all requests so two clicks cannot both pass the copy-cap check; each profile can wait up to the 180 s readiness timeout, so a large batch can take time. Stop all stops each running profile through the normal stop path. Both return `{ok, started|stopped, failed:[{id, error}], message}` and keep going after a profile fails; `failed` is empty on full success.
4. **Safety and limits.** The plan is read-only. Creating a profile only creates its profile record and data folder; sign-in stays in the real Freebuff window, and Bufferx never stores passwords. One account per profile; one account per person; never copy `profiles\` between PCs. The old main Freebuff app and project files stay untouched, so the old workflow is the rollback until the user retires it. Pairing the 3060 hub is optional for one-PC work; see 5.8 and `docs/HUB-OMARCHY-HANDOFF.md`. The file map still caps at 10,000 files total; after a multi-project scan every project folder is listed, but folders past the cap are counted in `projects_truncated`, marked `cut off by file-map cap` in the tab and Notes, and may miss files in Files search. Ready means every project folder was scanned, not that every file is searchable.

### 5.10 Recap, journal and live PC stats (built)

The Recap tab answers "what did I do?" without reading prompts or file bodies. It uses the local metrics log (profile sessions, jobs, failures, added profiles), the running-profile list and a small manual journal. All data stays on the panel PC until the human exports it.

1. **Periods.** `GET /api/recap` (token-checked like every `/api/*` call) returns `today`, `last_session` (the most recent active day before today, or null), `week` (7 local days including today), `days` (active days plus today, newest first, at most 31), `totals` and `generated`. A day has `focus_secs`, `live_secs`, `sessions`, `jobs_done`, `jobs_failed`, `notes`, `active`, per-profile time and a newest-first timeline. A session that crosses midnight is split by local day; a session counts once, on its start day. Running profiles add live focus time split by day. Dates use local day buckets; metrics timestamps stay UTC.
2. **Journal notes.** `POST /api/recap/note` takes `{text, tag}`; text is trimmed, required and capped at 500 characters; a tag is lowercased to letters, digits, `_` and `-`, capped at 24. Notes append to `journal.jsonl` in the config folder (`%APPDATA%\fbx` on Windows, `~/.config/fbx` on Linux). The CLI is `fbx recap --note "text" [--tag hub]`.
3. **CLI and export.** `fbx recap` prints Today, Last session, This week, recent days and the timeline; `--json` prints the same data. `--md FILE` writes Markdown and `--html FILE` writes one self-contained HTML page (both accept `-` for stdout). The panel's **Copy recap**, **Download Markdown** and **Download HTML share page** use `GET /api/recap/export?format=md|html`, which returns `{ok, format, filename, content}`. Sharing is opt-in: upload the HTML file to a website or send it; Bufferx never uploads it for you. No passwords, tokens, prompts or file bodies are included.
4. **Live PC stats.** Every agent sends `stats` on register and every 5 s heartbeat: `cpu_pct`, `load1` (Linux), `mem_total_gb`, `mem_used_gb`, `mem_used_pct`, `disk_total_gb`, `disk_free_gb`, `disk_used_pct`, `uptime_secs`, `tools` and `updated`. The panel samples its own PC the same way. The coordinator stores the latest stats on the PC record, merges detected tools into its tags, and includes `stats` in `/api/state` and `/api/network`. Fleet, Network and the Overview fleet pulse show CPU, RAM, disk, uptime and tool tags; an older agent without stats shows `Waiting for stats`. Stats are read-only and never include file contents.
5. **Omarchy hub bootstrap.** The join page serves a token-checked `GET /join/hub-install.sh?token=...` one-liner. It downloads the static Linux binary to `~/.local/bin/fbx`, writes `~/.config/systemd/user/fbx-agent.service` with `Restart=always`, `--tags hub`, Wayland environment variables and a PATH that includes `~/.local/bin`, `~/.cargo/bin` and `~/.bun/bin`, then runs `systemctl --user enable` and `systemctl --user restart fbx-agent.service` with no sudo. The agent auto-merges detected tools with `hub`, so the hub appears in Fleet with live stats and tool tags. Capsules, Where routing and the hub desk remain 5.6 work; the hub is a normal Bufferx worker today. Guide: `docs/HUB-TOOLS.md`.
6. **Limits.** Recap history comes from the local metrics window and only covers activity after Bufferx started tracking. Notes are manual; sessions and jobs are automatic. The file map and job output are not copied into the recap. The HTML export is a static snapshot, not a live page.

### 5.11 Drive view and release hardening (built)

1. **Drive is the default tab.** It opens as the first tab and the default view when no hash is set. It shows one lane per account from this PC and every paired PC (first 4 fit as a 4-column grid on a wide window; extras fold into an **N more** row), a PC selector (All PCs, This PC, each paired PC), a **Needs you** strip only when `attention` is not empty, per-PC **Start all** / **Stop all** and **Add account** (5.12 covers remote accounts). Each lane shows state text and dot, account label, PC chip, last log line, today's time, signed-in state, and one primary action (**Sign in / Start** when stopped, **Open window** when running) plus **Details** and **Stop** when running.
2. **Details drawer.** Clicking a lane or **Details** opens a right-side drawer with state, PC, port, pid, memory, uptime, last used, person, email, folder, note, last action, start/restart/stop and the recent log tail. Local rows also offer open folder and edit; remote rows show a hint that the real window opens on that PC and hide local-only tools (5.12). It updates with state refresh and preserves scroll and focus. **Esc** or the backdrop closes it. On narrow screens it fills the width.
3. **Keyboard.** On the Drive tab, keys `1` to `4` select a lane, **Enter** starts the selected stopped lane or opens the running lane's real window, and **Esc** closes details. Keys do not fire while typing in an input, select, text area or focused button. Ctrl+1/2 view switching and the Ctrl+K palette are not built.
4. **Open window.** `POST /api/profile/focus` finds a visible top-level window of the profile's process tree, restores it if minimized, and brings it to the front with Win32 calls. It sends no input. It returns a clear error when the profile is stopped or no visible window exists. Linux returns a clear "not available yet" error.
5. **Agent update check.** New agents send `caps: ["transfers", "profiles"]` on register. The coordinator stores only known capability words, exposes `caps`, `can_transfer`, `can_profiles` and `profile_count` on every PC, and refuses file transfers, remote clipboard pull and remote profile actions from an old agent with a 409 update message. An old agent still receives panel clipboard text. Network cards mark an old agent **Old agent** and offer **Copy join link**; transfer selects leave old agents out until they update, and Drive shows an update note instead of that PC's accounts (5.12).
6. **Security hardening.** See `docs/SECURITY.md`. Every panel mode, including loopback, loads or creates a shared token; every `/api/*` path needs the token header; `/hello` is the only unauthenticated API-adjacent route. POST `/api/*` needs `Content-Type: application/json` (415 otherwise) and refuses a cross-origin `Origin` (403); same-origin browser POSTs work. Inbox downloads canonicalize and contain the path inside the inbox. Token files are `0600` on Unix. Responses add `nosniff`, `DENY` framing and `no-referrer` headers. Join script and token inputs keep their existing escaping and token checks.
7. **Limits.** Tiles view is not built. Drive refresh uses the panel's 3.5 s timer; the Drive PC filter is remembered, but the header PC switcher is not built. Remote accounts need an updated agent on each paired PC (5.12). Open window is a best-effort Windows call and was not clicked on a real Freebuff window in this pass. Controls inside Tiles/shift focus remain 5.5/6.4 work.

### 5.12 One Drive panel for accounts on every paired PC (built, v2.13)

The Drive view is the one place to see and steer accounts on every paired PC from your main PC. Each real Freebuff window still runs on the PC that owns the account. The panel never copies logins, profiles or prompts between PCs. "Freebuff stays on each PC" means the hub holds no accounts; it does not limit the panel.

1. **Remote profile snapshots.** New agents send `caps: ["transfers", "profiles"]` and a `profiles` snapshot on register, on every 5 s heartbeat and with every action result. The snapshot is state only: id, label, email, person, note, folder, running, signed-in, health text, pid, port, start time, memory, recent error count, last log line, 10-line log tail, color, today's session time, sessions, last used and linked account ids. It never includes passwords, login tokens, prompts or file bodies. The coordinator stores the cleaned list on the PC record, adds `can_profiles` and `profile_count` to every PC in `/api/state`, and adds `remote_profiles` rows (`remote: true`, `pc`, `pc_name`, `online`, `key` = `<pc>::<profile>`, plus `last_action_ok`, `last_action_msg`, `last_action_at`). Remote needs-you items carry `profile_key` and `pc`. When a PC goes offline its last snapshot stays visible with `online: false`.
2. **Remote actions.** `POST /api/profile/start`, `/api/profile/stop`, `/api/profile/restart`, `/api/profile/focus`, `/api/profiles/start-all` and `/api/profiles/stop-all` accept an optional `pc`. With no `pc` or the local PC id they run on the panel PC as before. A remote request is checked first: unknown PC returns 404, offline PC 409 (`is offline...`), old agent 409 (`runs an old Bufferx agent... Run the join script there again to update it`), unknown profile 404. The action is queued in memory (5 minute expiry, at most 100 queued; a duplicate action for the same PC and profile is not queued twice), sent once on that PC's next agent poll before any queued job is claimed (`profile_action {id, profile, action}`; `profile` is `*` for batch), and run on that PC with the same local rules: real Freebuff window, copy cap, start-all lock. Batch messages name failed profiles and reasons (first 3). The agent posts the result with a fresh profile snapshot to `POST /api/agent/profile/result`. The coordinator keeps a last-action note per `pc::profile` for 1 hour (ok, message up to 300 characters, time); a batch result updates every profile on that PC. A queued action shows as `pending_action` in `/api/state` (lane chip `... queued`, drawer `Waiting for ...`) until delivered or expired; an action that expires after 5 minutes leaves a failed note (`... was not delivered ...`). The drawer shows `Last action: ...` or `Last action failed: ...`.
3. **Drive UI for all PCs.** The Drive header has a PC selector (All PCs, This PC, and each paired PC with accounts or profile control; offline PCs are marked), remembered in `localStorage` (`fbx_drive_pc`). Lanes show a PC chip, a queued-action chip while a remote action waits, and for an offline PC an **Offline** chip, **PC offline** state text with the last known state, a disabled **Offline** button and no Stop or Open window. Remote lane actions send `pc`; selecting a remote lane switches the PC filter to its PC when needed. The details drawer adds a PC row, a hint that the real window opens on that PC, an offline hint, the last action line, and hides local-only **Open folder** and **Edit label**. Needs-you items and Overview count remote accounts and show the PC tag. **Start all** and **Stop all** act on the PC chosen in the selector: a remote PC gets a queued remote batch, This PC or All PCs runs the local batch; button labels show the target PC name. Paired PCs with an old agent (no `profiles` capability) are left off Drive and get an update note with a link to Network.
4. **Limits.** Remote actions use the existing agent poll (about 650 ms) and heartbeat channel; a remote start can take as long as a local start (up to the 180 s ready timeout) before its result and new snapshot arrive. The action queue and last-action notes are memory-only and lost on coordinator restart. Remote actions open real windows or focus a window on the owning PC; a human still signs in and types every prompt there (5.1). One panel coordinates the queue; each panel has its own queue. Tested on a temp panel with simulated agents; a real 6-PC LAN run is still open (T174/T182).

## 6. Requirements

Status legend: `Built` (works and tested), `In progress` (code exists, not yet proven), `Next` (next up), `Later` (planned), `Decision` (needs an answer), `Dropped`. Some rows overlap on purpose for traceability; the stricter row wins and ids do not change.

### 6.1 Accounts and profiles

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-A1 | One account = one profile per PC, own data folder and login | Two profiles run at once; logins never mix | Built |
| FR-A2 | Start, stop, restart; stop kills the full process tree | Stop leaves no Freebuff child process | Built |
| FR-A3 | Ready detection, port, uptime, memory per profile | `fbx ls` shows all fields | Built |
| FR-A4 | Default cap 4 copies, configurable | 5th start refuses with a clear message | Built |
| FR-A5 | Account list: label, email, person, colour, PC, login state; add and edit in the panel | Panel shows every account and where it runs | Next |
| FR-A6 | Map account ids to profiles and labels (4 groups exist today) | Saved in accounts.json; labels can be edited; policy uses it | Next |
| FR-A7 | Login expiry: detect and offer "Sign in again" (opens the real window) | One click opens the profile's sign-in; state updates after human sign-in | Next |
| FR-A8 | fbx never stores a password | No password field anywhere | Built |
| FR-A9 | The CLI builds and runs on Linux (Omarchy) as well as Windows | Static Linux binary builds; `fbx doctor`, `ls`, `up` run on Omarchy | Next (binary built; Omarchy run pending) |
| FR-A10 | Window identity: each profile's real window can be found by pid/process tree and labelled in Bufferx | Tile shows the right window after restart; helper windows ignored | Next |

### 6.2 Projects, policy and registry

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-R1 | Stable project id from `.freebuff/project-id`, not the path | Move the folder; the project keeps its id and history | Next |
| FR-R2 | Policy per project: exclusive or shared, with allow-list | Saved in `.freebuff/fbx-policy.json`; file wins over cache | Built (policy store T018; model T021: file wins, default D1 gives locked = exclusive and cleared = shared, `Policy::allows` checks the allow-list; CLI `fbx policy` shows and changes it with an audit line, T024; fixture tests T025) |
| FR-R3 | Enforcement before start, with a clear message and a fix button | Blocked start explains the next action | Built (T022: policy guard before start blocks a disallowed account; message names the fix; panel shows a Start blocked dialog with Add account, Change policy and Move PC buttons; fixture cases T025) |
| FR-R4 | Scoped unlock: only allowed folders, never a blanket wipe | A blocked project's lock stays in place | Built (T023: start and `fbx unlock <profile>` clear locks only for folders whose effective policy allows the profile account; a blocked project keeps its lock; `fbx unlock main --all` stays an explicit manual flag; policy-change fixture T025) |
| FR-R5 | One-screen policy change with warning and audit line | Toggle account; lock fields updated; log entry | Built (T026: Change policy dialog from Migrate rows, the Drive Where bar and the Start blocked dialog; toggle exclusive/shared and allowed accounts in one screen, warning before save, writes `.freebuff/fbx-policy.json` via `/api/policy` and a `policy_change` audit line) |
| FR-R6 | Project registry on this PC: name, policy, needs, copies, home PC | One list shows every project and its rule | Built (`fbx projects` lists id, policy, allowed accounts, account, copies, home PC and needs for every project; `fbx policy <project>` shows or changes one policy; `fbx needs <project>` shows or edits needs, T067) |
| FR-R7 | "Open here" or "Bring here" suggestion per project | One primary action per project card | Later |
| FR-R8 | Blocked cases suggest: add account, change policy, move PC | The message always contains one of the three | Built (T022: every blocked start message names add account, change policy and move PC) |
| FR-R9 | Live registry across PCs: copies, sizes, last sync | One list shows every copy on every PC | Built (T109: `src/pc_registry.rs` joins coordinator state, file maps and live-copy records into one list with each PC's state (free, busy, stale or offline), copies, sizes, roles and last sync; `fbx pcs [--json]` and `GET /api/pcs` show it, `/api/state` PC rows add state and copies, Fleet shows state and copies; map-only PCs still appear offline) |
| FR-R10 | Auto-discovery: read the PC, profiles, accounts, projects, locks, git remotes | `fbx discover` finds every project and account on this PC | Built (37 projects, 4 accounts; common-root scan lists new folders with `.freebuff/project-id` not in state) |
| FR-R11 | Project needs file `.freebuff/fbx-needs.json` plus auto-detection | Needs shown per project; user can edit and it sticks | Built (T067: `src/needs.rs` reads the file and manifests; `fbx needs` shows detected/manual/other fields and edits persist; bad files show an error, not a silent skip) |
| FR-R12 | Home PC and live copy recorded per project; archived copies marked | Only the home copy opens for edit; stale copy warns | In progress (T094: `src/live_copy.rs` stores one record per project under `<config_dir>/live-copy/` with home PC, home path, every copy marked `home` or `archived`, last synced time and writer lock; `fbx live-copy` and `GET/POST /api/live-copy` show or change it; the warning when a stale copy opens comes later) |

### 6.3 Panel: general and Drive view (default)

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-P1 | One window: header, main area, co-driver/needs strip; rail only in Tiles | All daily jobs reachable in 2 clicks or 1 key | Next (first version: profiles only) |
| FR-P2 | Drive home shows Needs you and Running; the full panel adds Projects and PCs | Needs you and running visible without scrolling; Projects and PCs one click away in Tiles | Next |
| FR-P3 | One primary action per card; destructive actions confirm | No card has two equal buttons | Next |
| FR-P4 | Command palette (Ctrl+K): start, stop, open, move, switch view, switch account, Where | Every panel action exists in the palette | Later |
| FR-P5 | Live log tail and progress per session | See the last lines without a terminal | Next (log tail built) |
| FR-P6 | Co-driver pane explains state and offers the next action | Shows the action before it runs | Later |
| FR-P7 | Needs-you queue across accounts and PCs: login, stopped, blocked, cap, disk, offline | One list; one click jumps to the lane or PC | Later |
| FR-P8 | Keyboard: arrows, 1-4, Enter, Esc, Ctrl+K; no trap | Full daily use without a mouse | Later |
| FR-P9 | Status shown by text plus colour, never colour alone | Grayscale screenshot stays readable | Next |
| FR-P10 | Open in Explorer, editor or terminal per project, remembered | One action per project | Later |
| FR-P11 | Smooth: 60 fps, no blocking I/O on the UI thread | Resize and scroll stay fluid with 4 sessions | Next |
| FR-P12 | Empty and error states always name the next action | No dead end screens | Next |
| FR-P13 | Panel MVP: profile list, state, port, memory; start, stop, restart, open folder; live log | Run the panel; a profile starts and stops, log updates, folder opens | In progress (builds and opens; actions not clicked yet) |
| FR-V1 | Drive view is the default view. Shows accounts on this PC and every paired PC with state, project, last line, main action and a PC filter; Details opens on demand | New user starts and stops without another screen; accounts from a paired PC show and respond in the same panel | Built (Drive default tab; local and remote lanes with PC filter; preview checked with simulated agents; real second PC not tested) |
| FR-V2 | 2 to 4 account lanes visible at 1040x720 without scrolling; more collapse into an "N more" row | 4 lanes fit; 5th shows a counter | Built (4 lanes plus 1-more row fit at 1100x800 in preview; 4-column CSS applies down to 900 px; 1040x720 not measured separately) |
| FR-V3 | A "Needs you" strip appears only when something needs a human; one click focuses that lane | No strip when all is well; focus in one click | Built (horizontal needs strip; click opens lane details; hidden when attention is empty) |
| FR-V4 | Keyboard drive: 1-4 select lane, Enter does the main action, Esc closes details, Ctrl+1/2 switch view, Ctrl+K palette | Drive 4 accounts with the keyboard only | Built in part (1-4, Enter, Esc; Ctrl+1/2 and Ctrl+K palette not built) |
| FR-V5 | Batch Start all and Stop all with confirm, cap check and per-account result | 4 accounts start in one action; one failure does not hide the rest | Built (Drive and Accounts headers; local batch tested in T188; remote single-PC batch queued to the owning PC in T196; 4-account start not re-run live) |
| FR-V6 | "Open" brings that profile's real Freebuff window to the front; from Tiles it focuses its tile | The real window receives the next key press | In progress (POST /api/profile/focus with Win32 window focus; real Freebuff window not clicked in this pass; Tiles not built) |
| FR-V7 | Details drawer: PC, port, pid, memory, uptime, path, policy, log tail, last action; hidden by default | Data matches `fbx ls`; remote rows show their PC and last action | Built in part (fields shown from /api/state, including PC row and remote last action; policy store not built yet) |
| FR-V8 | Works from discovery alone: no project setup, no PC setup needed for one PC | Fresh install with 2 profiles shows both lanes | Built |
| FR-V9 | Remembers last PC and last selected lane; refresh every 800 ms | Reopen returns to the same lane | Built in part (Drive PC filter and selected lane saved in localStorage; refresh is 3.5 s; header PC switcher not built) |
| FR-V10 | Empty and error states offer Add account, Discover, Open folder | No dead ends | Built (empty state offers Add account and Move workflow; attention strip names each issue; folder and edit in details) |
| FR-V11 | Drive is a launcher, status and focus surface: all lanes visible, one key cycles accounts and focuses the real window, one activity line; no work input in Bufferx | With 4 accounts, switch lanes and focus any real window with one key; no prompt box | Built (lanes, 1-4 select and Enter start/focus; no prompt box) |

### 6.4 Tiles view (opt-in full view)

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-G1 | Opt-in toggle; off by default; remembered per user; Ctrl+2 | Switch in under 150 ms with 4 windows | Next |
| FR-G2 | Layouts: tabs (one at a time), 2-up, 2x2, 3+1, auto; reflow when the panel resizes | 2 and 4 real windows fill the grid with no overlap | Next |
| FR-G3 | Tab strip: every profile with label, state text plus dot, active marker | Click or hotkey switches tile in one action | Next |
| FR-G4 | Real windows only: Bufferx moves and resizes the actual top-level Freebuff windows by pid/process tree; no embedding, capture or injected input | Typing and clicking in a tile go to the real app | Next |
| FR-G5 | Focus mode: one window fills the tile area; others hide; restore layout | Toggle focus and back with no window lost | Next |
| FR-G6 | Switching to Drive hides tile windows; switching back restores them; a setting says what happens when the panel closes | No orphan hidden windows | Next |
| FR-G7 | Window not found or minimized: placeholder tile with "Open window" action | Placeholder names the profile and the fix | Next |
| FR-G8 | Multi-monitor: tile on the panel's monitor; option to send tiles to another monitor; layout remembered per PC and monitor | Restart restores the same layout | Next |
| FR-G9 | Cap: 4 tiles by default; a 5th profile stays in the tab strip with a memory warning | 5th never breaks the grid | Next |
| FR-G10 | Tiles view on Linux (X11/Wayland window rules) | Later; Windows first | Later (optional) |
| FR-G11 | Keyboard-only use and grayscale check for the tab strip and tiles | Focus visible; state not by colour alone | Next |
| FR-G12 | Tiles dock: on one monitor the Bufferx window becomes a slim always-on-top dock at the top edge; tiles use the work area below it and never overlap; leaving Tiles restores the full panel | Dock stays visible above tiles; no overlap at 100%, 125% and 150% scaling | Next |

### 6.5 Co-driver and needs-you

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-P14 | Action preview: Bufferx shows what it will do before it does it (launch, focus, stop, move); no synthetic input | Preview text names the exact window or action | Next |
| FR-P15 | Co-driver states use plain words and one next action per state | Every state has a sentence and a button | Later |
| FR-P16 | Needs-you items across accounts and PCs merge into one queue with jump-to-lane | One list covers all PCs; click jumps there | Later (with FR-P7) |

### 6.6 Phone and remote (first class)

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-M1 | Responsive web UI, one column; targets 44 px or more | Usable one-handed on a 6 inch screen | Later |
| FR-M2 | Tabs: Now, PCs, Projects, Activity | Reach any session in 2 taps | Later |
| FR-M3 | Pick the PC to drive; switch any time | Header shows "Driving: <PC>" | Later |
| FR-M4 | Session card: project, account, PC, state, last line; Start, Stop, Focus | A human starts and stops from the card | Later |
| FR-M5 | "Continue in Freebuff": links to the official Freebuff mobile app for chat; Bufferx never submits prompts | The official app opens; no input is synthesized by Bufferx | Later |
| FR-M6 | Pair by QR and one-time code; device key; device list and revoke | Pair in under a minute; revoke any device | Later |
| FR-M7 | Remote over your private network (Tailscale Serve) or LAN | Works from another network; no router port | Later (D3) |
| FR-M8 | Phone never receives account tokens or file contents | Network trace shows no secrets; no downloads | Later |
| FR-M9 | In-app alert when something needs you | Badge plus banner within 2 s | Later |
| FR-M10 | Read-only until a per-session "Drive" toggle | Accidental taps cannot start or stop work | Later |
| FR-M11 | Tested on iPhone (Safari and installed PWA), portrait and landscape | Passes the J3 demo | Later |
| FR-M12 | The phone never carries big files | Transfers go PC to PC | In progress (T098: direct PC-to-PC transfer pulls file chunks straight from the panel PC to the paired PC over HTTP with the shared token; no browser or phone carries file bytes; the phone client and approval flow wait for the phone UI) |
| FR-M13 | Push alert to a closed phone (PWA web push) | Installed PWA gets the alert in under 5 s; fallback is the badge | Later |
| FR-M14 | Remote desktop fallback: a link and guide to reach the real PC window (RDP/VNC over the private network); human drives | The real window receives human input; Bufferx does not inject | Later |
| FR-M15 | No prompt submission from Bufferx: no synthetic input, no endpoint calls, no prompt box | Guard test finds no input synthesis or inference endpoint in fbx | Next (guard test in M9) |

### 6.7 Transfers and live copy

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-T1 | Copy inventory per project: PC, path, size, git state, home or archived | List matches disk | Built (T091: `src/copies.rs` lists each project's copies with PC, path, files, bytes, git branch/commit/dirty or no git, and home or archived role; local copies are measured from disk, other copies come from file maps; `fbx copies [project] [--json]` and `GET /api/copies` show it) |
| FR-T2 | "Bring here" plan: method, bytes, time, disk, sessions or editor to stop | Plan shown before any byte moves | Built (T092: `src/transfer_plan.rs` builds the plan with method, bytes/files, time, disk, sessions or editor to stop, cost line and blockers; `fbx plan <project> [--from PC] [--to PC] [--mode move|copy] [--json]` and `GET /api/transfer-plan` show it, plus a Transfer plan card in the Network tab; no byte moves before confirm) |
| FR-T3 | Cost line: GB, minutes, disk, power and attention note; one confirm | No hidden step | In progress (T092: plan builds the cost line with GB, minutes, disk, power and attention note and sets `confirm_required`; the transfer screen and confirm button come in T101) |
| FR-T4 | Git mode: bundle for history + working tree sync, excludes caches | Same commit and same dirty files on target | Built (T095: new `src/git_transfer.rs` builds a dry-run plan then applies a transfer between two local paths; `git bundle create --all` carries history and the target is initialized or fast-forwarded only when new/empty, at the same commit, or a clean ancestor; working-tree sync copies modified and untracked files and removes deleted paths while excluding `files::SKIP_DIRS`, `.fbx-*`, profiles, `.env*`, secrets and `*.log`; refuses missing/non-repo source, same or nested paths, non-empty non-git target, dirty or diverging target repo, unrelated target file overwrites and modified tracked protected paths; verifies HEAD, dirty paths and content, `git fsck` and bundle verify; `fbx transfer-git <project> [--from <path>] --to <path> [--apply] [--json]`; 4 new lib tests use real temporary Git repos) |
| FR-T5 | Verify: file count, checksums, `git fsck`, open test | Mismatch stops and reports | Built (T099: new `src/transfer_verify.rs` compares included files on source and target with `archive_transfer::scan_source`; checks source and target file counts plus missing and extra paths; compares size and SHA-256 for every file; opens every target file for reading and opens each `.zip` archive through its central directory and local headers; when the source is a Git repository, requires the target to be a Git repository, runs `git fsck --full --no-dangling` and checks the HEAD commit matches; the first mismatch stops the run with the stage, path and reason and the CLI exits non-zero; `fbx verify-transfer <project> [--from <path>] --to <path> [--json]`; 8 new lib tests cover pass with a valid zip, missing/extra files, checksum mismatch, corrupt zip open test, Git pass, corrupt Git object fsck failure, HEAD mismatch and bad inputs) |
| FR-T6 | Keep the source until verified; one-click rollback | Delete source only after the user says so | Built (T100: new `src/transfer_source.rs` stores one `SourceRecord` per verified transfer in `<config_dir>/transfer-sources.json` (override `FBX_TRANSFER_SOURCE_FILE`), schema 1, with project, mode, method, source and target paths, `from_pc`/`to_pc`, verified flag and time, included file manifest with sizes and SHA-256 checksums, `source_kept`, plain mode words and delete rule. `record_verified_at` refuses an unverified report, so the source stays by default and deletion can never be enabled without proof. `fbx transfer-source keep <project> [--from <path>] --to <path> [--mode move|copy] [--method M]` runs `transfer_verify::verify` first and records the kept source only when it passes. `fbx transfer-source delete-source <id> --confirm-source-delete` needs an explicit human yes and re-checks every recorded file on the target against its checksum before deleting anything; it deletes only the recorded transferred project files from the source (and empty transferred folders), leaves the source root and all profiles, logins, secrets, logs and caches in place, records `deleted_at`, `deleted_files` and `source_kept=false`, and writes a `delete` audit line. `fbx transfer-source rollback <id>` is one-click: it refuses while a live-copy writer lock is held, checks every file first, refuses on any changed source or target file, restores deleted transferred files from the verified target, sets the source copy home again and marks the target copy archived in the live-copy record, and records `rolled_back`, `rolled_back_at` and `restored_files`. `GET/POST /api/transfer-source` expose list, keep, delete-source and rollback (token-checked); `list` shows `source_state` kept/deleted/rolled_back and `can_delete_source`. 7 new lib tests cover plain mode words, transfer list protection, unverified refusal, kept record, delete refusal/yes/protected files, rollback with live-copy home change and rollback after delete; CLI smoke on temp folders) |
| FR-T7 | PC-to-PC transfer over LAN or tailnet, resumable, progress and stop | Phone approves; bytes never go through the phone | In progress (T098: new `src/direct_transfer.rs` and panel/agent routes pull one offered file from the panel PC to a paired PC in 256 KiB HTTP chunks over LAN/tailnet with the shared token; offers have status and offset, the target writes a `.part` file and resumes from its size, streams SHA-256 at the end, checks stop before each chunk, and reports progress; `fbx transfer-direct send|list|stop|resume`; no browser or phone carries bytes; phone approval and real two-PC checks wait for the phone UI and second-PC test; only panel PC to paired PC direction for now) |
| FR-T8 | Move vs copy, stated in plain words | Each mode explains what happens to the source | Built (T100: `transfer_source::explain_mode` returns `ModeExplanation` with title, source effect, target effect, delete rule and a one-paragraph `plain` text for `move` and `copy`. Move says the source stays where it is and becomes archived after the target verifies until the user says it can be deleted; copy says the source stays exactly as it is and is never deleted; both say profiles, logins and secrets never move. `fbx transfer-source explain <move|copy> [--json]` and `GET/POST /api/transfer-source` expose it. `transfer_plan::TransferPlan` adds `mode_plain` (and `mode_note` uses the same plain words), `source_kept`, `source_kept_note`, `protected_excludes` and `excluded_protected`; `fbx plan` prints the source note and protected paths, and the Network Transfer plan card shows "What happens to the source", "Source kept" and "Never moves". 7 new lib tests cover both modes) |
| FR-T9 | Estimate before, measure after; learn the real speed | Show both | Built (T093: `src/transfer_speed.rs` keeps the learned speed in `<config_dir>/transfer-speed.json` (override `FBX_TRANSFER_SPEED`), uses a real transfer's actual speed when present, else a 20 MB/s default or a 20 MB local probe (`fbx speed --probe`), and `fbx speed record --bytes N --seconds S` saves the actual speed plus a last estimate-vs-actual line; plans use the learned speed and show source, note and last comparison; `GET /api/transfer-speed` and the Transfer plan card show the same) |
| FR-T10 | Never move profiles, logins or secrets | Transfer list excludes them | Built (T100: `transfer_source::list_transfer_files` builds the transfer list with included files, sizes and SHA-256, plus excluded paths and a reason per path. It always excludes `profiles/` and profile data, login folders and files (`.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`, `.password-store`, `.1password`, `Login Data`, `Cookies.sqlite`, `logins.json`, `key4.db`, `key3.db`, `cert9.db`, `auth.json`, `.netrc`), secrets (`.env*`, `secrets.*`, `id_rsa`, `id_ed25519`, `*.pem`, `*.key`, `*.pfx`, `*.p12`, `.npmrc`, `.pypirc`, `.git-credentials`, `*.token`), tokens (`panel_token`, `*_token`, `token.json`), logs/link files and caches, and has a defensive filter that drops any included path matching a protected rule. Excludes are shared with archive, Git and delta transfer modes and direct transfer refuses these sources; `protected_excludes()` is listed in the transfer plan and CLI. `delete-source` and `rollback` leave excluded profile, login and secret files in the source. 7 new lib tests cover the transfer list with profile, login, secret, token, log, cache and symlink paths and prove delete/rollback never remove them; CLI smoke kept `.env`, `.ssh`, `profiles/` and `secrets.json` on the source after delete) |
| FR-T11 | Archive mode for folders without git (assets, UEFN) | Zip/7z with an exclude list; checksums match | Built (T096: new `src/archive_transfer.rs` builds a dry-run plan then applies a folder archive between two local paths; zip is written in pure Rust with stored entries and a fixed date for deterministic bytes, and 7z is used through an installed 7-Zip (`7z`/`7za`/`7zz`) with `--format 7z`; excludes reuse `files::SKIP_DIRS`, `.fbx-*`, profiles, `.env*`, secret files (`jobs::is_secret_file`), `*.log` and fbx token/link files; every included file has a SHA-256 manifest entry and the target is checked for checksum, size, missing and extra files; refuses Git folders (use transfer-git), missing sources, same or nested paths, non-empty targets, unsupported formats and oversized zip inputs; `fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply] [--json]`; 5 new lib tests cover SHA-256 vectors, a round trip with excludes and deterministic archive bytes, checksum mismatch/missing/extra detection, unsafe inputs and unsafe zip entries) |
| FR-T12 | Large folders: copy once, then move only changed files | A second transfer sends only deltas | Built (T097: new `src/delta_transfer.rs` copies a folder once, then sends only new or changed files between two local paths. The first transfer copies all included files to a new or empty target and writes `<target>/.fbx-delta/manifest.json`. Later plans verify the target copy against that manifest (changed, missing or extra target files block the plan so local edits and foreign files are never overwritten), compare size and SHA-256 with the source, and list new/changed send items, unchanged counts and removed paths. `apply` copies only new or changed files, removes files gone from the source (and now-empty folders), verifies every target checksum and saves the new manifest. Excludes reuse the archive transfer rules (`files::SKIP_DIRS`, profiles, `.env*`, secret files, `*.log`, token files); Git folders, same or nested paths and non-folder targets are refused. `fbx transfer-delta <project> [--from <path>] --to <path> [--apply] [--json]` is a dry run by default. 3 new lib tests use real temporary folders) |
| FR-T13 | Live copy lock: no transfer, second writer or session move while a session or editor holds the copy | Second writer gets a clear message and the holder's name | Built (T094: `src/live_copy.rs` writes `<project>/.freebuff/fbx-writer-lock.json` plus the record writer fields with holder, kind, PC, acquired time and expiry; a stale lock expires and no longer blocks. `check_writable` refuses any non-home copy and any second writer with the holder's name; `acquire_lock_at` writes the lock, `release_lock_at` allows only the holder, `set_home_at` refuses a move while locked, and the transfer plan adds a blocker while a lock is active. `fbx live-copy <project> [home|add-copy|lock|release|writable|synced]` and `GET/POST /api/live-copy` expose it. Session/editor launch hooks still call this lock later) |
| FR-T14 | Old copy becomes archived after verify; opening it warns and offers "move home here" | A stale copy cannot be edited by accident | Later |
| FR-X1 | One home PC and one live copy per project, recorded in the registry | Only the home copy opens in edit mode | In progress (T094: per-project live copy record with home PC and path and archived roles; `check_writable` allows only the home copy; editor-open wiring comes with T086/T099) |
| FR-X2 | Edit routes to the home PC (Where engine) | Edit suggestion names the home PC | Later |
| FR-X3 | Open editor on the home PC: VS Code Remote-SSH over the private network, or local editor when already there | Editor opens the project folder on the home PC | Later |
| FR-X4 | "Open folder" and "Open terminal" on the home PC; Freebuff window can be focused there | One click; remembered per project | Later |
| FR-X5 | Clear message when the home PC is offline: wait, move the live copy, or open another copy read-only | No silent fork of the project | Later |
| FR-X6 | Local edit mode: explicit checkout, clear "sync back before run" state, guarded sync | Two writers never overlap; sync is visible | Later (optional) |
| FR-X7 | Freebuff does the code edits; Bufferx never runs its own AI and never replaces Freebuff's editor | No model or API keys in fbx | Built (design) |
| FR-X8 | Remote editor access: OpenSSH server and key setup on the home PC (or a documented browser editor), tested from a second PC; no password on the command line | Second PC opens the home project over the private network | Later |

### 6.8 Capability routing (Where engine)

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-C1 | Tool scan: rust, cargo, node, npm, pnpm, python, pip, uv, git, docker, editors, GPU/CUDA, dotnet, java, plus OS, RAM, free disk | Tool list matches the PC; scan stored with time | Built (T065: `src/tools.rs` checks PATH names and CUDA dirs, records OS/CPU/RAM/disk with time in `tool-scan.json`; `fbx tools [--refresh] [--json]` shows or refreshes the scan; T066 stores the scan in `registry.json`, refreshes it when the machine or tools change, and shows age and a stale marker) |
| FR-C2 | Project needs auto-detected from manifests plus `.freebuff/fbx-needs.json`; editable | Needs shown; edit sticks; nothing hidden | Built (T067: detects node, rust, python, docker, go, ruby, php, dotnet and versions from package.json, .nvmrc, Cargo.toml, rust-toolchain, pyproject.toml, go.mod and lock/manifest files; list includes detected, added, removed, versions, gpu, os, ram/disk, notes, other fields and errors) |
| FR-C3 | Action needs: start, edit, build/test, run; rules visible and editable | "Render" adds GPU need; visible in the Where bar | Built (T068: `src/needs.rs` builds effective needs per action start, edit, build, test, run, render; render defaults to GPU on; rules editable in `.freebuff/fbx-needs.json` and with `fbx needs <project> action`; `GET /api/where` and the Drive Where bar show the selected project's action needs and rule chips) |
| FR-C4 | Match and score: hard filters then fit score; top two reasons | A GPU job goes to the PC with the GPU; reasons shown | Built (T069: `src/where_engine.rs` applies hard filters for online, OS, tools, minimum version, GPU, RAM, free disk and allowed account, then scores by home copy, warm PC, tools, free disk/RAM and recent use; the choice carries two reasons. `GET /api/where` returns suggestions per project and action plus the candidates; the Drive Where bar shows the suggested PC and reasons; `fbx where <project> [--action <action>] [--json]` shows the same in the terminal) |
| FR-C5 | Real probe on the target PC before a suggestion is trusted | "Installed" but broken tool is caught | Built (T070: `src/probe.rs` runs each installed tool's version command, checks the signed-in profiles, and asks nvidia-smi for GPU model and VRAM; a tool on PATH that fails its version command is reported as installed but broken and the Where engine rejects it instead of trusting the PATH list. Agents send the probe on register and heartbeat; `fbx probe [--json]` runs and stores a local report) |
| FR-C6 | No match: missing list plus install guide, move project, or pick another PC with a warning | Every no-match screen has a next action | Built (T071: `where_engine::no_match_card` adds `no_match` with the missing list, install guide steps per missing need, a move-project action, a warning for each non-matching PC pick and plain next-action lines; `fbx where` prints them and the Drive Where bar shows the card, move action and a Pick another PC select that shows its warning) |
| FR-C7 | Where bar in Drive and Tiles: suggested PC, reason, Change, one primary action | Never starts anything automatically | Later |
| FR-C8 | Edit action goes to the home PC; offline handling per FR-X5 | Home PC named | Later |
| FR-C9 | Start action requires allowed account, capacity and tools; blocked profiles never suggested | Policy wins over score | Built (T112: `src/router.rs` adds cross-PC routing on top of Where: the task account must be allowed by the project policy and exist on the PC, required tools/versions/GPU/OS/RAM/disk pass the Where hard filters, and the PC needs a free copy slot (running copies plus created tasks under its copy cap); a full PC returns a waiting entry instead of a choice; a matching PC that lacks the project copy gets a transfer offer (`fbx plan ... --to ...`); `fbx route <project|task-id> [--account A] [--action X] [--json]` and `GET /api/route`; task create and start use the router so blocked profiles and missing tools are never suggested) |
| FR-C10 | New task or project: suggests the PC before files are created | "Add feature" shows Where first | Built (T111: `fbx task create` and the Work tab Tasks card resolve a project by path/id/name or a new path and ask Where for the best PC first; a new path gets a cleared shared default policy and default actions, and no folder, file or transfer is created before the suggestion is shown) |
| FR-C11 | Routing log: suggestion, human choice, outcome; last-used preference | Choice visible in Activity | Later |
| FR-C12 | Human decides: Where only suggests; no auto-start, no auto-submit | Guard test; no auto-start code path | Next |
| FR-C13 | Suggested PC does not hold a project copy: Where shows the transfer estimate (bytes, time) and asks before any move, or offers a PC that already has it | No byte moves without confirm | Later |

### 6.9 Fleet, shares and tasks

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-F1 | One binary: `fbx serve` runs agent or coordinator; no extra server | Start either mode from the same exe | Built (T108: `fbx serve agent ...` routes to the same agent loop as `fbx agent`, `fbx serve coordinator ...` and plain `fbx serve` route to the panel/coordinator; no second binary or server) |
| FR-F2 | PC registers: name, spec, tools, capacity, version; join token; revoke | Panel lists every PC and its state | Built (T108/T109/T110: agent register sends `spec` (os, arch, cpu, ram_gb), `tools` (detected tools plus probe-ok tools) and `capacity`; T109 adds the live PC list in `/api/pcs`, `fbx pcs` and Fleet with state and copies; T110 adds one-time join tokens (`fbx pair token`, `POST /api/pair/token`), per-PC pairing (`POST /api/agent/pair`, `X-FBX-Pair-Token`), refusal of unpaired, wrong, used or expired tokens (401), and `fbx pair revoke <pc>` / `POST /api/pair/revoke` which refuses the old token and drops the PC from coordinator state and the live PC list) |
| FR-F3 | Task object: project, account, action, suggested PC, note; created and started by a human | Task visible before it runs; no prompt text submitted by Bufferx | Built (T111: `src/tasks.rs` stores task objects in `<config_dir>/tasks.json` (override `FBX_TASKS`): id, project, account, action, suggested PC with reasons or missing needs, note, state created/started/cancelled, created_by human, started_by human with time, chosen PC, optional job id and log pointer; `fbx task create|list|show|start|cancel`, `GET/POST /api/tasks`, `POST /api/tasks/start|cancel`, `/api/state` tasks and a small Work tab Tasks card; start requires human confirmation and only records the start; prompt-like fields are refused and no prompt text is stored or sent) |
| FR-F4 | Router suggests a PC with an allowed account, tools and capacity; else waiting list or transfer offer | Never suggests a blocked profile or missing tool | Built (T112: `src/router.rs` routes a project/account/action across local and paired PCs using `where_engine` hard filters plus exact task account, policy and copy capacity; outcome `suggested`, `transfer` (with from/to PCs and plan command), `waiting` (full PCs with used/max slots and next actions) or `no_match` (missing list and install guide); never returns a blocked profile or missing tool; unit tests cover allowed account/tools/capacity, blocked policy account, missing tool, full cap waiting list, transfer offer and offline PC; task objects record route outcome, waiting entry and transfer offer) |
| FR-F5 | Capacity and waiting list: cap per PC, one list across PCs; a human starts each item | 5th task waits; nothing auto-starts | Later |
| FR-F6 | Task states and logs on panel and phone | Waiting, started, running, failed, done | Later |
| FR-F7 | Failure handling with log link and one human retry button | No auto-retry loop | Later |
| FR-F8 | Linux agent for Omarchy (conditional D5); no headless Freebuff automation | Omarchy PC joins and takes a human-started task | Later (D5, optional) |
| FR-F9 | Cross-person compute: with the PC owner's grant, a named person runs their own project on that PC with their own account; ownership stays with the project | Grant lets a named person start their project; either side revokes | Next (D8, D14, FR-F14) |
| FR-F10 | Share grant: allowed project ids, max sessions, time window, disk cap; owner and guest can revoke | Limits enforced; revoke stops guest sessions | Later |
| FR-F11 | Guest view: guest sees only their own projects, sessions and shares; never the host's projects or accounts | Guest login lists own items only | Later |
| FR-F12 | Share audit on both sides: grant, start, stop, transfer, revoke | Both audit logs match | Later |
| FR-F13 | Share privacy screen: PC owner can see files on their disk; guest sees own only; confirm before first transfer | Plain-words confirm shown | Later |
| FR-F14 | Legal gate: no cross-person share ships until Freebuff answers Q12 in writing; share default off; own account only | Answer recorded in SETUP; share disabled until then | Next (D14, 5.1) |
| FR-F15 | Share never lends an account and never adds free hours; one PC pool is stated | UI text and test | Next |
| FR-F16 | Guest identity: guest signs in with their own Freebuff account in their own profile on the host PC; host never sees or uses guest credentials; guest view stays scoped | Guest signs in themselves; host cannot open the guest profile | Later |

### 6.10 Freebuff upstream and extension

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-E1 | Source and license register: open repo, licenses, what is not included (Desktop); recheck monthly | Register in docs updated; linked here | Built (Dec 15, 2026 register; recheck monthly) |
| FR-E2 | Upstream ask: send the feature list to support@freebuff.com; save the reply | Reply recorded; features confirmed or dropped | Next |
| FR-E3 | Contributing workflow: fork, Bun build, tests, small pull requests in the open repo | One real upstream PR opened or merged | Later |
| FR-E4 | No reverse engineering, no patch of the installed closed Desktop app, no injection, no UI automation | Guard test and review checklist | Next |
| FR-E5 | Supported-hook registry: documented flags, official mobile app, documented state; no undocumented automation | Hooks list with source and date | Built (T123: `src/hooks.rs` and `fbx hooks [--json]` list 7 supported hooks, each with kind, value, use, feature, source, basis and checked date; the 5 flag/env/state hooks are `tested-local` because the Desktop source is closed and the mobile app links are `documented-official`; no undocumented automation is listed) |
| FR-E6 | If Freebuff shares Desktop source or gives written permission (D9): fork or build plan, version pin, parity tests | Plan exists only after a written yes | Later (D9) |
| FR-E7 | Never bypass auth, limits, identity or telemetry; no spoofing | Review checklist; no code path | Next |
| FR-E8 | Upstream ask list: multi-window/account mode, window title label, open-project deep link, Linux desktop build, documented local API, disable auto-update per profile | List sent; each item tracked | Next |
| FR-E9 | ToS guard test: fbx code has no inference endpoint calls, no input synthesis, no account/limit bypass strings, no auto-start path | Test fails on any match | Next |

### 6.11 Safety, secrets, reliability

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-S1 | Login tokens stay in profile folders; never logged or sent | Grep logs and network: no token | Built |
| FR-S2 | State edits: backup first, refuse if the file changed mid-edit | `.fbx-backup` exists; conflict aborts | Built |
| FR-S3 | Every destructive action confirms and writes an audit line | Stop all, move, delete, policy change, revoke, share logged | In progress (audit core T029 logs stop all, delete, apply/discard, policy change, unlock and transfers; T026 policy dialog writes a policy_change line; share/revoke wait on their features) |
| FR-S4 | Limits: copy cap, free disk floor, memory warning | Soft-block with numbers | Built (T030: copy cap; 5 GB free disk floor soft-block shows free and floor GB and `--force` overrides; memory warning shows free RAM; `FBX_DISK_FLOOR_GB` and `FBX_MEM_WARN_GB` override defaults) |
| FR-S5 | Uninstall never deletes projects | Uninstall keeps project folders | Built (T133: `fbx package uninstall` removes only `fbx.exe`, `fbx-board.exe` and the Bufferx startup shortcut, after a confirm or `--yes`, and writes an audit line; profiles, project folders and fbx config data stay; tested in a temp folder) |
| FR-S6 | Local control API on loopback only; remote only over the approved transport; every call signed by a paired device. The Tool Hub service is the only LAN listener and needs per-person paired keys (FR-H10) | Unpaired call gets 401; LAN scan shows no anonymous service | Later |
| FR-S7 | Audit log: who, what, when for starts, stops, unlocks, transfers, shares; readable, exportable | Log matches actions | In progress (Dec 15, 2026 audit core T029: append, rotate, readable export; starts, stops, unlocks, transfers, jobs, deletes and policy changes logged; T133 export path checks and token redaction; share entries wait on T115/T116) |
| FR-S8 | No admin rights, no drivers, no kernel service | Runs as the normal user | Built |
| FR-S9 | LAN mode works without internet | Phone on the same Wi-Fi controls the PC | Later |
| FR-S10 | Kill switch: "Stop all" and "Revoke all devices" accessible from panel and phone | One confirm; all sessions stop; devices revoked | Later |
| FR-S11 | Policy and needs files: fail closed; unreadable file blocks start, offers repair | Never opens a project by accident | In progress (unreadable or invalid policy file blocks start with fix options; T022 fix dialog offers add account, change policy or move PC; needs file waits on T067) |
| FR-S12 | Backoff and clear errors when Freebuff or a PC is offline; no retry loops | Error names the next action | Later |
| FR-S13 | Update safety: after a Freebuff update, hooks are rechecked; a broken hook disables only that feature | App update test | In progress (T123: `fbx hooks --check` compares the app signature and version with the saved baseline, marks every hook for recheck and exits 1 until `fbx hooks --confirm` records a fresh date; `fbx hooks --disable <id> --reason TEXT` turns off only that hook's feature while the others stay available; 7 hooks validate; unit tests cover update detection and single-feature disable; a real Freebuff desktop update was not tested) |
| FR-S14 | Honest-use guard: no inference endpoint calls, no synthetic input, no auto-start, no account or limit bypass | Guard test fails on any match | Next |

### 6.12 Onboarding

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-N1 | NEW-USER guide for a clean Windows PC, including the C++ linker | Dry run by another person, no questions | Built (dry run pending) |
| FR-N2 | First-run wizard: find app, discover, label accounts, pick folder, test | 5 steps, no terminal needed | Later |
| FR-N3 | `doctor` checks exe, state file, profiles, ports, later the tunnel and tools | One screen, all green or a fix line | Built |
| FR-N4 | Every error names the next action | No bare error codes | Next |
| FR-N5 | Packaging: zip plus startup shortcut; installer later | New PC ready in 20 minutes | Built (T133: `fbx package zip` makes a portable zip with `fbx.exe`, `fbx-board.exe`, README, NEW-USER and SPEC and no profiles, logs or board files; `fbx package startup [--remove]` adds or removes a Startup shortcut for the LAN panel with no admin; installer later; the 20-minute setup on a new PC was not timed) |
| FR-N6 | View tour on first run: Drive is the default; Tiles is one click; never open Tiles unasked | First run stays in Drive; Tiles off | Later |
| FR-N7 | Windows and Linux docs stay current (SETUP, NEW-USER, LINUX, BOARD) | Dry run passes using docs only | Next |

### 6.13 Non-functional

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| NFR-1 | Panel opens under 2 s; actions react under 200 ms | Stopwatch with 4 sessions open | Later |
| NFR-2 | Start to ready under 30 s | `fbx start` timing (2.3 to 3.7 s today; 3 copies in 3.0 s with `fbx up`) | Built |
| NFR-3 | 4 copies default; memory warning before the cap | 5th start refuses; warning shows free RAM | Built (cap and T030 memory warning: shows free RAM of total RAM when low and before the cap) |
| NFR-4 | No admin rights, no kernel driver | Runs as the normal user | Built |
| NFR-5 | Works offline on the LAN | Unplug the internet; phone still controls the PC | Later |
| NFR-6 | Every long action shows progress and can be stopped | Transfer and batch start | In progress (T098: direct transfer reports percent and bytes progress and can be stopped and resumed; batch start progress and stop not rechecked in this task) |
| NFR-7 | Secrets never leave the PC; the phone sees state and prompts only where official | No token in logs or on the wire | Built (logs), Later (remote) |
| NFR-8 | Same commands and output on Windows and Linux | `ls`, `up`, `down`, `bench` behave the same | Next (Windows tested; Linux cross-checked) |
| NFR-9 | fbx's own work per command under 50 ms; 3 copies ready under 5 s | `fbx bench` and `fbx up` | Built (17 to 31 ms; 2.96 s) |
| NFR-10 | View switch Drive to Tiles under 150 ms with 4 windows | Timed test | Later |
| NFR-11 | Panel refresh with 4 sessions keeps 60 fps and under 5% idle CPU | Trace for 10 minutes | Later |
| NFR-12 | Tile reflow under 200 ms after resize or layout change | Timed test | Later |
| NFR-13 | Where suggestion under 500 ms local and 1.5 s over LAN with cached scan | Timed test | Later |
| NFR-14 | Panel memory under 250 MB with 4 sessions and Tiles off | Measured | Later |
| NFR-15 | No synthetic input or inference calls anywhere in fbx | Guard test passes | Next |

### 6.14 Tool Hub (Workshop mode)

Contract fields and file owners are in [TOOLHUB.md](TOOLHUB.md). A card marks an FR-H row Built only when its proof exists.

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-H1 | Hub role: one PC marked hub; registry shows capsules, tools, GPU, OS/container runtime, free disk, queue, last seen; panel Hub card | Hub appears in panel and Where; values match `fbx hub status` | Next |
| FR-H2 | Capsules: versioned environments (Linux container for CLI/GPU; Omarchy desktop session for GUI); manifest lists each user-facing tool, version and license, and the platform layer separately; non-open-source user-facing tools refused | Project tool manifest resolves to a capsule id; a licensed tool is refused; Omarchy/Linux, CUDA and the container engine listed as platform, not as tools | Next |
| FR-H3 | Hub tool scan in registry; Hub provider in Where with sync size, wait time, queue and local fallback | Where lists local and hub; hub picked only when it fits | Next |
| FR-H4 | Snapshot job: source stays on home PC; git bundle + working tree + excludes (deterministic tar archive for non-git folders) to a hub workspace; run command; stream logs with path map back; CRLF/LF by `.gitattributes`, modes from git index, outside-project symlinks refused; return artifacts or patch; home copy changes only on accept | Real `cargo test` and `npm test` run on hub; log paths map to local; no silent home edit; non-git folder snapshots with excludes | In progress (T147: `src/hub_snapshot.rs` builds the manifest, git bundle + working tree or deterministic tar fallback with excludes and SHA-256 checksums, hub workspace, path map back, ReturnPatch and Apply/Discard; 10 lib tests and CLI smoke on temp git and non-git projects passed locally; hub job runner, log streaming and the real LAN run wait for T148/T156) |
| FR-H5 | Thin tools: opt-in wrappers for cargo, node, python; one-shot CLI to hub capsule; delta sync; stream output; return changed files; bypass list (never freebuff); kill switch; offline message | Local Freebuff runs `cargo test` through the wrapper and sees real output; wrapper off means the plain local tool | Next |
| FR-H6 | Dev server port forward over LAN; stop frees the port | Local browser opens the forwarded URL; stop ends the hub process | Next |
| FR-H7 | Hub desk: snapshot to hub, lock home copy with the live-copy lock (FR-X1), open GUI tool on the Omarchy desktop, connect by Moonlight/Sunshine or another Linux remote desktop; one desk session per GPU lease; results return on confirm | Blender or Godot opens the snapshot on the hub; save returns and applies on confirm; second GPU use waits for the lease | Next |
| FR-H8 | Queue and quotas: one queue, human starts, CPU/RAM/GPU/disk/concurrency caps, wait time shown, no auto-run; one GPU lease shared by container batch jobs and the GUI desk | Second job waits; over-quota refused with numbers; one GPU job or desk session at a time | Next |
| FR-H9 | Cache mirrors (npm, pip, cargo, Docker layers, model weights) on the hub; optional later | Second PC pulls from the hub; works offline on LAN | Later (optional) |
| FR-H10 | LAN only in v1: hub reachable on the home LAN with per-person paired keys (SSH tunnel or signed requests); firewall scoped; no internet exposure; Tailscale or Wake-on-LAN later | LAN PC with a paired key reaches the hub; unpaired call is refused; internet scan finds nothing | Next |
| FR-H11 | Local fallback: small toolbelt (git, editor, Node, Rust) stays; hub offline shows one clear message; local tool runs | Unplug the hub: local cargo and node run; hub job says offline; no retry loop | Next |
| FR-H12 | Safety: no Freebuff profiles or tokens on the hub; separate workspaces; non-root containers; LAN firewall; audit job lines; hub owner sees files notice; guest access gated by FR-F14 | Hub has no Freebuff login; audit lines match jobs; notice shown | Next |
| FR-H13 | Hub OS plan: Omarchy only on the 3060 PC (Windows 11 and Dell recovery wiped by the hub-side agent; no dual boot); native Linux containers for CLI capsules; Omarchy desktop for GUI tools; Wi-Fi AX1675x daily; wired Ethernet for install | `lsblk` shows only Linux partitions; `nvidia-smi` shows the RTX 3060; a Linux container runs cargo test; Wi-Fi and Deskflow work; dual-boot plan retired | Next |
| FR-H14 | Human in the loop: hub jobs, thin tools and desk sessions trigger only from a human action or from Freebuff's own command in a human-started session; no scheduler, no auto-start | Guard test; no schedule or auto-start code path | Next |
| FR-H15 | Hub agent bootstrap: token-checked `/join/hub-install.sh` installs the static Linux binary and a systemd user service with `--tags hub`, Wayland env and no sudo; the hub sends live stats and tools | One line on Omarchy starts the service; Fleet shows the hub online with stats and tool tags; service restarts after a reboot; no Freebuff account or token on the hub | Built (script and docs; real Omarchy hub run is the user's next step) |

### 6.15 Speed budget (measured Dec 14, 2026; targets for new work)

| Path | Measured or target | Budget |
|---|---|---|
| fbx own work per command | 17 to 31 ms | under 50 ms |
| Windows process start (cmd.exe baseline) | 130 ms | not ours; the panel avoids it |
| One copy, cold start | 2.3 to 3.7 s | under 30 s |
| Three copies `fbx up` / `fbx down` | 2.96 s / 2.5 to 2.9 s | under 5 s |
| fbx binary | 772 KB (release CLI) | under 2 MB |
| Panel binary | 9.7 MB | under 20 MB |
| View switch Drive to Tiles, 4 windows | target | under 150 ms |
| Tile reflow on resize | target | under 200 ms |
| Where suggestion, cached | target | under 500 ms local, 1.5 s LAN |
| Panel idle CPU, 4 sessions, Drive | target | under 5% |

Rules that keep it fast: no external process in a hot path; Win32 on Windows and `/proc` on Linux; one process table scan; 100 ms ready poll; slow scan only when a lock file says a copy may be live; I/O off the UI thread; LTO, one codegen unit, stripped binary.

### 6.16 Command center (built)

| ID | Requirement | Acceptance | Status |
|---|---|---|---|
| FR-K1 | `fbx panel` runs a local dashboard and coordinator on loopback; every panel mode uses a shared token; every API call is token-checked | Panel opens with the token link; `/api/state` returns 200 with the token and 401 without it; no `--token` loads or creates the saved token | Built |
| FR-K2 | Profile store in the panel: add, edit label/email/person/note, start, stop, restart, open folder, log; sign-in opens the real window | Add and edit save; a stopped profile shows its state; sign-in opens the real Freebuff window; no password field | In progress (add/edit tested; start/stop/sign-in click test pending) |
| FR-K3 | Overview shows human metrics: active accounts, focus time, job success, streak, queue, 14-day rhythm, time by account, job outcomes, attention | Every card has a plain-words label and a number; empty states explain the next action | Built |
| FR-K4 | Human-confirmed job queue: title, command, target PC or auto, required tags, project folder, send-files, timeout; local worker | A queued job runs on the local PC; a job without `confirm_human:true` is refused | Built |
| FR-K5 | Remote agent: register, heartbeat, poll, claim one job, run, return result; tags and PC identity | An agent on another PC registers, takes a tagged job and returns output | In progress (same-PC agent test passed; real second PC pending) |
| FR-K6 | File map across PCs: scan, store, search, roots and counts; agent push every 5 minutes | Search finds a file on the right PC; a rescan updates counts; skipped folders stay out | Built |
| FR-K7 | Send a copy: snapshot limits, temp run, changed/new files only, Apply or Discard, unsafe paths refused | Home file unchanged before Apply; Apply writes the change; Discard leaves it unchanged; 5 MB/1200 file cap enforced | Built |
| FR-K8 | Wait estimate with basis: history average, samples, busy time, jobs ahead, eligible workers; no fake number | A queued job shows an estimate and basis; no history shows `unknown`; a free worker shows `now` | Built |
| FR-K9 | Metrics log and insights: launches, ready time, stops, failures, job outcomes, durations, streak, active days | Panel numbers match `metrics.jsonl`; no secret or file body is stored | Built |
| FR-K10 | Fleet view: every PC, online state, tags, jobs done/failed, average job time, copyable agent command, LAN guidance | Fleet card matches the coordinator; the agent command works when copied | Built |
| FR-K11 | Token gate and secret hygiene: wrong token message, no token in logs, no password storage | Wrong token shows a clear message; logs contain no token or password | Built (every panel mode token-gated; POST JSON/Origin guard; review in docs/SECURITY.md; terminal prints own link with token by design) |
| FR-K12 | Real two-PC LAN test: one coordinator, one agent on another PC, one job and one file-map push | Job runs on the second PC; file map shows both PCs; no anonymous API | Next |
| FR-K13 | Soak: 8 hours, 100 jobs, 4 profiles, no memory or disk leak; state refresh stays under 100 ms | Long run passes with stable memory and no stuck jobs | Next |
| FR-K14 | Responsive panel for phone and narrow windows; keyboard focus and grayscale check | One column on a 6 inch screen; every action reachable without a mouse | Later |
| FR-K15 | Network view: local PC, gateway, PCs and phones on the local network; scan, vendor/type/private-MAC guess, ping diagnostics, Bufferx panel name probe and `fbx net` | Network tab lists local PC, gateway, devices and Bufferx PCs; scan finds LAN devices and names other Bufferx panels; probe returns latency/TTL or no reply; CLI matches API | Built (same-PC scan, private-MAC label, gateway reply, timeout probe and live `/hello` panel probe test passed; real second PC pending) |
| FR-K16 | Clipboard between joined PCs: send panel to PC, pull PC to panel, relay PC to PC; agent reads or writes clipboard and reports delivered/failed; clear offline/empty errors | UTF-8 text with newlines moves between any two joined PCs; offline/unknown/same-PC refused; failure shows on the source card | Built (41 lib tests; temp panel protocol tests for panel→remote, remote→local failure path and remote→remote passed; real second PC and real clipboard pull are unverified) |
| FR-K17 | LAN pairing: `fbx panel --lan` with saved token and links, Pair a PC card with a short `/j/<code>` link and 8-digit code (10-minute expiry, 10 wrong tries per IP per minute), token-checked `/join` page, one-click Windows join script/downloads, PowerShell/Linux one-liners | `/j/<code>` serves the join page, a wrong code gets 401 and repeated wrong tries get 429; `/join` and downloads refuse a wrong token; join script registers an agent in a test; Network tab shows the short link first; LAN-off card shows the command | Built (short link/code and join endpoint, downloads, join.cmd end-to-end with a local agent and job passed; real second PC pending) |
| FR-K18 | Move workflow into Bufferx: token-checked `GET /api/migrate` plan from discovery, profiles and file map; CLI `fbx migrate [--json]`; Move workflow tab with Create profile (only where no linked/pending profile exists), pending-profile chip, Sign in / Start, Scan project files, project list, cap warning and ready banner; Accounts Start all / Stop all; guide `docs/MOVE-WORKFLOW.md` | Live plan lists accounts, projects, profiles, pending created profiles and steps, with the profile step covering linked or created profiles; tab shows a created-but-unsigned profile without a second Create form, Create and Scan buttons work, and Ready appears only when every discovered account is linked to a signed-in profile and existing project folders are mapped; file-map cap cut-offs are flagged in the step, chips and Notes; Start all/Stop all report partial failures; `fbx migrate` matches the API | Built (34 lib tests, CLI, token-checked API, temp-browser Create and Scan clicks with cap warning, empty and cap-failure batch checks passed; real sign-in, real multi-window Start all and retirement are user actions; second-PC pair stays T174/T182) |
| FR-K19 | Recap and journal: `GET /api/recap`, `POST /api/recap/note`, `GET /api/recap/export?format=md|html`, `fbx recap [--json] [--md FILE|-] [--html FILE|-] [--note TEXT [--tag TAG]]`; Recap tab with Today, Last session, This week, notes, copy/download and timeline | Today/last session/week match the metrics and notes; a note appears in the timeline and export; Markdown and HTML downloads open and escape note text; no prompts, tokens or file bodies in the output | Built (34 lib tests, CLI, token-checked API, temp panel and browser checks; real website upload is a user action) |
| FR-K20 | Live PC stats: agents send CPU, RAM, disk, uptime and tools on register and heartbeat; panel samples its own PC; Fleet, Network and Overview show them | A remote agent's stats appear within one heartbeat; tools merge into tags; an old agent shows Waiting for stats; no NaN or undefined in the panel | Built (temp agent stats and panel checks; real second PC remains T174/T182) |
| FR-K21 | Unified PC transfers: file send (panel to PC), fetch (PC to panel inbox with Download), and relay (PC to PC), up to 16 MB each, status list and clear; Network tab From/To clipboard and file controls | A real agent saves an uploaded file in `Downloads/Bufferx`; fetch returns exact bytes in the inbox and downloads; relay reaches the target; names are safe, files never overwrite, offline/unknown/same-PC and missing data are refused | Built (41 lib tests; temp panel + real agent push/fetch and simulated relay; browser Network tab rendered with no console errors; real second PC unverified) |
| FR-K22 | Multi-PC Drive control: agents send state-only profile snapshots; one Drive view lists accounts on every paired PC with a remembered PC filter; remote start, stop, restart, open window and per-PC Start all / Stop all route to the owning PC; old agents get an update message | Accounts from a simulated remote PC appear in Drive and respond to single and batch actions; offline, unknown and old-agent requests are refused with clear messages; no login data leaves the PC | Built (46 lib tests; temp panel with simulated agents passed 39 checks plus batch-result, pending and offline-count checks; browser preview showed remote lanes, PC filter, offline state, pending chip, drawer and action toasts; real second PC not tested) |

## 7. Screens

### 7.1 Drive view (default)

```
+------------------------------------------------------------------+
| Bufferx   [LEGIONPC v]   [Drive] Tiles     Where: Typex [3060 v] |
+------------------------------------------------------------------+
| ! Needs you: alex login expired                          [Open]  |
+------------------------------------------------------------------+
| 1  bindlez    running  Typex      2m   last: tests passed [Open] |
|                                         :64746 1.2 GB   [Stop]   |
| 2  bindles2   running  ironruby   5m   last: editing...   [Open] |
|                                         :63009 1.1 GB   [Stop]   |
| 3  alex       login    -               expired            [Open] |
| 4  roommate   stopped  -               -                [Start] |
+------------------------------------------------------------------+
| Selected: bindlez   Details v  (port, pid, memory, log tail...)  |
+------------------------------------------------------------------+
```
Rules: one lane per account; main action only; details closed by default; needs strip only when needed; Where bar shows the suggested PC for the selected project or task; no prompt box (the real app takes input). Drive is the launcher, status and focus surface; one key switches lanes and brings the real window forward.

### 7.2 Tiles view (opt-in full view)

```
+------------------------------------------------------------------+
| Bufferx dock (always on top, top edge): [Drive] [Tiles]          |
| [Tabs][2-up][2x2][3+1][Focus]   Where: Typex [LEGIONPC v]        |
| [1 bindlez *] [2 bindles2] [3 alex] [4 roommate]                 |
+------------------------------------------------------------------+
| REAL Freebuff window 1         | REAL Freebuff window 2          |
| bindlez - Typex                | bindles2 - ironruby             |
| (the app itself; no copy)      | (the app itself; no copy)       |
+--------------------------------+---------------------------------+
| REAL Freebuff window 3         | REAL Freebuff window 4          |
| alex                           | roommate                        |
+--------------------------------+---------------------------------+
```
Rules: on one monitor the Bufferx window shrinks to this always-on-top dock; tiles fill the work area below it and never overlap the dock. With two monitors, keep the full panel on one screen and send tiles to the other. Clicks and keys go to the real app; a missing window shows a placeholder with Open; tabs switch in one click; Drive hides tiles and closes the dock back to the full panel; layouts are remembered.

### 7.3 Phone

```
[ Driving: LEGIONPC v ]   Now | PCs | Projects | Activity
-------------------------------------------------------
NEEDS YOU (1)
  alex - login expired                          [Open]
-------------------------------------------------------
bindlez . Typex . LEGIONPC
  running 4m . :64746 . 1.2 GB       [Continue in Freebuff]
  last: tests passed                  [Focus] [Stop]
-------------------------------------------------------
```
Rules: one column; 44 px targets; read-only until Drive is on; "Continue in Freebuff" opens the official app; Bufferx sends no prompts; no tokens or file bodies; transfers go PC to PC.

### 7.4 Where bar and share card

```
Where: Typex needs GPU (CUDA) and Node 22.
       LEGIONPC (this PC)  RTX 3050, Node 22, warm, 1 session
       [Start here]  [Change PC]  Why?  (3050 PC offline 3h)
```
Share card: "Jens grants Steve: 2 sessions max, 7 days, 20 GB disk, own account only. Jens can see files on this PC. Either side can revoke. [Grant] [Cancel]." Share stays off until Freebuff answers Q12.

### 7.5 Hub card and job plan

```
+------------------------------------------------------------------+
| Hub: 3060-PC  online   RTX 3060   12 GB free   queue 1           |
| Capsules: rust-1.9 (warm)  node-22 (warm)  py-cuda (cold)        |
| Job: Typex - cargo test - hub rust-1.9 - sync 12 MB - ~40 s      |
| [Send to hub]  [Run local instead]  [Cancel]                     |
+------------------------------------------------------------------+
```
Rules: shows hub, capsule, sync size and wait; a human starts it; local fallback sits beside it; a thin tool shows "via hub" in plain words; nothing auto-starts.

## 8. Remote access and pairing

- The command center binds `127.0.0.1:8787` by default. For the home LAN, use `fbx panel --lan` (binds `0.0.0.0`, saves a token and links) or `fbx panel --bind 0.0.0.0 --token <secret>`; a non-loopback bind without an explicit token loads or creates the saved token, and every API call is checked. Open the join link from the Network tab on the other PC and run the join script or one-liner; allow inbound TCP on the panel port for `LocalSubnet` only in Windows Firewall. The phone path stays Tailscale Serve on the PC, which exposes the local port on your own private network with HTTPS; no router port, no public link. Tailscale Personal is free for personal use.
- Pairing: the panel shows a QR with a one-time code. The phone stores a device key. The panel lists devices and can revoke one.
- PC pairing: every worker PC pairs once with a one-time join token (10 minutes) from `fbx pair token` or from a fresh Pair a PC link or join script. `POST /api/agent/pair` returns a per-PC token and the coordinator stores only SHA-256 hashes in `<config_dir>/pairing.json`. Every agent call (register, heartbeat, poll, result, files, clipboard, profile and transfer replies) needs the panel token and `X-FBX-Pair-Token`. An unpaired PC, wrong token, reused or expired join token gets 401. `fbx pair list` shows paired PCs and open tokens. `fbx pair revoke <pc>` removes the pairing, refuses the old PC token at once, requeues its job and drops the PC from coordinator state, the file maps and the live PC list. The agent saves its PC token in `<config_dir>/agent-pair-<id>.json` for restarts and exits with a clear message when refused.
- Every action records the device and time in the audit log.
- LAN fallback: same pairing, local address, opt-in per PC.
- Chat: the official Freebuff mobile app follows and continues chats on the PC. Bufferx does not proxy prompts. Remote desktop (RDP/VNC over the private network) is the fallback for driving the real window.
- If work Wi-Fi blocks the tunnel, use the phone hotspot. The app says which case it is in.

## 9. Decisions

| ID | Decision | Options | Recommendation | State |
|---|---|---|---|---|
| D1 | Project ownership default | A: locked = exclusive, cleared = shared. B: everything exclusive. C: everything shared | A | **Decided (Dec 14, 2026): A** |
| D2 | Architecture | A: one local service owns state; panel and phone are clients. B: panel-first | A. Phone, moves and PCs need the same service | Open (gates T077; T046) |
| D3 | Phone transport | A: Tailscale Serve. B: public tunnel. C: LAN only | A | Open (gates T086; T046) |
| D4 | Phone scope | A: state and start/stop; chat via official app. B: full editor | A | Open (see D13) |
| D5 | Omarchy PC as worker | A: build a Linux agent later. B: leave it out | A, after other work | Open |
| D6 | Co-driver depth | A: explains, previews, one action. B: autonomous | A. Autonomous operation breaks 5.1 | Open |
| D7 | Whose accounts are the 4 groups? | A: different people. B: one person. C: paid accounts | A | **Decided (Dec 14, 2026): A. Girlfriend and roommates, two per PC.** |
| D8 | Cross-person share model | A: PC owner grants a person. B: project owner invites a PC. C: both | C as full goal, A first; either side revokes | Open (D14) |
| D9 | Freebuff extension level | A: upstream only until Desktop source or written permission. B: fork open components. C: no changes | A | **Decided (Dec 15, 2026): A. No binary patches, no reverse engineering.** |
| D10 | Views | A: Drive default, Tiles opt-in. B: Tiles default. C: one dense view | A | **Decided (Dec 15, 2026): A, by user request.** |
| D11 | Editing model | A: one live copy on home PC, remote editor. B: local edit + sync. C: two-way sync | A first, B later as FR-X6 | Open (gates T102; T046) |
| D12 | Where behavior | A: suggest, human clicks. B: auto-start. C: always ask | A. B breaks 5.1 | **Decided (Dec 15, 2026): A** |
| D13 | Phone prompt path | A: official Freebuff mobile app. B: remote desktop. C: Bufferx submits prompts | A + B fallback; C is dropped | **Decided (Dec 15, 2026): A/B, C dropped (5.1)** |
| D14 | Cross-person sharing gate | A: off until Freebuff answers in writing. B: ship without asking | A (5.1, FR-F14) | **Decided (Dec 15, 2026): A** |
| D15 | "New feature" meaning (Where engine) | A: both new projects and tasks in a project. B: tasks only. C: new projects only | A | Open (design default A; T046 confirms) |
| D16 | Tiles implementation | A: move and resize real windows. B: embed or capture windows. C: synthetic input | A only. B/C break 5.1 and add risk | **Decided (Dec 15, 2026): A** |
| D17 | Board source | A: `board/board.json` with generated Markdown and HTML. B: hand-kept Markdown + separate site | A | **Decided (Dec 15, 2026): A** |
| D18 | Tiles view on one monitor | A: Bufferx becomes a slim top dock strip; tiles use the area below. B: panel hides, hotkey shows it. C: panel stays a separate window | A; full panel on the other monitor when there are two screens | **Decided (Dec 15, 2026): A (design default; change if you prefer B or C)** |
| D19 | Repo visibility and release | A: keep repo, docs and email draft private for now; revisit public release later. B: public now | A | **Decided (Dec 15, 2026): A. Private for now; revisit in a few months after Freebuff answers Q12/Q13. Private does not change the Terms.** |
| D20 | Tool Hub scope | A: remote tool use (builds, tests, GPU jobs, CLI tools) + remote desktop for GUI tools. B: caches first. C: all | A; caches optional later (FR-H9) | **Decided (Dec 15, 2026): A** |
| D21 | Hub PC and OS | A: 3060 PC, Windows 11 + WSL2 now, Linux dual boot later. B: main PC. C: new server. Revised: 3060 PC, Omarchy only on the whole 500 GB disk; Windows and Dell recovery wiped; no dual boot | A, revised | **Decided (Dec 15, 2026; revised same day): 3060 PC, Omarchy only. The hub-side agent owns the wipe/install; no dual boot. Wi-Fi AX1675x; wired Ethernet for install.** |
| D22 | Tools allowed on the hub | A: open-source user-facing tools only; platform layer (Omarchy/Linux, NVIDIA driver, CUDA runtime, Docker/Podman) allowed as base prerequisite. B: also licensed tools, one user at a time | A | **Decided (Dec 15, 2026): A** |
| D23 | Where Freebuff runs | A: on each PC; hub never runs accounts. B: on the hub | A | **Decided (Dec 15, 2026): A. Lend the tools, not the account.** |
| D24 | Hub fallback | A: small local toolbelt stays. B: hub only | A | **Decided (Dec 15, 2026): A** |
| D25 | Hub network | A: same home LAN, hub can stay on. B: remote over Tailscale | A for v1; remote later | **Decided (Dec 15, 2026): A** |
| D26 | Hub budget | A: existing PCs only. B: add SSD/RAM. C: new server | A for the pilot | **Decided (Dec 15, 2026): A** |
| D27 | Hub power, input and encryption | A: always-on hub, monitor auto-off, Deskflow for cross-OS keyboard/mouse, skip LUKS on the home LAN (or USB keyboard/TPM), measure idle and add tested overnight suspend/WoL; B: keep Windows input tools; C: full encryption without a boot keyboard | A | **Decided (Dec 15, 2026): A. Mouse Without Borders is Windows-only; Deskflow replaces it. Wake-on-LAN needs Ethernet; Wi-Fi wake is not trusted.** |

## 10. Milestones

| ID | Goal | Done when |
|---|---|---|
| M0 | Core, CLI, docs, board (done) | CLI works; discovery; spec, board, site exist |
| M1 | Ownership and registry | 2 accounts from panel; locked project refuses wrong profile; one-screen allow |
| M2 | Drive view (default) | 2 accounts can run a real session from Drive view with no terminal; 4 lanes fit; keyboard works |
| M3 | Tiles view (opt-in full view) | 2 and 4 real windows tile, take input, switch tabs; Drive hides and restores them |
| M4 | Co-driver and needs-you | Panel says what needs you; action previews; 2 clicks |
| M5 | Where engine | A project with a GPU need routes to the 3060 PC; missing tool shows a fix; edit names the home PC |
| M6 | Phone and remote | Phone pairs; starts and stops; continues chat in the official app; no token or prompt leaves Bufferx |
| M7 | Transfers and live copy | Move Typex with plan, verify, rollback; edit through remote editor on home PC |
| M8 | Fleet and shares | Human-started task on a free PC visible on phone; share works only with grant and a written Freebuff answer |
| M9 | Freebuff upstream | Source register, upstream asks recorded, guard tests pass, one contribution path ready |
| M10 | Linux agent (conditional D5) | Omarchy PC joins and takes a human-started task |
| M11 | Release | New person reaches 1 account; two people reach 2; all demos recorded; every FR Built or Dropped |
| M12 | Tool Hub (Workshop mode) | On the 3060 hub: one real build/test via snapshot job, one CLI command via thin tool, one GUI desk session; fallback works; no Freebuff accounts on the hub |
| M13 | Command center (built) | One panel shows accounts, jobs, file map, fleet, network devices, Pair a PC join link, Move workflow (accounts imported, sign-in checklist, project scan, ready banner, Start all / Stop all) and metrics; a local job and an agent job run; Apply/Discard works; wait estimate and token gate pass; clipboard reaches an agent; real two-PC LAN test is the remaining gate |

## 11. Open questions

| ID | Question | Why it matters |
|---|---|---|
| Q1 | Is Z760 this PC or another PC? (Measured: LEGIONPC, i5-11400, 15.7 GB) | Correct machine record |
| Q2 | Did "3gb RAM" mean 32 GB? | Capacity planning |
| Q3 | What is "murpyette.mamagmail.com"? | A PC, an email, or both |
| Q4 | Which email owns which project? | Fills allow-lists and labels |
| Q5 | Which projects are exclusive, shared? | Fills SETUP section 6 |
| Q6 | iPhone, Android, or both? | Answered: iPhone only (Dec 14, 2026) |
| Q7 | Does the official Freebuff mobile app show your PC chats on your iPhone today? | Confirms the D13 chat path |
| Q8 | Does work Wi-Fi allow a personal VPN? | Remote plan |
| Q9 | What projects live on the 3060 PC? | Answered in part (Dec 15, 2026): another agent on the 3060 PC handles backup and the wipe; not the Bufferx agent |
| Q10 | D5: Linux worker, yes or no? | M10 in or out |
| Q11 | Which editor should remote edit open by default: VS Code Remote-SSH, a browser editor, or just Explorer/terminal? | FR-X3 |
| Q12 | Written answer from Freebuff: is cross-person PC sharing (own account, own project, owner grants) allowed? | Gates M8 shares (FR-F14) |
| Q13 | Is the Desktop source available, or will Freebuff allow a fork in writing? | Gates D9 L2 (FR-E6) |
| Q14 | Which PC is the home for Typex, ironruby and the UEFN projects? | Fills home PC records |
| Q15 | What tools are on the 3060 PC now, and on its Omarchy hub (languages, GPU, Docker)? | First tool scan (FR-C1) and hub capsules |
| Q16 | Which monitor and how many tiles by default for Tiles view? | FR-G8, FR-G9 |
| Q17 | Which paid plan do you plan to buy, and for which account? | Shows plan state; honest use (5.1) |
| Q18 | What are the 3060 PC specs (RAM, free disk, Windows edition, LAN)? | Partly answered: i5-12400, RTX 3060, 500 GB disk, Killer Wi-Fi 6E AX1675x (Intel AX210), Killer E3100G Ethernet, Wi-Fi-only daily. RAM and disk health still open. |
| Q19 | Which open-source tools and versions must the first capsule have (Rust, Node, Python, PyTorch)? | First capsule manifest |
| Q20 | Where is the USB drive for the Linux dual boot, and when? | Answered (Dec 15, 2026): no dual boot; hub wiped to Omarchy only. USB is used only for the Omarchy installer. |
| Q21 | Which project is the pilot for snapshot jobs, thin tools and the hub desk? | T158 pilot demo |
| Q22 | Which people use the hub, and may each have their own account on it? | Quotas, separation and guest gate |

## 12. Definition of finished

Tick every line. Then the product is finished.

- [ ] 2 real accounts (one per person) run at once on the main PC; 3 as a stretch; 4 lanes fit in Drive view.
- [ ] A shared project opens in every allowed profile without a lock error.
- [ ] An exclusive project refuses every other profile, with a clear fix.
- [ ] Policy change works in one screen and writes an audit line.
- [ ] Drive view is the default: 4 accounts start, switch and stop with the keyboard, no terminal, details closed.
- [ ] Tiles view is opt-in: 4 real Freebuff windows tile with tabs; typing goes to the real app; Drive hides and restores them.
- [ ] Co-driver explains each state and previews every action it offers.
- [ ] Where engine picks a PC with the tools, explains why, probes it, and shows the fix when no PC fits.
- [ ] Edit opens the home PC's live copy through a remote editor; stale copies are archived and warn.
- [ ] Phone pairs by QR; from another network it shows state, starts and stops sessions, and hands chat to the official Freebuff app; no token or prompt leaves Bufferx.
- [ ] A project moves between PCs with plan, cost, verification and rollback.
- [ ] A human-started task runs on a free PC in the fleet and shows on the phone; nothing auto-starts.
- [ ] Cross-person share works with a grant, own account only, limits and revoke, after a written Freebuff answer.
- [ ] A new person reaches 1 account; two people reach 2, with the guide and the wizard.
- [ ] fbx builds and runs on Windows and on Linux (Omarchy), same commands.
- [ ] Freebuff source and license register is current; upstream asks are recorded; guard tests pass; no binary patch, no synthetic input, no inference calls.
- [ ] Every required FR in this spec is `Built` or `Dropped` with a reason in the change log; optional FRs (FR-X6, FR-G10, FR-F8) are `Built`, `Dropped`, or marked `Optional - not in v1`; no P0 or P1 bug is open.
- [ ] Board totals are current; every milestone demo is recorded; SETUP.md has no unanswered question.
- [ ] Hub runs one real build/test via a snapshot job and returns logs and artifacts; the home copy changes only on accept.
- [ ] A thin CLI tool (`cargo` or `node`) works inside a local Freebuff session, with a kill switch and local fallback.
- [ ] One open-source GUI tool opens on the hub via remote desktop; one person at a time per GPU.
- [ ] The hub holds no Freebuff profiles or tokens; open-source tools only; LAN only; a human starts every job.
- [ ] Hub offline: the local toolbelt works and hub jobs say offline.
- [ ] Command center: one panel shows accounts, jobs, file map, fleet and metrics; a local job and an agent job run; Apply/Discard works; wait estimate and token gate pass.
- [ ] Real two-PC LAN test passes; no anonymous API; an 8-hour soak leaves no stuck job or memory leak.

## 13. Change log

| Date | Change |
|---|---|
| Dec 14, 2026 | v1.0. Phone, project mobility, co-driver and fleet added as first-class scope. D1 raised. Scoped unlock replaces blanket unlock. Task list added. |
| Dec 14, 2026 | D1 decided: A. Phone target: iPhone only. |
| Dec 14, 2026 | Speed pass: parallel up/down, one scan for ls, 100 ms poll, LTO/strip. Linux backend and musl binary. 3 copies 8.9 s serial vs 2.96 s parallel. |
| Dec 14, 2026 | Account limits recorded (5.1). D7 raised and decided: A, different people, two per PC. |
| Dec 14, 2026 | Auto-discovery added (FR-R10): 37 projects, 4 accounts, 36 exclusive, 1 shared. |
| Dec 14, 2026 | GPUI panel first version code (FR-P13): builds and opens; actions not clicked yet. FR-F9 and D8 added. |
| Dec 15, 2026 | **v2.0.** Drive view (default) and Tiles view (opt-in) added as the core panel. Where engine, live-copy editing, honest-use rules from the Freebuff Terms (Dec 26, 2026), Freebuff upstream-only extension policy, cross-person share gate. Board system: `board/board.json` renders to TASKS.md and board.html. |
| Dec 15, 2026 | **v2.1.** Tool Hub (Workshop mode) added after user answers: 3060 PC hub with Windows 11 + WSL2 now and Linux dual boot later; remote tool use plus remote desktop for GUI tools; open-source tools only; Freebuff stays on each PC; small local fallback; home LAN; existing PCs only; repo private for now. Decisions D19-D26, requirements FR-H1..H14, milestone M12, tasks T143..T162. |
| Dec 15, 2026 | **v2.2.** Command center built: `fbx panel` local dashboard and coordinator, `fbx agent` remote worker, human-confirmed job queue, file map across PCs, snapshot send/return with Apply/Discard, wait estimate with basis, metrics and insights, token gate. New section 5.7, requirements FR-K1..K14, milestone M13, epic E14. Tool Hub protocol, failure cases and staging added to 5.6. |
| Dec 15, 2026 | **v2.3.** Network view and clipboard send built: Network tab and `fbx net` scan PCs/phones on the local subnet, show basic diagnostics and ping; clipboard from the panel PC reaches a selected Bufferx PC. New section 5.8, requirements FR-K15..K16, tasks T179..T182. |
| Dec 15, 2026 | **v2.4.** Hub OS decision revised (D21): 3060 hub becomes Omarchy-only; Windows 11 and Dell recovery wiped by the hub-side agent; no dual boot. D27 adds hub power/input/encryption: Deskflow replaces Mouse Without Borders, skip LUKS or use USB keyboard/TPM, measure idle and add tested suspend/WoL. Wi-Fi AX1675x (Intel AX210) and E3100G Ethernet recorded. Tool Hub text updated from WSL2/Windows to Omarchy/Linux; tasks T143, T145, T146, T154, T161, T182 updated; T183-T185 added (T183 depends on T045 backup); handoff in `docs/HUB-OMARCHY-HANDOFF.md`. |
| Dec 15, 2026 | **v2.5.** LAN join flow: `fbx panel --lan` opens the panel on the home LAN, loads or creates a saved token and saves panel/join links. Network tab adds a Pair a PC card; token-checked `/join` page serves `Join-Bufferx.cmd`, `fbx.exe`, the static Linux binary and PowerShell/Linux one-liners; local PC IP refreshes. New FR-K17 and T186; setup, handoff and firewall notes updated. |
| Dec 15, 2026 | **v2.15.** Policy store (T018): new `src/policy.rs` reads and writes `<project>/.freebuff/fbx-policy.json` (exclusive/shared, allowed account ids, updated at/by; old field names accepted); discovery reads the file for every project after the registry merge, so the file wins over the cache, and records policy errors; `launch::start_with` checks the profile's state projects and blocks start on any unreadable or invalid policy file. 53 lib tests. |
| Dec 15, 2026 | **v2.16.** Upstream repo survey (T142): cloned `CodebuffAI/freebuff` at `b81bf46`; mapped CLI, SDK, runtime, agents and package paths and where each upstream ask would live; recorded build attempts (Bun 1.4.2 and pinned 1.3.14 install works; `build:sdk` and `build:freebuff` fail at `dts-bundle-generator`/`ts.sys` on Windows; Docker missing; no `.env.example` or `.env.local` in the public clone; Desktop source absent). Notes in `docs/FREEBUFF.md`; FR-E3 still waits for T124/T125. |
| Dec 15, 2026 | **v2.18.** Policy model (T021): `src/policy.rs` adds `effective`, `default_for_lock`, `is_locked` and `Policy::allows`. An explicit `fbx-policy.json` wins; without one, default D1 applies: a locked project (Freebuff record keeps `accountId` or `apiHost`) is exclusive for the locked account, and a cleared project is shared. A shared allow-list limits access to the listed accounts (an empty list allows every account); an exclusive list with more than one account or an empty one fails closed. Discovery uses the model for every project, so a missing policy file follows D1 and no longer keeps a stale cached policy. 57 lib tests. |
| Dec 15, 2026 | **v2.19.** Common-root project scan (T028): discovery now walks the home folder and common project folders (Desktop, Documents, Downloads, Projects, Source, repos, dev, code, work, workspace; depth 3, max 5000 folders, symlinks and heavy folders skipped) and adds any folder with a non-empty `.freebuff/project-id` that is not already known by path or project id; `FBX_SCAN_ROOTS` overrides the roots. New folders appear in `fbx discover` and `fbx projects` before any Freebuff state knows them; policy files are still read over the scan. New lib tests cover new, nested, known-by-path and known-by-id folders. |
| Dec 15, 2026 | **v2.17.** Tool Hub contracts: `docs/TOOLHUB.md` lists the hub registry, capsule manifest, hub job and log, snapshot manifest and return patch, thin-tool wrapper, quota/queue/GPU lease, audit, Where, pair/auth, port forward and desk fields, plus the file owner for each contract and the parallel card handoff for T145-T158. No hub feature is marked built; only the contracts are defined. `docs/SPEC.md`, `docs/HUB-TOOLS.md`, `README.md` and `docs/HANDOFF.md` link the page. T144. |
| Dec 15, 2026 | **v2.24.** Scoped unlock (T023): `policy::allowed_unlock_paths` lists state projects whose effective policy allows the profile account and no path with a failed policy check. `launch::start_with_options` and `fbx unlock <profile>` now pass only those paths to `lock::unlock_state_file` instead of clearing every folder lock; a blocked project keeps its `accountId` and `apiHost` lock. `fbx unlock main --all` remains an explicit manual flag. New lib test: an allowed project unlocks while a blocked project keeps its lock and still blocks start. |
| Dec 15, 2026 | **v2.21.** Start guard (T022): `policy::check_profile_state` now checks each state project against its effective policy (file wins, else default D1) and the profile's account. A profile whose account is not allowed, or a host-only lock with no account owner, is blocked before start. Every blocked message names the fixes: add account, change policy (`.freebuff/fbx-policy.json`), or move PC. The panel shows a Start blocked dialog with Add account, Change policy and Move PC buttons, and the Needs you list shows blocked profiles. New lib tests cover denied accounts, shared allow-list changes, cleared projects, host-only locks and the fix wording. |
| Dec 15, 2026 | **v2.22.** Policy CLI (T024): `fbx policy <project> [--json]` shows one project's effective policy, allow-list, locked account and whether a policy file exists; `fbx policy <project> exclusive [account]` locks the project to one account (default: its locked account); `fbx policy <project> shared [account,...]` shares it with an allow-list (no accounts means all accounts). The project can be named by path, project id or unique name; ambiguous names ask for a path or id. Changes validate the exclusive one-account rule, save `.freebuff/fbx-policy.json` with updated time and user, and write a policy_change audit line. `fbx projects` now shows allowed accounts when set. New lib tests cover kind and account parsing, record validation and the rejected exclusive write. |
| Dec 15, 2026 | **v2.23.** Start limits (T030): new `src/limits.rs` checks limits before start. A soft disk block refuses when free disk is below the floor (default 5.0 GB, env `FBX_DISK_FLOOR_GB`, 0 disables) and shows real free GB, total GB and floor GB plus the `--force` override. The memory warning shows free RAM of total RAM when free RAM is low (default 2.0 GB, env `FBX_MEM_WARN_GB`) and before the next start reaches the copy cap. Starts from CLI and panel use the check; `fbx doctor` shows the floor and current free numbers; every limit block writes an audit line. 67 lib tests. |
| Dec 15, 2026 | **v2.37.** Live copy record and writer lock (T094): new `src/live_copy.rs` stores one record per project under `<config_dir>/live-copy/` (override `FBX_LIVE_COPY_DIR`) with project id/name, home PC, home path, copies marked `home` or `archived`, last synced time and writer lock. The writer lock is also a file in the project at `.freebuff/fbx-writer-lock.json` naming holder, kind (`session`, `editor`, `transfer`, `writer`, `sync`, `desk`), PC, acquired time and expiry (default 4 hours; stale locks expire). Only the home copy passes `check_writable`; a second writer gets the holder's name in a clear message; only the holder can release; changing home is refused while locked. `fbx live-copy [list|<project> show|home|add-copy|lock|release|writable|synced] --json` and `GET/POST /api/live-copy` expose it; the transfer plan blocks while a lock is active. 7 new lib tests. |
| Dec 16, 2026 | **v2.39.** Archive transfer mode (T096): new `src/archive_transfer.rs` plans and applies a folder archive between two local paths for folders without Git. A dry-run plan lists every included file with size and SHA-256, excluded paths and blockers. `apply` packs a deterministic stored zip written in pure Rust (or a 7z archive through an installed 7-Zip with `--format 7z`), extracts it to a new or empty target folder, and verifies every target file checksum, size, missing file and unexpected extra file. Excludes cover `files::SKIP_DIRS`, `.fbx-*`, profiles, `.env*`, secret files, `*.log` and fbx token/link files. It refuses Git folders, missing sources, same or nested paths, non-empty targets, unsupported formats and unsafe archive paths; the source is never changed. `fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply] [--json]` is a dry run by default. 5 new lib tests cover SHA-256 vectors, a round trip with excludes and deterministic archive bytes, checksum mismatch/missing/extra detection, unsafe inputs and unsafe zip entries. No PC-to-PC transport and no real 7z run (7-Zip is not installed on this PC). |
| Dec 16, 2026 | **v2.40.** `fbx serve` modes (T108): one binary runs agent or coordinator. `fbx serve agent ...` uses the existing agent loop, `fbx serve coordinator ...` (or plain `fbx serve`) uses the panel/coordinator. Agent register adds explicit `spec` (os, arch, cpu, ram_gb), `tools` (detected plus probe-ok tools) and `capacity` (max_copies, disk_floor_gb, mem_warn_gb); the coordinator stores them on `PcInfo`, merges tools into tags, exposes `capacity` in `/api/state`, updates capacity on heartbeat, and keeps old agents working. FR-F1 Built; FR-F2 In progress (revoke waits). |
| Dec 15, 2026 | **v2.38.** Git transfer mode (T095): new `src/git_transfer.rs` plans and applies a transfer between two local paths. `git bundle create --all` carries repository history; the target must be new, empty, at the same commit or a clean ancestor and is fast-forwarded from the bundle. Working-tree sync copies modified and untracked files and removes deleted paths while excluding `files::SKIP_DIRS`, `.fbx-*`, profiles, `.env*`, secrets and `*.log`. It refuses missing or non-repo sources, same or nested paths, non-empty non-git targets, dirty or diverging target repos, unrelated target files and modified tracked protected paths. `fbx transfer-git <project> [--from <path>] --to <path> [--apply] [--json]` is a dry-run by default; `--apply` verifies HEAD, dirty paths and content, `git fsck` and bundle validity. 4 new lib tests use real temporary Git repos. No PC-to-PC transport (T097). |
| Dec 15, 2026 | **v2.35.** Transfer plan (T092): new `src/transfer_plan.rs` builds a plan before any byte moves: source and target PC, mode (move/copy with plain wording), method (`git-bundle+tree` for a git repo, `archive-zip` otherwise, caches excluded), bytes and files, estimate (default 20 MB/s), disk headroom (10%), target free disk, sessions or editor to stop, power note and one cost line with GB, minutes, disk, power and attention note. It blocks when no source copy is found, source and target are the same PC, or the target disk is too small. `fbx plan <project> [--from PC] [--to PC] [--mode move|copy] [--json]`, `GET /api/transfer-plan` and a Network **Transfer plan** card show the plan; `confirm_required` stays true and no byte moves. 4 new lib tests. |
| Dec 15, 2026 | **v2.36.** Transfer speed estimator (T093): new `src/transfer_speed.rs` stores the learned speed in `<config_dir>/transfer-speed.json` (override `FBX_TRANSFER_SPEED`), uses the last real transfer's actual speed when present, else 20 MB/s default or a 20 MB local probe, records actual bytes/seconds with an estimate-vs-actual comparison line, and feeds the learned speed into `transfer_plan`; `fbx speed [--probe] [--json]` and `fbx speed record` expose it, `GET /api/transfer-speed` returns it, and the Transfer plan card shows source, note and last comparison. 8 new lib tests. |
| Dec 15, 2026 | **v2.25.** Tool scan (T065): new `src/tools.rs` checks program names on PATH for rustc, cargo, node, npm, pnpm, python, pip, uv, git, docker, editors, nvidia-smi, nvcc, dotnet, java, bun, go, podman, ffmpeg, clang, deno, ruby and php, plus CUDA from `CUDA_PATH`, the standard CUDA folder or nvcc. It records OS, arch, CPU, RAM total, disk total and free GB with a UTC timestamp in `<config_dir>/tool-scan.json` (override `FBX_TOOL_SCAN`). No command is spawned. `fbx tools [--refresh] [--json]` loads the saved scan or scans again. 4 new lib tests cover PATH detection, save/load with time, CUDA sources and a live scan. |
| Dec 15, 2026 | **v2.26.** Project needs (T067): new `src/needs.rs` auto-detects tools and versions from common manifests and reads/edits `<project>/.freebuff/fbx-needs.json`. Discovery stores effective needs on every `ProjectInfo` (`needs`) with detected tools, added/removed tools, versions, GPU, OS, minimum RAM/disk, notes, other fields, file path and any read error; an invalid file is reported in warnings and shown, not hidden. `fbx needs <project> [--json]` shows everything; `add`, `remove`, `set gpu|os|ram|disk|notes`, `clear`, `version` and `remove-version` save the file and stick (removed tools stay removed); unknown fields are kept. `fbx projects` shows a needs summary. New lib tests cover manifest detection, edits that stick, invalid files and unknown fields. |
| Dec 15, 2026 | **v2.28.** Tool scan registry and age (T066): `Discovery` now stores the tool scan (`tools`) in `registry.json`; discovery calls `tools::sync()` and refreshes `tool-scan.json` when the machine facts or the found-tool list change, keeping the old scan and time when nothing changed. `fbx tools` shows the scan age and a `STALE` marker after 24 hours (or for an empty scan) and says to run `fbx tools --refresh`; `--json` adds `stale`, `age_secs` and `age_text`; `fbx discover` shows scan age and stale state; `fbx tools` without `--refresh` also refreshes on a machine/tool change. New lib tests cover age text, stale state, no-change time keeping and refresh after a tool or machine change. |
| Dec 15, 2026 | **v2.30.** Policy change dialog (T026): new `GET /api/policy?project=` returns the project's policy file, effective policy, discovered accounts and warning; `POST /api/policy` validates `project`, `policy` and `allowed_accounts`, requires a discovered project folder on disk, saves through `policy::set_policy` as actor `panel` and writes a `policy_change` audit line. The dashboard adds a **Change policy** dialog from Migrate project rows, the Drive Where bar and the Start blocked dialog: toggle Exclusive or Shared, toggle account rows (exclusive needs one, shared with none allows all), show the warning, then save. `policy::policy_change_event` builds the readable audit line. 87 lib tests. |
| Dec 15, 2026 | **v2.31.** Where match and score (T069): new `src/where_engine.rs` builds candidates for this PC (from the tool scan) and paired PCs (coordinator state), applies hard filters first (online, OS, required tools with aliases, minimum version when both sides report one, GPU, RAM, free disk, allowed account and readable policy), then scores by project already home there, warm/idle PC, tools ready, free disk/RAM and recent use. A GPU job rejects PCs without a GPU, so it picks the GPU PC; the choice carries the top two reasons, and a no-match choice lists the missing needs. `GET /api/where` adds candidates and per-project, per-action suggestions; the Drive Where bar shows the suggested PC and its reasons or the missing list; `fbx where <project> [--action <action>] [--json]` shows the suggestion in the terminal. 91 lib tests; FR-C4 Built. |
| Dec 15, 2026 | **v2.34.** No-match card (T071): `where_engine::Decision` adds `no_match` (`missing`, `guide`, `move_project`, `picks`, `next_actions`). The guide maps each missing need (GPU, OS, RAM, free disk, versions, tools, online, allowed account, readable policy, no PCs) to a clear install or fix action. Every failed candidate becomes a pick option with a warning that names its missing needs. `fbx where` prints the next actions on no match, and the Drive Where bar shows the missing list, guide chips, move-project line and a Pick another PC select that displays the warning before use. New lib tests cover the card contents and the empty-candidate case. |
| Dec 15, 2026 | **v2.29.** Action needs (T068): `src/needs.rs` adds editable action rules for start, edit, build, test, run and render in `.freebuff/fbx-needs.json` (`actions` map with tools, gpu, notes). Effective needs per action combine project needs with the rule; render defaults to GPU on. `fbx needs <project>` lists every action with tools, GPU, source and notes; `fbx needs <project> action <action> gpu on|off | add <tool> | remove <tool> | notes <text> | clear` edits a rule. New `GET /api/where` returns project needs and actions for the Drive Where bar, which shows the selected project and action needs plus rule chips (render shows GPU required). 83 lib tests. |
| Dec 15, 2026 | **v2.20.** Audit log core (T029): new `src/audit.rs` writes `AuditEvent` lines to `<config_dir>/audit.jsonl`, rotates to `audit.jsonl.1`..`.3` at 1 MB and skips bad lines on read; `fbx audit [--tail N] [--kind K] [--json] [--export FILE|-]` prints or exports readable who/what/when lines; starts, stops, stop all, restarts, unlocks, deletes, policy changes (`policy::save_audited`), job start/cancel/done/fail/apply/discard, PC pairing, transfers and transfer clears write audit lines; share/revoke and hub calls wait on T115/T116/T156. 58 lib tests. |
| Dec 15, 2026 | **v2.14.** Short join link and code: `/api/network` adds `join.short_url`, `join.code` and `join.expires_in`; `GET /j/<8-digit-code>` serves the join page without copying the long token link; the code expires after 10 minutes and 10 wrong tries per IP per minute get 429; Network tab shows the short link first, keeps the long link in a details row, and every Copy join link button uses the short link; `join-link.txt` holds the short link and is rewritten every 10 minutes when the code rotates; `join-long-link.txt` holds the long link; the startup message says the short link expires in 10 minutes; join page, PowerShell line and script warn to run from the Bufferx folder with `profiles`. 47 lib tests; T197. |
| Dec 15, 2026 | **v2.13.** One Drive panel for every paired PC: agents report profiles (`caps` adds `profiles`) on register, heartbeat and action reply; `/api/state` adds `remote_profiles` and remote attention keys; Drive gets accounts from all paired PCs, a PC filter (remembered), PC and offline chips, remote start/stop/restart/open-window, per-PC Start all / Stop all, drawer PC row, last-action notes and an old-agent update note; `POST /api/profile/start|stop|restart|focus` and `/api/profiles/start-all|stop-all` accept `pc` and queue actions for the owning PC with offline, old-agent and unknown checks; README, site and spec wording separates "Freebuff runs on each PC" from "one panel controls every paired PC"; new section 5.12, FR-K22, T196; 46 lib tests; release v0.2.0. |
| Dec 15, 2026 | **v2.12.** Drive view and release hardening: Drive is the default tab with account lanes (4 fit, extra accounts fold into an N-more row), horizontal needs-you strip, details drawer (state, port, pid, memory, uptime, folder, note, log, actions, Esc close), batch controls, empty state and keyboard 1-4 / Enter / Esc; `POST /api/profile/focus` brings a running profile's visible window to the front on Windows; agents report a `transfers` capability, old agents get an Old agent badge, Copy join link and 409 update errors, while still receiving panel clipboard; security review in `docs/SECURITY.md` (token required in every panel mode including loopback, JSON Content-Type and same-origin Origin guard on POST, canonical inbox check, token file permissions, security headers, no-token tests for all 37 API routes). 43 lib tests. |
| Dec 15, 2026 | **v2.11.** Unified PC network pass: `/hello` lets LAN Scan name other Bufferx panels; clipboard moves between any two joined PCs (`/api/clipboard/transfer`, `clipboard_get` poll, agent read reply, panel inbox or target delivery, direction-aware status); file transfers push from panel to remote (`Downloads/Bufferx`), fetch remote to panel inbox with token-checked Download, or relay remote to remote through `POST /api/transfers` with 16 MB limit, safe names, persisted queue/inbox, status list and clear. Network tab adds From/To clipboard and file cards, transfer list and panel-found labels. Follow-up: empty files allowed, transfer/clipboard replies retry and are idempotent, From/To selects auto-fix a same-PC pair, Network auto-scans once on first open and offers Copy join link on unpaired panel rows. 41 lib tests. |
| Dec 15, 2026 | **v2.10.** Panel performance pass: 15 s passive device cache and a separate 15 s local network cache that refreshes after expiry even when a Scan is cached; metrics events cached by path, size and modified time; log tail reads only the last 512 KB, keeps a line at the window edge and widens only if it has fewer than N lines; `build_state` reads the log once per profile; `fbx bench` adds metrics log, `recap (warm)` and project scan lines. Measured: `/api/network` 68 to 76 ms each call before, cold 72.0 ms then 11.3 ms and 1.2 ms after; after Scan 10.6 ms, 51.8 ms after 15 s local expiry, then 1.2 ms; warm `/api/state` 2.1 to 2.2 ms; metrics cache invalidates on append (60 s to 90 s in a temp panel); 1.3 MB log tail correct. 37 lib tests. |
| Dec 15, 2026 | **v2.9.** Project registry list (T017): `ProjectInfo.home_pc` defaults to this PC and is preserved from the last registry; registry-only project records are merged back so a missing state file cannot drop them; `fbx projects [--json]` lists every project with policy, account, copies, home PC, path and missing flag. Recap live-session card says `1 live session now` when no session started today and live time comes from an earlier day. 34 lib tests. |
| Dec 15, 2026 | **v2.8.** Recap uses local calendar days: sessions and live time that cross midnight are split by local day, a session counts once on its start day, the panel/CLI/export show the local date and local clock time, and day starts handle DST offset changes. Markdown export escapes HTML and Markdown metacharacters. The Omarchy hub unit sets a PATH for user tools and the installer enables then restarts the service, so a rerun picks up a new token or binary. 32 lib tests. |
| Dec 15, 2026 | **v2.7.** Recap and journal built: `GET /api/recap`, `POST /api/recap/note`, `GET /api/recap/export`, `fbx recap` with `--json`, `--md`, `--html` and `--note`; Recap tab with Today, Last session, This week, notes, copy/download and timeline. Live PC stats built: agents send CPU/RAM/disk/uptime/tools on register and heartbeat, the panel samples itself, and Fleet/Network/Overview show them. Omarchy hub bootstrap built: token-checked `/join/hub-install.sh` installs a systemd user service with `--tags hub` and Wayland env; guides `docs/RECAP.md` and `docs/HUB-TOOLS.md`. New section 5.10, FR-K19, FR-K20, FR-H15, T190-T193. |
| Dec 15, 2026 | **v2.6.** Move workflow into Bufferx: `GET /api/migrate` and `fbx migrate [--json]` build a read-only plan from discovered accounts/projects, profiles and file map; Move workflow tab creates profiles per unlinked account, starts sign-in windows, scans project files, lists projects and shows Ready to retire the old workflow only when every found account is linked to a signed-in profile and existing project folders are mapped; Accounts adds Start all / Stop all. New section 5.9, FR-K18, T187-T189, guide `docs/MOVE-WORKFLOW.md`; spec, README, setup, new-user and handoff notes updated. |
| Dec 15, 2026 | **v2.27.** Policy fixture tests (T025): `tests/policy_fixture.rs` with fixtures under `tests/fixtures/policy/` checks three cases against the same profile state (account `acct-b`): an exclusive policy for `acct-a` blocks start, a shared policy for `acct-b` opens start, and changing the policy from exclusive to shared unlocks start and the folder appears in `allowed_unlock_paths`. 3 integration tests pass. |
| Dec 15, 2026 | **v2.33.** Real probe (T070): new `src/probe.rs` probes this PC before a Where suggestion is trusted. It runs each installed tool's version command (git, node, python, docker, rust, editors and others), checks the signed-in profiles for login state, and asks `nvidia-smi` for GPU model and VRAM (CUDA as a fallback). A tool on PATH whose version command fails or gives no version is reported as installed but broken; `Where` catches it with a `missing: <tool> installed but broken` line and does not count a broken GPU tool as a GPU. Agents send the probe report on register and heartbeat; the coordinator stores it on each PC; `fbx probe [--json]` runs and saves a local report (schema 1, timestamp). New lib tests cover version and login parsing, broken tools, GPU parsing/broken smi and Where rejection. |
| Dec 15, 2026 | **v2.32.** Copy inventory (T091): new `src/copies.rs` lists copies per project with PC, path, file count, bytes, git state (branch, short commit, dirty, or no git) and role home or archived. The local copy is measured from disk with the file-map skip rules; other copies come from file maps on every PC. One home copy is chosen on the project's home PC (path match preferred); other existing copies are archived. The file map root records `.freebuff/project-id` and git state. `fbx copies [project] [--json]` and `GET /api/copies` show the inventory. New tests cover disk size/file count, git clean/dirty, remote copies, local map dedup, missing folders and home/archived roles. |
| Dec 16, 2026 | **v2.47.** Direct PC-to-PC transfer (T098): new `src/direct_transfer.rs` pulls one offered file in 256 KiB HTTP chunks straight from the source PC to the target PC with the shared panel token; no file bytes go through a phone or the panel browser. Offers (`D001`...) live in `<config_dir>/direct-transfers/offers.json` (override `FBX_DIRECT_DIR`) with status queued/running/stopped/done/failed, byte offset, SHA-256 and saved path. Source PC routes: `POST /api/direct/send` queues a local file path for a paired PC and refuses non-files, profiles folders, Bufferx data, secret/token/log names, offline PCs and old agents without the `direct` capability; `GET /api/direct/status` and `/api/direct/chunk?offset=&len=` serve state and bytes; `GET /api/direct/list`, `POST /api/direct/stop` and `/api/direct/resume` manage the queue; `POST /api/agent/direct/progress` records target progress. Target agent receives a `direct_pull` payload, writes a `.part` file, resumes from its size, checks stop before each chunk, streams SHA-256, verifies the checksum, and saves to Downloads/Bufferx without overwriting. `fbx transfer-direct send <project> --file <path> --to <pc> | list | stop <id> | resume <id>`; new capability `direct`; old agents still work. FR-T7 In progress (phone approval waits), FR-M12 In progress, NFR-6 In progress. |
| Dec 16, 2026 | **v2.44.** Live PC registry (T109): new `src/pc_registry.rs` builds one list of every PC, copy and state from coordinator state, file maps and live-copy records: state `free` or `busy` for local PCs, `free` (heartbeat 20 s or less), `stale` (up to 60 s) or `offline` for remote PCs, copies grouped per PC with project, path, home/archived/copy role, files, bytes, git state and last sync; a PC with only a file map still appears offline. `GET /api/pcs`, `fbx pcs [--url URL] [--token T] [--json]`, `/api/state` PC rows add `state`, `state_text`, `copies`, `copies_count`, `copies_bytes`, `last_sync` and top-level `pc_totals`; Fleet shows state and a copies block; FR-R9 Built, FR-F2 list part built (revoke waits T110). |
| Dec 16, 2026 | **v2.42.** Hub workspace snapshots (T147): new `src/hub_snapshot.rs` implements the TOOLHUB section 5 contract and packs a project into `<config_dir>/hub/workspaces/<id>/` as a git bundle plus working tree (symlinks refused, excluded and deleted tracked paths removed) or a deterministic tar archive for non-git folders, with SHA-256 per file and a manifest body hash, `path_map` back to local, `ReturnPatch` with changed/added/deleted/artifacts/conflicts, apply only on human accept (writes changed/added files, never deletions or artifacts, refuses on conflicts or late home edits), and discard removes the hub workspace without touching home; `fbx snapshot pack|verify|show|return|apply|discard|map` CLI; FR-H4 In progress; 10 lib tests and CLI smoke. |
| Dec 16, 2026 | **v2.43.** Delta transfer mode (T097): new `src/delta_transfer.rs` copies a folder once, then sends only new or changed files between two local paths. The first transfer copies all included files to a new or empty target and writes `<target>/.fbx-delta/manifest.json`; later plans verify the target copy against that manifest (changed, missing or extra files block the plan), compare size and SHA-256 with the source, and list new/changed files, unchanged counts and removed paths. `apply` copies only new or changed files, removes files gone from the source with now-empty folders, verifies every target checksum and saves the new manifest. Excludes reuse `archive_transfer`; Git folders, same or nested paths and non-folder targets are refused. `fbx transfer-delta <project> [--from <path>] --to <path> [--apply] [--json]` is a dry run by default. 3 new lib tests use real temporary folders. No PC-to-PC LAN transport or resume yet (T098). |

| Dec 16, 2026 | **v2.45.** Packaging, startup shortcut, safe uninstall and audit export (T133, FR-N5/FR-S5/FR-S7): new `src/packaging.rs` makes a deterministic stored portable zip from a fixed list (`fbx.exe`, `fbx-board.exe`, `README.md`, `docs/NEW-USER.md`, `docs/SPEC.md`) with no profiles, logs, tokens or board files; `fbx package startup [--remove]` adds or removes a user Startup shortcut (`.lnk` on Windows through PowerShell WScript.Shell, `.desktop` on Linux) for `panel --lan --port 8788` with no admin; `fbx package uninstall [--yes]` removes only the two program files and the Bufferx shortcut, keeps profiles, projects and fbx config data, confirms first and writes a delete audit line; `fbx audit --export` refuses `..`, secret/token names, the profiles folder, the live audit log and existing files without `--force`, and redacts token-like strings in text and JSON exports. FR-S5 and FR-N5 Built (20-minute new-PC setup not timed); FR-S7 In progress (share audit still waits on T115/T116). |
| Dec 16, 2026 | **v2.48.** Task objects (T111): new `src/tasks.rs` stores tasks in `<config_dir>/tasks.json` (override `FBX_TASKS`) with schema 1: id, project (name, path, id), account, action (start/edit/build/test/run/render), note (max 500 chars), state (created/started/cancelled), Where suggestion at create (PC, reasons, or missing needs and next actions), created_by human, started_by human with time, chosen PC, optional job id and log pointer. Creating a task resolves a discovered project by path/id/name or a new path, asks Where before any file exists, creates no folder or file and moves nothing; prompt-like JSON fields (prompt, command, submit, input, message, instructions) and CLI flags are refused with a clear message. Starting needs a human confirmation (`fbx task start --confirm-human`, `POST /api/tasks/start` with `confirm_human:true`, Work tab Start task); it only records the start and never launches Freebuff, queues work or submits prompt text. `fbx task create|list|show|start|cancel`, `GET/POST /api/tasks`, `POST /api/tasks/start|cancel`, `/api/state` `tasks` and a small Tasks card on the Work tab; FR-F3 and FR-C10 Built. 7 new lib tests plus CLI and loopback API smoke; the panel tasks card was not clicked in a browser. |
| Dec 16, 2026 | **v2.49.** Transfer verification (T099, FR-T5): new `src/transfer_verify.rs` compares included source and target files: file count with missing and extra paths, size and SHA-256 checksums, an open test on every target file plus each `.zip` archive (central directory and local headers), and for Git repositories `git fsck --full --no-dangling` plus a matching HEAD commit. The first mismatch stops verification with the stage, path and reason in the report; `fbx verify-transfer <project> [--from <path>] --to <path> [--json]` exits non-zero on mismatch. 8 new lib tests. |
| Dec 16, 2026 | **v2.50.** Router across PCs (T112): new `src/router.rs` adds `PcLoad`, `WaitingEntry`, `TransferOffer` and `RouteDecision`. Routing runs the Where hard filters (online, OS, tools, versions, GPU, RAM, free disk, policy) and adds the exact task account rule, copy capacity (running copies plus created tasks per PC against the reported copy cap) and a transfer offer when the chosen PC lacks the project copy. A full matching PC returns outcome `waiting` with full PCs and next actions; an unmatched task returns `no_match` with the missing list and guide; blocked policy accounts and missing tools are never suggested. `fbx route <project|task-id> [--account A] [--action X] [--json]`, `GET /api/route`, task create records `route_outcome`, `waiting` and `transfer_offer`, and `fbx task start` / `POST /api/tasks/start` refuse a PC that fails the route rules. FR-C9 and FR-F4 Built; 9 router unit tests. No auto-start and no prompt text. |
| Dec 16, 2026 | **v2.51.** Supported-hook registry (T123): new `src/hooks.rs` lists 7 supported Freebuff hooks, each with kind (flag/env/state/mobile_app), feature, exact value, use, source, basis (`tested-local` for the 5 Desktop flag/env/state hooks because Desktop source is closed; `documented-official` for the iOS/Android app links from the open repo README), and checked date 2026-12-16; registry validation refuses empty sources or bad dates. `fbx hooks [--json]` lists hooks and status; `fbx hooks --check [--json]` compares the app signature (path, size, mtime) and optional `FREEBUFF_VERSION` with `<config_dir>/hooks.json` (override `FBX_HOOKS_FILE`), records the first baseline, returns exit 1 and marks every hook for recheck after an app change; `--confirm` records a fresh check date for all hooks; `--disable <id> --reason TEXT` and `--enable <id>` turn off only that hook's feature. State keeps checked dates and disabled reasons; no prompt or input automation. FR-E5 Built, FR-S13 In progress; 7 new lib tests. Real Freebuff app update not tested. |
| Dec 16, 2026 | **v2.52.** Kept source, rollback and protected transfer list (T100, FR-T6/FR-T8/FR-T10): new `src/transfer_source.rs` stores verified transfer source records (`<config_dir>/transfer-sources.json`, override `FBX_TRANSFER_SOURCE_FILE`) with the included file manifest and SHA-256 checksums, keeps the source by default, and refuses to record unverified transfers. Plain move/copy wording explains what happens to the source; `mode_plain`, `source_kept`, `source_kept_note`, `protected_excludes` and `excluded_protected` are added to the transfer plan and card. `fbx transfer-source keep|list|explain|delete-source|rollback` and `GET/POST /api/transfer-source` (token-checked) expose the flow. Deletion needs the target manifest re-checked and an explicit `--confirm-source-delete`; it removes only transferred project files and leaves profiles, logins, secrets, logs and caches on the source. Rollback is one click: it restores deleted files from the verified target, sets the source home again and marks the target archived, and refuses while locked or when any file changed. Transfer lists exclude profiles, login folders/files, secrets, tokens, logs and caches across archive, Git, delta and direct transfer; 7 new lib tests, CLI smoke on temp folders. |

| Dec 16, 2026 | **v2.46.** Join tokens and PC pairing with revoke (T110): new `src/pairing.rs` stores one-time join tokens and paired PCs with SHA-256 hashes only (`<config_dir>/pairing.json`, override `FBX_PAIRING_FILE`). `fbx pair token [--ttl SECS]`, `fbx pair [list]` and `fbx pair revoke <pc>` use `POST /api/pair/token`, `GET /api/pair`, `POST /api/pair/revoke` and `POST /api/agent/pair`; join tokens last 10 minutes, work once and are refused when expired, unknown or reused. Every agent call (register, heartbeat, poll, result, files, clipboard, profile and transfer replies) requires `X-FBX-Pair-Token`; unpaired PCs, wrong tokens and revoked PCs get 401. Pair a PC links, `Join-Bufferx.cmd`, the PowerShell and Linux one-liners and the hub installer carry a fresh join token; the agent saves its PC token in `<config_dir>/agent-pair-<id>.json` for restarts and exits on 401/403. Revoke removes the pairing, records the old token hash as revoked, requeues the PC job, removes the PC from coordinator state and the file map and drops it from the live PC list. FR-F2 Built. 4 pairing unit tests, 1 state drop unit test and loopback smoke (unpaired agent and register refused 401; paired agent appears in `/api/pcs`; revoke drops it and the agent exits; old PC token 401 revoked; reused join token 401). |

## 14. Build system: board and website

- `board/board.json` is the only task source: epics, milestones, tasks, status, focused days, owner, dependencies, "Done when".
- `tools/board.rs` (`fbx-board`) validates the board, computes columns (Ready, Doing, Blocked, Backlog, Done), totals, days remaining, buffer, calendar weeks and finish dates, then writes both views.
- Agent view: [TASKS.md](TASKS.md). Same columns, same numbers, next task on top. Start here in a new session.
- Human view: [board.html](board.html). A single-file website with the same data: columns, filters, progress, milestones, human queue. Open it in a browser.
- Rules: one task in Doing at a time; pull the top Ready task; a task is done only when its "Done when" is true and the spec status matches; update `board/board.json`, run `cargo run --release --bin fbx-board`, then `cargo run --release --bin fbx-board -- --check` to prove both views match.
- Estimates: half-day steps; one focused day = 6 hours; 25% buffer; 5 focused days per week for the headline date, with a 3-day week shown too. Re-estimate when a task changes; no fake precision.
- Command center work is epic E14 and milestone M13. The built pieces are FR-K1..FR-K11 plus FR-K15..FR-K22; the hub bootstrap is FR-H15; the remaining gates are the real two-PC LAN test (FR-K12, includes the second-PC network and clipboard check T182), an 8-hour soak (FR-K13) and the responsive/accessibility pass (FR-K14).
- Tool Hub work is epic E13 and milestone M12. Contracts come first (T144); repo visibility (T162) is ready now. Hub prep (T143) waits on T183 (hub-side agent: T045 backup, then wipe Windows + Dell recovery and install Omarchy only); T184 (Deskflow input) and T185 (energy plan) follow T183. The rest waits on the Where, transfer and phone foundations, and on the command center (E14) for the local job and file-map layer.
