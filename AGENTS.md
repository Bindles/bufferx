# AGENTS.md - working on Bufferx with more than one agent

Bufferx (`fbx`) is the control room for Freebuff work across your own accounts and PCs. Read `README.md`, `docs/SPEC.md` (start with 5.1), `docs/HANDOFF.md`, and `docs/TASKS.md` before you change code.

## Hard rules

- Official Freebuff apps only. Do not submit prompts, send synthetic input, run bots, or bypass limits. A human starts every Freebuff session and writes every prompt in the real window.
- One Freebuff account belongs to one person. Never copy `profiles/`, login data, or account folders. Never read, print, log, or commit tokens, passwords, or secret files.
- Do not change the main Freebuff app or old project folders. Do not wipe the hub disk. The hub never holds Freebuff accounts.
- Never commit `profiles/`, `target/`, `panel_token`, `panel-link.txt`, `join-link.txt`, `*.log`, `.env`, or any secret.
- Write short, simple English. Keep `docs/SPEC.md`, `README.md`, `docs/HANDOFF.md`, and the board consistent.
- `board/board.json` is the only task source. Never edit `docs/TASKS.md` or `docs/board.html` by hand; generate them with `fbx-board`.
- Do not push to the upstream Freebuff repository. Upstream work needs the separate gate in the board (T125).
- The Bufferx repository `Bindles/bufferx` is **private** until Freebuff answers in writing (T162, D19). Never change it to public or put private docs, board details, tokens or profiles on the public site. A cloud agent needs the user to grant its GitHub account access to the private repo before it can pull or push.

## One kanban for every agent

The shared board is `board/board.json`. Its generated views are `docs/TASKS.md` (agent view) and `docs/board.html` (web view). Columns:

- **Backlog**: `todo` with unfinished dependencies.
- **Ready**: `todo` whose dependencies are done.
- **Doing**: `status: "doing"` with `claimed_by` and `claimed_at`. One Doing card per agent.
- **Blocked**: `status: "blocked"` with `blocked_reason`, `claimed_by` and `claimed_at`. Keeps the owner's claim.
- **Done**: `status: "done"` with `done_at`. Cards finished under these rules keep `claimed_by`; older Done cards may have none.

### Agent names

Use one stable agent name for all your work. Allowed characters: letters, digits, dot, dash, underscore (1 to 40). Examples: `local-buffy`, `cloud-1`, `cloud-codex`. The same name goes in every claim command.

### Claim a card before you work

1. Sync main and read the board:
   ```bash
   git pull --ff-only origin main
   cargo run --release --quiet --bin fbx-board -- --check
   ```
2. Pick a **Ready** card whose `owner` is `agent`. Do not claim `owner: human` cards; those are only for the user. Do not claim `owner: both` cards alone; a pair card needs the user present. Skip cards already in Doing or Blocked by another agent.
3. Claim it:
   ```bash
   cargo run --release --quiet --bin fbx-board -- --claim T123 --agent cloud-1
   ```
   This sets `status: "doing"`, `claimed_by` and `claimed_at`, then regenerates the views. Run the same `--claim` again to resume your own Blocked card (no Doing card and dependencies done). If the command fails (not Ready, already claimed, or you already have a Doing card), pick another card.
4. Commit and push only the claim files to `main`:
   ```bash
   git add board/board.json docs/TASKS.md docs/board.html
   git commit -m "board: claim T123 (cloud-1)"
   git push origin main
   ```
   If the push is rejected, run `git pull --rebase origin main`. If T123 is still `todo` and unclaimed, claim it again and push. If another agent took it, pick another Ready card. If direct pushes to `main` are blocked, open a draft pull request with only the claim files and wait until the claim is on `main` before you start work.
5. Work in a branch named `agent/<name>/<task-id>`, for example `agent/cloud-1/T123`. Keep one card per branch and pull request.

### While you work

- Touch only the files your card needs. Do not edit another agent's claimed card or claim.
- Shared hot files: `board/board.json`, `docs/SPEC.md`, `docs/HANDOFF.md`, `src/server.rs`, `src/dashboard.html`. If your card and another Doing card both change a hot file, keep changes small, rebase on `main` often, and say so in the pull request.
- Never rebase, reset, or force-push `main`. Never overwrite another agent's claim.
- If you are blocked: `cargo run --release --quiet --bin fbx-board -- --block T123 --agent cloud-1 --reason "what is needed"`. The card keeps your claim, so no other agent takes it. A Blocked card does not use your one Doing slot; you may claim another Ready card while you wait. To resume your own Blocked card, run `--claim T123 --agent cloud-1` again when you have no Doing card and its dependencies are done. `--done` refuses a Blocked card until you resume it.
- If you stop work on a card: `cargo run --release --quiet --bin fbx-board -- --release T123 --agent cloud-1`. Only the agent that holds the claim can release it. This puts it back to `todo` with no claim.

