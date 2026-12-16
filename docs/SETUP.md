# Setup today (recorded Dec 14, 2026)

This file is the one place for "what I have".
It holds PCs, emails, projects and open questions.
When something changes, edit this file first.

Read [SPEC 5.1](SPEC.md) first: Freebuff allows one free account per person, and free accounts on one device share the daily pool.
Run `fbx discover` first. It fills the PC, accounts, projects and locks from the machine. Answer only what it marks unknown.
The machine cannot know nicknames or which person owns which account. Those are the only one-time labels.

## 1. Answer only what discovery cannot

Write your answer after each line. Then this file is true.
(I will fill these in for you when you tell me.)

1. **Which PC is "Z760"?**
   You wrote: Z760 = i7-12700KF, "3gb" RAM, main PC, GPU 3050.
   This project runs on a PC named LEGIONPC (see section 2). It has an i5-11400, 15.7 GB RAM and an RTX 3050 OEM.
   Is Z760 a different PC? Or is LEGIONPC the main PC?
   Answer: ____
2. **RAM.** You wrote "3gb". 3 GB is too small for this work. Did you mean 32 GB?
   Answer: ____
3. **What is "murpyette.mamagmail.com"?** A PC name, an email, or both? Is the spelling right?
   (Guess: maybe a Gmail address? I did not change it.)
   Answer: ____
4. **Which email owns which project?** See section 4. List the email next to each project.
   Answer: ____
5. **Whose accounts are the 4 groups?** One person's, or different people's?
   Freebuff allows one free account per person. Free accounts on one device share the daily pool.
   See SPEC 5.1. This decides whether the multi-account plan can continue.
   Answer: different people: girlfriend and roommates. Two people per PC. One PC shares the free daily pool.

## 2. PCs

| Label | CPU | GPU | RAM | OS | Role | State |
|---|---|---|---|---|---|---|
| Z760 (your words) | i7-12700KF | RTX 3050 ("that's this now") | "3gb" (confirm 32 GB?) | Windows? | Main PC | In use |
| 3060 / 12400 | i5-12400 | RTX 3060 | not stated | Omarchy only (on the 500 GB disk); Windows 11 + WSL2 and dual boot retired | Tool Hub (D21 revised) | Hub-side agent handles backup, wipe of Windows + Dell recovery and Omarchy install; see docs/HUB-OMARCHY-HANDOFF.md |
| murpyette.mamagmail.com (?) | - | - | - | - | unknown | confirm |

**This PC, where the Bufferx project lives now (measured today):**

| Item | Value |
|---|---|
| Host name | LEGIONPC |
| Windows user | B1NDL |
| CPU | i5-11400 @ 2.60 GHz |
| RAM | 15.7 GB |
| GPU | NVIDIA GeForce RTX 3050 OEM |
| OS | Windows 11 Home 10.0.26300 |
| Freebuff app | `C:\Users\B1NDL\AppData\Local\Programs\@codebufffreebuff-desktop\Freebuff.exe` |
| Bufferx project folder | `C:\Users\B1NDL\.config\freebuff-desktop\local-projects\88ba1e5e-1e15-402f-8dbe-2a00c317229c` |
| Bufferx project name in Freebuff | Bufferx |

Note: the measured CPU and RAM above do not match "12700KF, 3gb".
So either Z760 is another PC, or the note has a typo. Please answer question 1.

## 3. Emails (Freebuff logins on the main PC, as you wrote them)

| # | Email | Used on | Notes |
|---|---|---|---|
| 1 | bindlez@gmail.com | main PC | |
| 2 | bindles2@gmail.com | main PC | |
| 3 | alexandradibona@gmail.com | main PC | |
| ? | murpyette.mamagmail.com | ? | unclear, see question 3 |

## 4. Projects you named

"Found today" = what Freebuff's project list on this PC shows now.

