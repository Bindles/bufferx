# Wrap-up: Bufferx

Recorded Dec 17, 2026. Product version 0.2.0. This page closes the current work session.
Read it with [HANDOFF.md](HANDOFF.md) (facts and notes), [MERGE-HANDOFF.md](MERGE-HANDOFF.md) (how to merge into another project), [SPEC.md](SPEC.md) (product truth) and [TASKS.md](TASKS.md) (current board).

## 1. What Bufferx is

Bufferx (`fbx`) is a local-first control room for Freebuff work across your own accounts and PCs.

- It runs one real Freebuff desktop copy per account. Each profile has its own data folder, login and logs.
- It shows one browser panel for accounts, projects, files, jobs, paired PCs, transfers, live-copy locks and a recap.
- It is one Rust crate, `fbx`. It has no server, no database and no cloud service. All state is JSON files on each PC.
- It runs on Windows. A static Linux binary builds, but has not been run on a real Linux PC yet.
- It drives the official Freebuff apps only. A human starts every session and types every prompt. It never sends prompts, synthetic input or account automation.

## 2. What was built

| Area | What works |
|---|---|
| Profiles | Add, list, start, stop, restart, logs, remove, doctor. One folder per account. Stop kills the full process tree. |
| Locks | `unlock` clears only folder locks that the effective project policy allows. Scoped by profile account. |
| Discovery | `discover` and `projects` read Freebuff state, profiles, `.freebuff` markers and git remotes. Finds projects not yet in state. |
| Policy | Project policy file `.freebuff/fbx-policy.json` wins over the cached lock rule. Exclusive or shared allow-list. CLI and panel dialog. Start is blocked when policy denies the account. |
| Needs and tools | `needs` detects project tools and versions. `tools` scans PATH tools, CPU, RAM, disk and CUDA. `probe` checks tool versions, login state and GPU VRAM. |
| Limits | Disk floor and low-memory warning before a start. `FBX_MAX` caps copies. |
| Panel | `fbx panel` on `127.0.0.1:8787`; `--lan` binds port 8788. Simple **Home** first, then **Drive** and other tabs. Phone layout, keyboard focus and grayscale check. |
| Drive | One lane per account, 2 to 4 fit at 1040x720, the rest fold into "N more". Needs-you strip, details drawer, Start all / Stop all, PC filter, keys 1-4 and Enter. Works for local and paired PCs. |
| Command center | Local worker, remote agent, human-confirmed shell/tool jobs, file map, snapshot Apply/Discard, wait estimate, append-only metrics, live PC stats. |
| Network | LAN device scan, ping, short 8-digit join code and link, token-checked join page, Windows and Linux join paths, clipboard text and file send/fetch/relay between paired PCs. |
| Move workflow | Read-only plan to move accounts and projects into Bufferx. Create profile, sign in, scan project files, ready check. Never copies logins. |
| Transfers and copies | Transfer plan, git transfer, archive transfer (zip or 7z), direct PC-to-PC pull, speed estimate, verification, archive old copy, live copy guard, local edit with writer lock and sync-back. |
| Tasks and Where | Task objects, policy and needs rules, PC suggestion with reasons and no-match guide, waiting list across PCs. Nothing starts on its own. |
| Recap and audit | Today, last session, this week, notes, Markdown and self-contained HTML export. Append-only audit log. |
| Tool Hub | Contract page `docs/TOOLHUB.md` and partial hub snapshot code. Hub job runner, capsules and hub desk are not built. |
| Board and site | `board/board.json` is the only task source. `fbx-board` writes `docs/TASKS.md`, `docs/board.html` and `site/src/board-summary.json`. Public site `https://buffer.freebuff.site`. |
| Docs | README, SPEC v2.61, SECURITY, HANDOFF with numbered notes, MERGE-HANDOFF, SETUP, NEW-USER, MOVE-WORKFLOW, RECAP, HUB-TOOLS, TOOLHUB, LINUX, SPEED, FREEBUFF, BOARD and this wrap-up. |

Also done in the last pass: the merge handoff for another project, the public launch note at `https://bindles.github.io/bufferx.html`, and Bufferx entries in the GitHub project map and the portfolio map.

## 3. What we learned

