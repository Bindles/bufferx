# Move your workflow into Bufferx

This guide moves your Freebuff work from the old workflow into Bufferx.
Use it on the main PC (LEGIONPC).
The 3060 hub has a separate handoff: [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md).

Goal: run your day from Bufferx.
Start and stop accounts from the panel.
Queue tool jobs.
Search mapped files.
Send clipboard to another Bufferx PC.
When the **Move workflow** checklist is green, stop using the old workflow.

## What moves and what stays

- Bufferx reads what Freebuff already has on this PC: account ids, project folders, project rules and profile state.
  It does not read passwords or login tokens.
- A Bufferx profile is a separate Freebuff data folder with its own login.
  Bufferx cannot copy a login.
  Sign in once in each new profile in the real Freebuff window.
- Bufferx does not delete project files and does not change the main Freebuff app.
  The old workflow keeps working until you stop using it.
- One Freebuff account = one profile.
  Accounts belong to different people.
  Each person uses their own account.
  Never copy `profiles\` between PCs.

## The 6 steps

### 1. Open the panel

Run this from the Bufferx folder on LEGIONPC:

```powershell
.\target\release\fbx.exe panel --lan --port 8788
```

Open the saved panel link in PowerShell:

```powershell
Start-Process (Get-Content "$env:APPDATA\fbx\panel-link.txt")
```

If the panel shows the **Token needed** gate, open the full link saved in `%APPDATA%\fbx\panel-link.txt` (it includes the token), or paste the token from `%APPDATA%\fbx\panel_token`.
Keep the token and links private.
Anyone with the token can queue commands on this PC.

### 2. Find accounts and create profiles

Open the **Move workflow** tab in the panel.
Bufferx lists the accounts found in the Freebuff state on this PC.
Each account shows its short id and its project names.

For each account:

1. Review the suggested profile name (`acct1`, `acct2`, ...) and label (`Account 1`, `Account 2`, ...).
2. Change the name or label if you want.
3. Add an email or person for your notes (optional).
4. Press **Create profile**.

The account card then shows **Profile acctN created · sign in below** instead of the form.
That stops you from creating a second profile for the same account by mistake.

Repeat for every account you want to run in Bufferx.
If you already made a profile for an account, skip this and sign in with that account in step 3.
After sign-in, the profile links to the account automatically.
You can also add an account by hand with **Add account** in the **Accounts** tab.

### 3. Sign in once in each profile

Look at **2 · Sign in once in each profile** in the Move workflow tab.
Press **Sign in / Start** on a profile.
A real Freebuff window opens with a fresh login.
Type the account login only in that real window.
Bufferx never sees or stores your password.

Repeat for each profile.
When a profile is signed in, its card shows **Signed in**.
You can also start, stop, restart, open the folder or edit a profile in the **Accounts** tab.

### 4. Scan project files

Look at **3 · Map project files** in the Move workflow tab.
Press **Scan project files**.
Bufferx scans the project folders found on this PC and builds the file map.

The **Files** tab can then search those files.
The **Work** tab can use a mapped project folder for jobs.
If the file map reaches its 10,000-file cap, folders cut off by the cap are marked **cut off by file-map cap** in the tab and in **Notes**.
Their folder names are in the map, but Files search may miss files in them.
To scan again later, use the **Scan** button in the Files tab or run `fbx files scan`.

### 5. Pair the 3060 or another PC (optional)

A single PC works without this step.
For clipboard and remote jobs, open the **Network** tab and use the **Pair a PC** card.

1. Copy or open the join link on the other PC.
2. On Windows, download and open `Join-Bufferx.cmd`.
   On Omarchy/Linux, use the Linux one-liner or download `fbx-linux`.
3. Keep the agent window open.
4. When the other PC shows a green online dot, copy text on the panel PC and press **Send clipboard** on that PC's card in this panel.

If the join link does not open on the other PC, allow inbound TCP on the panel port for `LocalSubnet` in Windows Firewall.
Both PCs must be on the same Wi-Fi or LAN.
Clipboard text and the token cross the home LAN over plain HTTP, not HTTPS.
Use LAN mode only on your home network.
The 3060 hub setup and Omarchy install are in [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md).

### 6. Run your day from Bufferx and retire the old workflow

Use the panel for daily work:

- **Accounts:** **Start all**, **Stop all**, and per-profile Start, Stop, Restart, Open folder and Edit.
  **Start all** stops at the copy cap and reports any profile that failed.
- **Work:** queue human-confirmed shell/tool jobs on a free PC.
  Jobs are tool commands, not Freebuff prompts.
- **Files:** search mapped files across PCs.
- **Network:** pair a PC, scan the LAN, ping a device and send clipboard.

When the Move workflow tab shows **Ready to retire the old workflow**, stop using the old workflow.
All required steps are green at that point.
Keep the old Freebuff app installed as a fallback.

## What the checklist means

| Step | Required | Done when |
|---|---|---|
| `profiles` | Yes | Every account found has a profile (linked to a signed-in profile or created from its account row); if no accounts were found, at least one profile exists |
| `signin` | Yes | Each Freebuff account found is linked to a signed-in profile inside its own real Freebuff window |
| `files` | Yes | Every project folder found on disk is in the file map (or at least one file is mapped when no projects exist); folders cut off by the file-map cap are flagged |
| `pair` | No | Another Bufferx PC is online (only needed for clipboard or remote jobs) |

The panel shows progress and the counts of accounts, profiles, projects and mapped files.
When all required steps are done, the progress list is green and the tab shows **Ready to retire the old workflow**.

## If something goes wrong

- **Old workflow is still safe.**
  Bufferx does not change the main Freebuff app or project files.
  Keep using the old workflow until the checklist is green.
  To roll back, open and use the old Freebuff app as before.
- **Start fails or Freebuff is not found.**
  Run `fbx doctor` and check the app path.
  Set `FREEBUFF_EXE` to the full path of `Freebuff.exe` if needed.
  See [NEW-USER.md](NEW-USER.md#if-something-fails).
- **Folder lock error.**
  Use Restart on the profile, or run `fbx unlock main` for the main app.
  See [SPEC.md](SPEC.md) section 4.
- **Signed in with the wrong account in a profile.**
  Stop that profile and start it again with the correct login.
  Edit the label, email and person in the profile card after sign-in.
- **Join link does not open on the other PC.**
  Check that the panel runs with `--lan` and that Windows Firewall allows inbound TCP 8788 from `LocalSubnet`.
  Check that both PCs are on the same Wi-Fi.
  See [SETUP.md](SETUP.md#when-the-join-link-does-not-open).
- **Profile runs out of memory or the copy cap is reached.**
  Stop one profile, or raise the cap with `FBX_MAX`.
  Four copies is the default cap.

## Rules that still apply

- One Freebuff account = one profile.
  Accounts belong to different people.
  Use each account only with its owner's permission.
- Bufferx drives the official Freebuff apps only.
  Every session and prompt is started by a human.
  Bufferx never submits prompts, pools accounts or bypasses a limit.
- Work jobs are shell/tool commands.
  Queue only commands you trust.
  A human starts every job.
- Keep the LAN token and link files private.
  Use LAN mode only on your home network, because HTTP is not encrypted.
- Never copy `profiles\` between PCs.
  It holds login tokens.

## Terminal check

The CLI reads the same plan and prints the checklist:

```bash
.\target\release\fbx.exe migrate
.\target\release\fbx.exe migrate --json
```

`fbx migrate` does not change anything.
It prints the accounts, profiles, project counts, mapped files and steps.
`--json` prints the raw data for scripts.
