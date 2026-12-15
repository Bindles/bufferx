# Bufferx board: Kanban and website

One task source, two views, one set of numbers:
- Source: `board/board.json` (the only file to edit for task changes).
- Agent view: [TASKS.md](TASKS.md). Plain Markdown for a new session or a coding agent.
- Human view: [board.html](board.html). A single-file website. Open it in any browser; no server, no network.
- Generator: `tools/board.rs`, built as `fbx-board`.

```bash
cargo run --release --bin fbx-board            # validate, write TASKS.md and board.html
cargo run --release --bin fbx-board -- --check # prove both views match the JSON
cargo test --bin fbx-board                     # date, size and column tests
```

If `--check` fails, the JSON changed and the views are stale. Run the generator again. Never edit `TASKS.md` or `board.html` by hand.

## Columns

| Column | How a card gets there |
|---|---|
| Backlog | `status: "todo"` and at least one dependency is not done |
| Ready | `status: "todo"` and every dependency is done |
| Doing | `status: "doing"` with `claimed_by` and `claimed_at` (WIP limit: 1 card per agent) |
| Blocked | `status: "blocked"` with `blocked_reason`; keeps `claimed_by` so no other agent takes it |
| Done | `status: "done"`. Only when the "Done when" line is true and the spec status matches |

Ready, Backlog and Done are computed. You only set `status` to `todo`, `doing`, `blocked` or `done`.

## Card fields

| Field | Meaning |
|---|---|
| `id` | Stable id, `T001` and up (currently up to T196). Never reuse an id |
| `title` | Short action in plain words |
| `epic` | `E0` to `E14`, the area of work |
| `ms` | `M0` to `M13`, the milestone |
| `req` | Requirement ids from SPEC.md, or `prep` / a question id |
| `status` | `todo`, `doing`, `blocked`, `done` |
| `days` | Focused days. One focused day = 6 hours. Use half-day steps |
| `owner` | `agent` (do alone), `human` (only the user), `both` (pair session: agent drives, user present) |
| `deps` | Task ids that must be done first. Unknown ids and cycles fail validation |
| `done_when` | The proof. A task without this line is refused |
| `optional` | `true` for scope outside the required total (for example Linux agent, local-edit mode, Linux Tiles view) |
| `claimed_by` | Agent name that holds the card (1-40 letters, digits, dot, dash or underscore). Empty on `todo`; kept on `blocked` and `done` |
| `claimed_at` | Claim date `YYYY-MM-DD`; needed while `doing` or `blocked` |
| `blocked_reason` | What the card waits on; needed while `blocked` |
| `done_at` | Finish date `YYYY-MM-DD`; only on `done` |

Size is computed from `days`: S up to 0.5, M up to 1.5, L up to 3, XL above 3.

## Multi-agent workflow

Every agent reads [AGENTS.md](../AGENTS.md) before it starts. One unified kanban serves every agent: local and cloud.

1. Read [SPEC.md](SPEC.md) section 5.1 first. If a task conflicts with the honest-use rules, stop and update the spec.
2. Run `git pull --ff-only origin main` and open [TASKS.md](TASKS.md). Pick a **Ready** card whose owner is `agent`. A `both` card needs the user present. Never take a `human` card.
3. Claim it with a stable agent name:
   ```bash
   cargo run --release --quiet --bin fbx-board -- --claim T123 --agent cloud-1
   ```
   This sets `doing`, `claimed_by` and `claimed_at`, then regenerates the views. WIP limit is 1 Doing card per agent. Run the same `--claim` again to resume your own Blocked card (no Doing card and dependencies done). If it fails, pick another Ready card; never edit another agent's claim.
4. Commit `board/board.json`, `docs/TASKS.md`, `docs/board.html` and `site/src/board-summary.json` as a small claim commit on `main`, then work in branch `agent/<name>/<task-id>`.
5. Do only your card. Check its **Done when** line. Update the matching FR status in `docs/SPEC.md` when the work proves it.
6. If blocked: `--block T123 --agent cloud-1 --reason "what is needed"`. The claim stays, and you may claim another Ready card while blocked. If you stop: `--release T123 --agent cloud-1`; only the claim owner can release. `--done` refuses a Blocked card until you resume it with `--claim`.
7. Finish with `--done T123 --agent cloud-1` (sets `done` and `done_at`, keeps `claimed_by`), then run the generator and `--check`. If board totals changed, run `bun tools/build-site.js` too. Commit the JSON, SPEC.md, TASKS.md, board.html, `site/src/board-summary.json` and any `site/dist` change together. A board change without the regenerated views is not finished. Open one pull request per card.
8. If a task is blocked by another task, keep it `todo` and add the dependency; it falls to Backlog by itself.

Full rules, hot-file notes, check list and pull request style: [AGENTS.md](../AGENTS.md).