| What you called it | PC you said | Found today? | Where it lives | Account group | Notes |
|---|---|---|---|---|---|
| ironruby | main PC | Yes | `C:\Project\ironruby` (Freebuff name "iron") | `2eff3678` | Also copies "ironruby", "iron-ruby" under Freebuff `local-projects`, and one cloud copy |
| all UEFN games | main PC | Partly | `C:\Project\uefn\fortnite` (Freebuff name "fortnite-rpg") | `2eff3678` | Other Fortnite folders: fortnite-companion (`ab18ed35`), Fortnite Rapid 1v1 ZB (`ab18ed35`), fortnite-tracker (`d32fcd07`), Fortnite-book (`2eff3678`), Fortnite-Rapid1v1-e (`2eff3678`). Tell me which ones count as "all" |
| trainer-companion | main PC | No, not by that name | Closest: "fortnite-companion" (cloud copy) | `ab18ed35`? | Is "fortnite-companion" the one you meant? |
| typex | main PC | Yes | Freebuff folder `local-projects\eb227927-0bd4-4c90-a0d4-3599f55aebc9` (name "Typex") | `2eff3678` | |
| Bufferx (this launcher) | this PC | Yes | This project folder | none (unlocked today) | Folder lock cleared, see HANDOFF |

**What Freebuff already holds on this PC:** 37 folder records. 36 still carry an account id, across 4 accounts.
The 37th is Bufferx, which has no account id after today's unlock.
(Account ids are not emails. I did not read login secrets, so the email table stays as you told me.)

## 5. The 3060 / 12400 PC: projects to save, then hub role

You said it "has a few projects I need to carry over". I do not know their names yet.
Fill this table on Day 1 (see TASKS.md).

| Project | Where it lives | Saved to | Checked that it opens on main PC |
|---|---|---|---|
| | | | [ ] |
| | | | [ ] |
| | | | [ ] |

Steps: list every project, back it up or copy it to the main PC, and confirm it opens there. **The hub-side agent on the 3060 PC is handling the wipe** (user, Dec 15, 2026); the Bufferx agent on LEGIONPC must not run disk commands on that PC. Decision (D21 revised, Dec 15, 2026): **wipe Windows 11 and the Dell recovery partition, install Omarchy only; no dual boot.** The 500 GB disk, no Windows-only needs and the dedicated hub role make a single OS the simplest choice. Dell Windows licenses are usually OEM digital licenses in firmware; confirm with **Settings → System → Activation** or `slmgr /dli` (`OEM_DM`), which stays with the motherboard. A Windows USB is optional only if a later Windows reinstall is wanted.

Hardware recorded: Killer Wi-Fi 6E AX1675x 160 MHz (210NGW, Intel AX210) for daily Wi-Fi; Killer E3100G 2.5GbE for the install cable; RTX 3060; 500 GB disk. The full checklist for the hub-side agent is [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md): backup first, Secure Boot off, full-disk install, Wi-Fi/NVIDIA/`wl-clipboard`/OpenSSH checks, Deskflow for shared keyboard/mouse (Mouse Without Borders is Windows-only), and the energy plan (monitor off, power-saver, wall-meter measurement, overnight suspend/Wake-on-LAN after tests).

Windows license check on the 3060 PC: **Settings → System → Activation**; if it says linked to your Microsoft account, it is linked. `slmgr /dli` in PowerShell shows the type (`OEM_DM` = firmware digital license, usual on Dell). The license stays with the motherboard; nothing needs to be done before the wipe unless you want a Windows install USB as a fallback.

## 6. Project rules today (fill this in - it becomes the policy)

Your rule: some projects belong to one account only. Their files also live on one PC.
Other projects have the lock cleared, so any allowed account may open them.
Fill this table. Leave "Allowed accounts" empty and fbx will use the lock data.

| Project | Rule (exclusive / shared) | Allowed accounts | Files live on | Notes |
|---|---|---|---|---|
| Bufferx | shared | the accounts on this PC (lock cleared today) | this PC | the launcher |
| Typex | ? | ? | ? | |
| ironruby | ? | ? | ? | |
| fortnite-rpg (UEFN) | ? | ? | ? | |
| | | | | |

