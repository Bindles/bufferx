# New user setup: Bufferx on a Windows PC

For another person, or for you on a new PC. Goal: two people, each with one Freebuff account, running on one PC. One free account per person; see [SPEC 5.1](SPEC.md).
Plan for 20 minutes the first time. No admin rights are needed for Freebuff itself.
**Fastest way, no terminal:** open the Bufferx folder and double-click `Start Bufferx.cmd` (or `fbx.exe` in an unzipped Bufferx folder). Your browser opens the simple **Home** screen. Press **Add account**, then **Sign in / Start**, and sign in in the real Freebuff window.

On Linux (Omarchy), use [LINUX.md](LINUX.md).

## Checklist

- [ ] 1. Freebuff desktop is installed and you signed in once.
- [ ] 2. You have the Bufferx folder (no `profiles\`, no `target\` needed).
- [ ] 3. You have the release binaries (portable zip) or Rust and a C++ linker are installed (steps 3-4).
- [ ] 4. `fbx doctor` shows the app path and the profiles path; `fbx discover` shows the projects and accounts.
- [ ] 5. You added a profile and started it.
- [ ] 6. You logged in with the second account in its own window.
- [ ] 7. `fbx ls` shows it running; `fbx stop` closes it.

## Steps

**1. Install Freebuff desktop**
Install it and open it once. Sign in with your main account.
Default app path: `%LOCALAPPDATA%\Programs\@codebufffreebuff-desktop\Freebuff.exe`.
If your path is different, set `FREEBUFF_EXE` to the full path of `Freebuff.exe` before you run `fbx`.

**2. Get the Bufferx folder**
Copy the project folder from the main PC. Skip `profiles\` (it holds logins) and `target\` (build output).
Put it in a simple place, for example `C:\Tools\fbx`.

**Portable zip (no Rust build on the new PC):** on the PC that has the release build, run `fbx package zip --out bufferx-portable.zip`. It holds `fbx.exe`, `fbx-board.exe`, `README.md`, `docs/NEW-USER.md` and `docs/SPEC.md` only. Copy the zip to the new PC, unzip it to `C:\Tools\fbx`, run `.\fbx.exe doctor`, and skip steps 3 and 4.

**3. Install Rust and a linker**
Rust alone is not enough on Windows. The build also needs a C++ linker.
Use the way that matches this PC:

- **Way A (tested on the main PC): WinLibs MinGW from winget.**
  `winget install BrechtSanders.WinLibs.POSIX.UCRT`
  Then add this folder to your PATH (replace the version part with yours):
  `%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_*\mingw64\bin`
  Then: `rustup toolchain install stable-x86_64-pc-windows-gnu` and `rustup default stable-x86_64-pc-windows-gnu`.
  (MSYS2 also works: install `mingw-w64-ucrt-x86_64-gcc` and add `C:\msys64\ucrt64\bin` to PATH.)
- **Way B (common): Visual Studio Build Tools.**
  Install "Visual Studio Build Tools 2022" and tick "Desktop development with C++".
  Then: `rustup default stable-msvc`.

If you have no Rust yet, install it first from https://rustup.rs (or `winget install Rustlang.Rustup`).
Close and open a new terminal after each install.

**4. Build**
In the Bufferx folder:
```
cargo build --release
.\target\release\fbx.exe doctor
```
If the build says `linker link.exe not found`, repeat step 3.
Optional: add `<folder>\target\release` to your PATH. Then you can type `fbx` instead of the long path.
This guide uses the long path so it works without a PATH change.

**5. Add and start an account**
You can do this in the panel: double-click `Start Bufferx.cmd` (or `fbx.exe` in an unzipped Bufferx folder), press **Add account**, then **Sign in / Start**. The terminal way is:
```
.\target\release\fbx.exe add work --label "work email"
.\target\release\fbx.exe start work
```
The first start takes 10 to 30 seconds. A new Freebuff window opens with a fresh login.
Sign in with the email you want for this profile. This window does not touch your main account.

**6. See state and stop**
```
.\target\release\fbx.exe ls
.\target\release\fbx.exe stop work
```
`stop` closes the window first, then kills the copy and its child processes.

**7. Clear a folder lock if Freebuff asks for another account**
Profile: `.\target\release\fbx.exe restart work`
Main app: `.\target\release\fbx.exe unlock main` (this folder) or `--all` (every folder).
Read [SPEC.md](SPEC.md) section 4 for why this is needed.

## Command center (optional, built)

For a visual panel instead of the CLI:

```
.\target\release\fbx.exe panel
```

Open the printed link. Add accounts, start and stop them, queue a tool command, scan files and see metrics. The **Recap** tab shows what got done today, last session and this week; add a note or download a Markdown/HTML share page. The panel listens on this PC only by default. For another PC on the home LAN, start it with `fbx panel --lan --port 8788`: it saves the token and links under `%APPDATA%\fbx`. Open the **Network** tab, copy the **Pair a PC** link, open that link on the other PC, and run `Join-Bufferx.cmd`, the PowerShell one-liner, or the Linux one. On the Omarchy hub, use the **Omarchy hub** setup line on that page; it installs a systemd user service and sends live stats. Allow inbound TCP on port 8788 for `LocalSubnet` in Windows Firewall if the link does not open. Jobs are tool commands, not Freebuff prompts; a human queues each one.

The **Network** tab shows the PCs and phones on your local network with a simple scan and Ping button. After another PC joins and shows online, copy text on the panel PC, then press **Send clipboard** on that PC to pass it over. In the terminal, `fbx net --scan` gives the same device list.

**Existing Freebuff user? Move your workflow.** Open the **Move workflow** tab in the panel. It reads the accounts and projects already on this PC. Create a profile for each account, sign in once in each real Freebuff window, and press **Scan project files**. Use **Accounts** (Start all, Stop all), **Work**, **Files** and **Network** for your day. When the tab shows **Ready to retire the old workflow**, stop using the old workflow. Full guide: [MOVE-WORKFLOW.md](MOVE-WORKFLOW.md). In the terminal, `fbx migrate` prints the same checklist. For the daily record, open **Recap** or run `fbx recap`; see [RECAP.md](RECAP.md).

## Daily commands

`target\release` added to PATH? Then use `fbx`. If not, use `.\target\release\fbx.exe`.

| I want to... | Command |
|---|---|
| See all accounts | `fbx ls` |
| Start one account | `fbx start work` |
| Stop one account | `fbx stop work` |
| Restart (also clears folder locks) | `fbx restart work` |
| See the last log lines | `fbx logs work -n 50` |
| Remove a stopped account | `fbx rm work` |
| Clear a folder lock in a profile | `fbx unlock work` |
| Clear the folder lock in the main app (this folder) | `fbx unlock main` |
| Clear every folder lock in the main app | `fbx unlock main --all` |
| Check paths and limits | `fbx doctor` |

## If something fails

| Symptom | Fix |
|---|---|
| "This folder belongs to a different account or environment" | In a profile: `fbx restart <name>`. In the main app: `fbx unlock main` (or `--all`), then try again |
| "Freebuff.exe not found" | Set `FREEBUFF_EXE` to the full path of `Freebuff.exe` |
| "already N copies running (cap 4). stop one or use --force." | Stop one with `fbx stop <name>`, or raise the limit with `FBX_MAX` |
| Copy starts but never says ready | `fbx logs <name> -n 50`, or raise `FBX_TIMEOUT` (seconds) |
| Copy is running but `ls` says stopped | Run `fbx stop <name>`; it finds copies by their data folder |
| Want a fresh start for a profile | `fbx stop work`, then `fbx rm work`, then `fbx add work` again |

## Rules

- One account = one profile.
- Never copy or share `profiles\`. It holds login tokens.
- Each running copy uses about 1 GB of RAM. 4 copies is the default cap.
- `fbx` writes a `.fbx-backup` file before it changes any Freebuff state.
- Use only accounts you own.