## Estimates

- One focused day = 6 hours of real work. A half day is 3 hours.
- Estimate = ideal focused days, no meetings, no interruptions. Half-day steps only.
- Buffer = 25% for misses, setup, updates and surprises.
- Headline calendar = buffered days divided by 5 focused days per week (Mon-Fri). If that starts on 2026-12-15, the board shows the finish date.
- Second line = 3 focused days per week, for a realistic side schedule next to a job.
- Optional tasks are shown in amber and are not counted in the required total or dates.
- Re-estimate when scope changes. The numbers are planning tools, not promises.

How the totals are computed:
- Required progress = done days / (done days + remaining required days).
- Remaining = sum of `days` for all non-done, non-optional tasks.
- Buffered days = remaining x 1.25.
- Weeks = buffered days / 5 (or / 3). Finish date = start date + round(weeks x 7) calendar days.
- Milestone and epic progress use required days only. Optional days show next to them.

## Live numbers

Do not copy totals into hand-written docs; they go stale. The generator prints them, the top of [TASKS.md](TASKS.md) shows them, and the stats on [board.html](board.html) show them. Run `cargo run --release --bin fbx-board` for the current numbers: required tasks done, focused days left, buffer, weeks, finish dates, optional scope and the next card.

Gates: T046 (open decisions) must finish before T077, T086 and T102; T118 (written Freebuff answer) must finish before T115, so the share work waits for the answer; T142 (repo survey) must finish before T125; T144 (Tool Hub contracts) must finish before any Tool Hub build task; T154 (hub desk) waits on T094 (live-copy lock) and T155 (shared GPU lease); T162 (repo private) keeps the repo private, so do not make it public or push upstream until Freebuff answers in writing. Command center: T174 (real two-PC LAN test), T175 (soak), T176 (responsive), T177 (security review) and T182 (second-PC network/clipboard check) are the remaining gates after the built pieces T163-T173 and T179-T181. Hub Omarchy: T183 (hub-side agent: backup, wipe Windows + Dell recovery, install Omarchy only), T184 (Deskflow input sharing) and T185 (energy plan) gate the Omarchy hub; T143, T145, T146, T154, T161 and T182 now depend on T183.

## Website (human view)

`docs/board.html` is generated and self-contained. Open it by double-clicking, or from the repo root:

```bash
start docs/board.html        # Windows
```

What it shows:
- Stats: required tasks done, work left in days and hours, buffered days, weeks and finish dates at 5 and 3 days per week, optional scope.
- Estimated remaining panel with a progress bar and assumptions.
- Pull-next card: the top Ready task, its "Done when" line, requirements, milestone, owner and size.
- Milestone cards with progress bars and left days.
- Kanban board: Backlog, Ready, Doing, Blocked, Done. Cards show id, title, tags, requirements, dependencies, owner, size, days, and "Done when".
- Filters: text search, milestone, epic, owner, agent, hide done, hide optional. Cards show claims and blocked reasons. Reset clears them.
- Needs you: human-only cards, plus the count of open pair sessions.
- Epics: progress bars with left days.

The website and TASKS.md embed the same computed view model from the generator. They cannot disagree after a successful generation and `--check`.

## Agent view (Markdown)

`docs/TASKS.md` starts with:
- Now: next task, progress, days left, buffer, weeks, finish dates, optional scope.
- How to use this board: the multi-agent steps (same rules as AGENTS.md).
- Needs you: human-only cards.
- Milestones and epics tables.
- Columns in workflow order: Ready, Doing, Blocked, Backlog, Done. Each card has size, days, owner, milestone, epic, requirements, dependencies and "Done when".

## Example change

```json
{"id":"T014","title":"Panel click-test on the real window","epic":"E2","ms":"M2","req":"FR-P13, FR-P5","status":"doing","days":0.5,"owner":"both","deps":["T011"],"done_when":"Every action clicked once with the expected result; findings fixed","claimed_by":"local-buffy","claimed_at":"2026-12-15"}
```

Move work with the CLI: `--claim`, `--block`, `--release` and `--done`. If you edit `board/board.json` by hand, keep the fields valid (`doing` needs `claimed_by` and `claimed_at`; `blocked` needs the claim and `blocked_reason`; `done` needs `done_at`), then run the generator. To add a task, copy a line, use the highest id plus one, choose an epic and milestone, add the dependencies, and write the proof line.

## Why this exists

- One board, two readers: a person wants a clear site; an agent wants exact Markdown with ids and proofs. Both come from one JSON, so they never drift.
- Numbers are visible: work size, remaining days, buffer, finish dates, human queue and next card in one place.
- No hidden work: every open requirement in SPEC.md maps to at least one task; built requirements point to the task that proved them; every task names its requirement.