1. **Isolation recipe.** `Freebuff.exe --user-data-dir=<profile>\userdata` with `FREEBUFF_DESKTOP_STATE_PATH=<profile>\state` and `TEMP`/`TMP`/`TMPDIR` inside the profile. Windows environment overrides do not change the app data path.
2. **State file.** The state path is a prefix. The app adds `.bak`, lock files and more.
3. **Ready signal.** Wait for `orchestrator listening on http://127.0.0.1:<port>`.
4. **Folder lock.** A folder lock comes from `accountId` or `apiHost` in the state file. `fbx unlock` removes only allowed fields and keeps a backup.
5. **Chat lock.** A cloud-bound chat can still ask for its old account. This cannot be cleared ahead of time.
6. **Process checks.** Call Windows directly. `tasklist` was slow under load and made a live profile look dead.
7. **Policy model.** The policy file lives in the project. The account map lives in the Bufferx config folder. The file wins over the cached lock.
8. **Honest use.** Freebuff Terms forbid custom clients, endpoint calls, prompt automation and bots. A human starts every session. Cross-person shares wait for a written Freebuff answer. The repo stays private for now.
9. **Account limits.** One free account per person. Free accounts on one device share the daily pool. Device checks can suspend duplicate identities. Do not build a bypass.
10. **Board.** One JSON source, computed views, one Doing card per agent, claims stay on Blocked and Done. Do not hand-edit generated views and do not copy totals into hand-written docs.
11. **Security.** Every `/api/*` call needs the token. POST calls need JSON and a same-origin `Origin`. The default loopback panel must also check these. Do not expose the panel to the internet. LAN traffic is plain HTTP.
12. **Hub plan.** The 3060 PC becomes an Omarchy-only hub for open-source tools and GPU jobs. Freebuff stays on each PC. No Freebuff accounts or tokens on the hub. A separate hub-side agent does the disk wipe and install.
13. **Small platform facts.** A multi-copy run needs separate data folders. The auto-updater runs in every copy and only checks. Linux builds from Windows with `rust-lld`. Public pages must not link the private repo or show private docs.

## 4. What is on the table

Totals and dates live on the board. This list is only what waits for a person, another PC or a later merge.

**Merge into another project**
- The target product and repo are not named yet.
- Read [MERGE-HANDOFF.md](MERGE-HANDOFF.md) first. Its section 10 lists the questions for the merge owner; section 8 is the checklist.

**Open pull request and blocked card**
- PR #45 (`agent/local-buffy/T175`) is a draft. It adds the safe, isolated soak harness `tools/soak.js` with short-run passes.
- Card T175 stays **Blocked** until the full 8-hour soak runs with 4 real signed-in, running Freebuff profiles and the user present. Its checklist is in the PR body and `docs/HANDOFF.md` note 77.
- When the soak passes: set T175 done and FR-K13 done, update HANDOFF, run the checks, commit and merge PR #45.

**Needs the user at the PC**
- Pair cards ready now: T014 (panel click-test on the real window) and T019, plus other pair cards on the board.
- Human-only cards on the board: answers, backup, decisions pass (T046), Freebuff written answer (T118), upstream ask (T122), private repo (T162), and the Omarchy hub handoff cards (T183 to T185).
- Real two-PC LAN test (T174) and second-PC network/clipboard check (T182).
- Real sign-in and real Start all on Freebuff windows. A real Linux run of `fbx`. The GPUI window button click-test.

**Open decisions and questions**
- Decisions D2, D3, D4, D5, D6, D8, D11, D15 in SPEC section 9.
- Questions Q12, Q13, Q16, Q17, Q19, Q21, Q22 in SPEC and SETUP.

**Not built yet**
- Tiles view, Where engine UI pieces, phone access beyond the local browser, and the Tool Hub build cards (capsules, hub job runner, hub desk, quota and lease, hub auth, port forward). Contracts are in `docs/TOOLHUB.md`.
- Cross-person shares are off until Freebuff answers in writing (FR-F14).

**Known issue**
- Windows CI (`test (windows-latest)`) fails on `main` before these changes. Ubuntu passes. Fix or accept it later.

## 5. How to pick up later

1. Read `README.md`, this page, then [HANDOFF.md](HANDOFF.md) and [MERGE-HANDOFF.md](MERGE-HANDOFF.md).
2. Run `git pull --ff-only origin main` and open [TASKS.md](TASKS.md) or [board.html](board.html).
3. For the merge: answer the questions in MERGE-HANDOFF section 10, then follow the checklist in section 8.
4. For more build work: claim the top Ready card with `cargo run --release --quiet --bin fbx-board -- --claim <id> --agent <name>` and follow [AGENTS.md](../AGENTS.md). Do not take `human` cards; `both` cards need the user present.
5. Before every change: `cargo test --lib`, `cargo test --bin fbx-board`, `cargo check --all-targets`, `cargo run --release --quiet --bin fbx-board -- --check`, `bun tools/check-dashboard.js` and `bun tools/build-site.js --check`.

Generated with Codebuff
Co-Authored-By: Codebuff <noreply@codebuff.com>