The rules and their enforcement live in SPEC.md section 5. The short form: exclusive = one account only; shared = any allowed account; a PC move never changes who may open it.
The rule is saved in the project itself (`.freebuff/fbx-policy.json`), so a copy on another PC keeps it.

## 7. Command center (built)

Run it from the Bufferx project folder:

```bash
.\target\release\fbx.exe panel
```

Open the printed link (`http://127.0.0.1:8787/?token=...`; every panel mode needs its token). The local PC is the coordinator and a worker. For the home LAN:

```bash
.\target\release\fbx.exe panel --lan --port 8788
```

`--lan` binds `0.0.0.0`, loads or creates a 48-hex token in `%APPDATA%\fbx\panel_token`, and saves the panel link and join link in `%APPDATA%\fbx\panel-link.txt` and `join-link.txt`. A non-loopback bind without `--token` loads or creates the saved token, same as loopback mode; every API call and join route checks the token. Do not reuse a password as the token; treat it like a password, because anyone who has it can queue commands on this PC.

**Move an existing Freebuff workflow:** open the **Move workflow** tab in the panel. It shows the accounts and projects found on this PC, lets you create a profile for each account, and tracks sign-in and project file scan. When it shows **Ready to retire the old workflow**, use Accounts, Work, Files and Network for daily work. Full guide: [MOVE-WORKFLOW.md](MOVE-WORKFLOW.md). In the terminal, `fbx migrate` prints the same checklist.