### Finish a card

1. Make the card's **Done when** line true. Update the matching FR status in `docs/SPEC.md` when the proof exists. Update `docs/HANDOFF.md` with one short note for the change.
2. Run the checks for your change:
   ```bash
   cargo test --lib
   cargo test --bin fbx-board
   cargo check --all-targets
   cargo run --release --quiet --bin fbx-board -- --check
   ```
   Also check the inline dashboard script when `src/dashboard.html` changes:
   ```bash
   bun tools/check-dashboard.js
   bun tools/build-site.js --check
   ```
   Run focused tests for changed logic. Do not hide failures.
3. Mark it done:
   ```bash
   cargo run --release --quiet --bin fbx-board -- --done T123 --agent cloud-1
   ```
   This sets `status: "done"` and `done_at`, and keeps `claimed_by`.
4. If the board totals changed, run `bun tools/build-site.js` to refresh `site/dist/assets/index.html`. Commit the code, `docs/SPEC.md`, `docs/HANDOFF.md`, `board/board.json`, `docs/TASKS.md`, `docs/board.html`, `site/src/board-summary.json` and any `site/dist` change. Open a pull request to `main` with title `T123: <short title>`. In the body list the task id, checks run, and what you could not check. Do not mark a card done before its proof passes.
5. If you find new work, add a new card to `board/board.json` with the next free id (highest id in the board plus one; currently `T198`), a valid epic and milestone, half-day steps, an owner, dependencies, and a clear `done_when`. Run `fbx-board` to regenerate. Do not take another card's id.

### Human and pair cards

- `owner: human` cards are only for the user. Agents never claim or do them.
- `owner: both` cards are pair sessions. The cloud agent does not claim them alone. Claim them only while the user is present.
- WIP rule: one Doing card per agent. Keep at most 3 active agents at the same time unless the user says otherwise.

## Checks before every pull request

- `cargo test --lib` passes.
- `cargo test --bin fbx-board` passes.
- `cargo check --all-targets` passes.
- `cargo run --release --quiet --bin fbx-board -- --check` passes.
- `bun tools/check-dashboard.js` and `bun tools/build-site.js --check` pass (run `bun tools/build-site.js` after a board total changes).
- Changed behavior has a focused check or a note that says what you could not check.
- No secrets, tokens, profiles, `target/`, or logs are staged. Run `git status` before you commit.

## Pull request and report style

- One card per pull request. Use a short title with the task id.
- Say what changed, what you checked, and what you did not check.
- Keep claims short and factual. Do not write that something works if you did not see it work.
- Leave generated files (`docs/TASKS.md`, `docs/board.html`, `site/src/board-summary.json`, and `site/dist` when totals change) in the commit with `board/board.json`; a board change without them is not finished.

## Where things are

- `src/` - Rust CLI, agent, panel server, dashboard and join page.
- `tools/board.rs` - board validator, multi-agent claim CLI and HTML/Markdown generator.
- `board/board.json` - task source.
- `docs/SPEC.md` - product truth and requirements.
- `docs/TASKS.md` - generated agent view.
- `docs/board.html` - generated web board.
- `docs/BOARD.md` - board rules and estimates.
- `docs/HANDOFF.md` - what works now and facts not to learn twice.
- `docs/SECURITY.md` - security model and limits.
- `site/` - public product landing page source, build script output and site ID.
- `.github/workflows/ci.yml` - CI: tests, board check, dashboard JS check, site build check.

## Useful commands

```bash
cargo run --release --quiet --bin fbx-board -- --check
cargo run --release --quiet --bin fbx-board -- --claim T123 --agent cloud-1
cargo run --release --quiet --bin fbx-board -- --block T123 --agent cloud-1 --reason "waiting on answer"
cargo run --release --quiet --bin fbx-board -- --release T123
cargo run --release --quiet --bin fbx-board -- --done T123 --agent cloud-1
cargo build --release --bin fbx
./target/release/fbx.exe panel --port 8787
```
