# Recap and work journal

Bufferx keeps a local record of what you did: today, last session and this week.
You can read it in the panel, print it in the terminal, or share it as one file.
Sharing is opt-in. Bufferx never uploads anything by itself.

## What appears automatically

Bufferx reads its own local activity log and adds entries to the recap:

- **Profile sessions:** when a profile starts, becomes ready, stops, or fails to start.
  A stopped session shows how long it ran.
- **Jobs:** when a human-confirmed job finishes or fails.
  The recap shows the job title, duration and PC name, not the full command output.
- **Profiles you add:** a short "Added profile" line.
- **Live time:** a profile that is running now adds its live time, split by day.
- **Journal notes:** things you add yourself with the note form or the CLI.

Bufferx does not record Freebuff prompts, file bodies, passwords or tokens.
Activity is only tracked from the time Bufferx starts recording it on this PC.

## What "today" and "last session" mean

- **Today** is the current local day on this PC. It includes stopped sessions, live time, jobs and notes.
  A session that crosses midnight is split by day; it counts as one session on its start day.
- **Last session** is the most recent earlier day with activity.
  If there is no earlier activity, the panel says "No earlier session recorded yet."
- **This week** is the last 7 local days, including today.
  It shows focus time, sessions, active days, jobs, notes and the top profile.

Each day in the timeline is newest first. Times use local time on this PC. You can see sessions, jobs, failures, notes and live work.

## In the panel

Open the **Recap** tab in the Bufferx panel.

- The top cards show **Today**, **Last session** and **This week**.
- The **Add a note** box records what you did.
  A tag is optional (for example `hub`, `ship` or `fix`).
- **Copy recap** copies the Markdown summary to your clipboard.
- **Download Markdown** saves a `.md` file.
- **Download HTML** saves one self-contained share page.
- The timeline below lists recent active days and their entries.

The Recap tab loads when you open it and when you press Refresh now.
Add a note and the timeline updates right away.

## In the terminal

```bash
fbx recap
fbx recap --json
fbx recap --md recap.md
fbx recap --md -
fbx recap --html bufferx-recap.html
fbx recap --html -
fbx recap --note "Set up the Omarchy hub agent" --tag hub
```

- `fbx recap` prints Today, Last session, This week and recent days.
- `--json` prints the raw recap data for scripts.
- `--md FILE` writes Markdown. Use `-` to print Markdown to the terminal.
- `--html FILE` writes one self-contained HTML share page. Use `-` to print it.
- `--note TEXT` saves a journal note. `--tag TAG` adds an optional tag.
  Notes can be up to 500 characters. Tags use letters, digits, `_` and `-`, up to 24 characters.
- `fbx recap` does not change activity data except when you use `--note`.

## Share it or push it to your website

Nothing is uploaded automatically. To share:

1. Open the **Recap** tab and press **Download HTML**, or run `fbx recap --html FILE`.
2. The saved file is one complete HTML page with its styles inline.
   It has no scripts and no external files.
3. Upload that file to your website's static folder or any web host.
   You can also send the file to someone, or copy the Markdown with **Copy recap**.
4. If you put it on a public website, anyone with the file link can read it.
   Remove private notes before you publish.

The exported page includes the Today and Last session timelines and a recent-days table.
It does not include the panel token or local file paths.

## API

Every `/api/*` call needs the panel token in the `X-FBX-Token` header, like the rest of Bufferx.

- `GET /api/recap`
  Returns `{ok, generated, date, today, last_session, week, days, totals}`.
  `last_session` is `null` when there is no earlier active day.
- `POST /api/recap/note` with `{text, tag}` (tag optional)
  Saves a note and returns `{ok, note, message}`.
- `GET /api/recap/export?format=md` or `?format=html`
  Returns `{ok, format, filename, content}`.
  The panel uses this endpoint for Copy recap and the two download buttons.

## Local files

On Windows: `%APPDATA%\fbx\`

- `metrics.jsonl` — profile and job activity.
- `coordinator.json` — PCs and job history.
- `journal.jsonl` — your notes.

On Linux: `~/.config/fbx/` with the same file names.

The journal and metrics stay on this PC. The metrics log rotates to keep its size small,
so very old activity can drop out of the recap.

## Limits

- Recap covers Bufferx activity and notes only. It does not read your Freebuff chat history.
- Notes are limited to 500 characters and tags to 24 characters.
- A day with no entries is not shown in the timeline, except today.
- Sharing creates a static file. Bufferx does not manage a web host, domain or login for it.
- One account = one profile; jobs are shell/tool commands, not Freebuff prompts.