**Pair another PC (easiest):** open the panel link on this PC, go to **Network**, and use the **Pair a PC** card. Open the join link on the other PC and run `Join-Bufferx.cmd` (Windows) or paste the PowerShell/Linux one-liner; the join page also offers `fbx.exe` and the static Linux binary. The other PC appears as a Bufferx PC with a green online dot and clipboard ready. Keep the agent window open. See [section 8](#8-second-pc-checklist) for the firewall rule, the second-PC checklist and connection checks.

If the join card says **LAN is off**, the panel is loopback-only: stop it and restart with `fbx panel --lan --port <port>` or `Start Bufferx.cmd`. Manual agent start still works: `.\target\release\fbx.exe agent --coord http://<main-pc-ip>:8788 --token "<secret>" --tags rust,node`.

Map files on this PC with `fbx files scan` (or `fbx files scan <folder>`). The panel's Files tab searches every mapped PC. Jobs are shell/tool commands, not Freebuff prompts; a human queues each one. The local worker and each agent run one job at a time. Send-files jobs return only changed/new files; Apply writes them, Discard deletes the result.

Open the **Network** tab to see this PC, the router, other computers and phones on the same IPv4 subnet. Press **Scan network** to wake ARP and find phones (about 1 s); press **Ping** on a device for latency, TTL and hostname when available. The same view is in the terminal: `fbx net --scan` or `fbx net --ping 10.0.0.1`. Vendor and device type are best-effort guesses from the MAC prefix; many phones use a private (random) MAC and show as “Private address”, and unknown devices may also be phones. Use the **Pair a PC** card to bring another PC online first, then copy text on the panel PC and press **Send clipboard** on that online Bufferx PC; the PC card shows delivered or failed. If another PC cannot open the join link, follow the checks in [section 8](#when-the-join-link-does-not-open). Phones can be seen and pinged, not sent clipboard. Clipboard text and tokens cross the home LAN over plain HTTP, not HTTPS; use it only on your home network. On Linux, clipboard needs `wl-clipboard` (Wayland) or `xclip`/`xsel` (X11).

Config on Windows: `%APPDATA%\fbx\coordinator.json`, `filemap.json`, `filemaps\<pc>.json`, `metrics.jsonl`, `job_results\<jobId>\snapshot.json`, `panel_token`, `panel-link.txt`, `join-link.txt` (short link, rewritten every 10 minutes), `join-long-link.txt`. Keep the token and links private. The real two-PC LAN test is still open (T174), and the real second-PC network/clipboard test is T182.

**After the 3060 hub runs Omarchy (communication link):** start the host panel on the LAN: `fbx panel --lan --port 8788` (the token stays private). On the hub, open the **Pair a PC** link from the host's Network tab in the browser and run the **Omarchy hub** setup line inside the desktop terminal: `curl -fsSL 'http://10.0.0.168:8788/join/hub-install.sh?token=<panel-token>' | sh`. It installs `~/.local/bin/fbx` and a systemd user service with `--tags hub`, Wayland env and no sudo. The join page also offers a static Linux `fbx` download and a plain `curl` one-liner. The hub then appears in **Network** and **Fleet** with live CPU, RAM, disk, uptime and tool tags; it can receive clipboard text and human-confirmed jobs. For hub→host clipboard, use Deskflow or SSH. Full plan: [HUB-TOOLS.md](HUB-TOOLS.md); the handoff file has the pre-install relay steps because Freebuff agents cannot message each other directly.

## 8. Second-PC checklist

Use this on the home network only. Do not copy profiles or logins between PCs. Each person signs in on their own PC.

1. On the panel PC, double-click `Start Bufferx.cmd` (or run `fbx panel --lan --port 8788`). Keep it open. The panel must be in LAN mode, not loopback-only.
2. Open the panel link on the panel PC, then go to **Network** and open **Pair a PC**.
3. On the second PC, connect to the same home Wi-Fi or LAN. Open the **short join link** (or type the 8-digit code) from the panel PC. The short link lasts 10 minutes.
4. On the second PC, run the join step:
   - Windows: download and open `Join-Bufferx.cmd`.
   - Omarchy/Linux: run the Linux one-line command, or the **Omarchy hub** setup line for the 3060 hub.
   Keep the agent window or service open.
5. On Windows, allow inbound TCP on the panel port for `LocalSubnet` only on the panel PC (run in PowerShell as Administrator):

   ```powershell
   New-NetFirewallRule -DisplayName "Bufferx panel 8788" -Direction Inbound -Protocol TCP -LocalPort 8788 -RemoteAddress LocalSubnet -Action Allow
   ```

   Use the real panel port if you changed it.
6. Check **Network** or **Fleet**. The second PC should show a green online dot. Then try **Send clipboard** to that PC.

### When the join link does not open

Check these in order:

1. **LAN mode is on.** If the **Pair a PC** card says **LAN is off**, close the panel and start it again with `Start Bufferx.cmd` or `fbx panel --lan --port 8788`.
2. **The link is right and fresh.** Copy the link again from **Network → Pair a PC**. It must start with the panel PC's LAN address, like `http://10.0.0.168:8788/...`, not `127.0.0.1` or `localhost`. If the short link is older than 10 minutes, copy a new one or use the long link under details.
3. **Same network.** Both PCs must use the same home Wi-Fi or LAN. Guest Wi-Fi, VPNs and phone hotspots often block PC-to-PC connections. Router client isolation must be off.
4. **Firewall.** On the Windows panel PC, allow inbound TCP on the panel port for `LocalSubnet` only (command in step 5 above). Check that another firewall or security app does not block the port. From the second PC, open `http://<panel-pc-ip>:8788/hello` in a browser. It should return a short reply that includes `"app":"bufferx"`. A timeout usually points to the firewall, the wrong IP or Wi-Fi isolation.
5. **Panel works locally.** Open the panel link on the panel PC. If it opens there but not on the second PC, the problem is the network or firewall, not the panel.
6. **Agent starts and stays open.** On the second PC, check that `Join-Bufferx.cmd` (Windows) or `fbx agent` (Linux) is still running and shows no token error. On Omarchy, run the agent in the desktop terminal, not over SSH, so clipboard works. Install `wl-clipboard` for Wayland clipboard send.
7. **Still stuck?** Copy the full error from the second PC and the panel PC's LAN address (`ipconfig` on Windows). Check `panel-link.txt` and `join-link.txt` in `%APPDATA%\fbx` on the panel PC. Keep these links private.

Home LAN only. Clipboard text and tokens cross the network over plain HTTP, not HTTPS. Do not forward the panel port on your router.
