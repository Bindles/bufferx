# Hub handoff: 3060 PC → Omarchy only (Dec 15, 2026)

This file is the handoff between the Bufferx agent on LEGIONPC and the agent on the 3060 hub PC.
The hub-side agent handles the backup, wipe and Omarchy install. The Bufferx agent on LEGIONPC does not touch that disk.

> **Status (Dec 15, 2026):** the user reports that Windows 11 and the Dell recovery partition are wiped and **Omarchy only is installed** on the 3060 hub. The backup, wipe and install phase is done per the user. The verification report below (`lsblk -f`, `nvidia-smi`, network, `fbx` link, clipboard, Deskflow, idle watts) is still the next evidence to collect.

## First 10 minutes after Omarchy boots

The hub is now Omarchy only (per user, Dec 15, 2026).
For the tool install plan and next Tool Hub steps, see [HUB-TOOLS.md](HUB-TOOLS.md).

1. On LEGIONPC, start the panel for the home LAN: `.\target\release\fbx.exe panel --lan --port 8788`, then open the **Network** tab.
2. On the hub, inside the Omarchy **desktop terminal** (not SSH), run the **Omarchy hub setup** line from the **Pair a PC** page. With a placeholder token it looks like this:
   ```bash
   curl -fsSL 'http://10.0.0.168:8788/join/hub-install.sh?token=<panel-token>' | sh
   ```
   Use the real token from the Pair a PC link only on the hub, and never commit it.
   The script installs `~/.local/bin/fbx` and starts `fbx-agent.service` as user service `hub3060`, name `Hub 3060`, with `--tags hub` (no sudo).
3. Check the service on the hub:
   ```bash
   systemctl --user status fbx-agent --no-pager
   journalctl --user -u fbx-agent -n 50 --no-pager
   ```
4. In the panel **Network**, the hub appears with a green dot. Open **Fleet** to see live CPU, RAM, disk, uptime and tool tags. Press **Send clipboard** on the hub card and check for **Clipboard delivered**. Queue a small command such as `uname -a` in **Work** with target `hub3060`.
5. Record the checks in the report below: `lsblk -f` (Linux partitions only), `nvidia-smi`, `ip -4 addr show`, `command -v wl-copy`, and any errors.

## Decision (D21 revised, Dec 15, 2026)

- The 3060 PC (i5-12400, RTX 3060, 500 GB disk) is the Tool Hub.
- **Wipe Windows 11 and the Dell recovery partition. Install Omarchy on the whole disk. No dual boot.**
- Why: Windows is not needed on this PC; the hub is dedicated; 500 GB is small enough that Windows plus a second OS wastes space; a single OS removes the boot menu, BitLocker shrink and Windows update risk. Dell Windows licenses are usually OEM digital licenses in firmware (confirm before wiping: Settings → System → Activation, or `slmgr /dli` showing `OEM_DM`); in that case wiping does not lose the PC's right to a later same-edition Windows reinstall.
- **Hub-side agent owns the wipe and install.** Do not wipe until the backup is confirmed.

## Hardware facts (measured Dec 15, 2026)

| Item | Value | Linux note |
|---|---|---|
| Wi-Fi | Killer Wi-Fi 6E AX1675x 160 MHz (210NGW) | Intel AX210 chipset; expected to work with `iwlwifi` + `linux-firmware` in Omarchy. Verify after boot. This is the daily connection. |
| Ethernet | Killer E3100G 2.5 Gigabit | Realtek RTL8125 class; expected to work with `r8169`. Use this cable for the install; move or borrow one for about an hour. |
| GPU | NVIDIA RTX 3060 | Check `nvidia-smi` after install; install the NVIDIA driver if the installer did not. |
| Disk | 500 GB | Full-disk install; all partitions go, including the Dell recovery partition. |
| Input | Shared from the Z760 12700KF host | **Mouse Without Borders is Windows-only and will not work on Omarchy.** Use Deskflow (Windows host + Linux/Wayland client), or a USB keyboard/mouse during setup. |

## Disk encryption choice

Omarchy encrypts the disk with LUKS by default and asks for the password at every boot.
The hub has no dedicated keyboard (its keyboard is shared over the network, which is not running at the boot prompt).
For this always-on home-LAN hub, **skip LUKS at the formatting prompt (Ctrl+C when the installer offers encryption)**, or keep a cheap USB keyboard plugged into the hub and use LUKS. If encryption is required without a keyboard, set up TPM auto-unlock and test a reboot (more setup; do not assume it works).
Without LUKS, a power cut still stops at the Omarchy login screen. Skipping LUKS alone does not make the hub unattended. For unattended return after a power cut: set BIOS "Restore on AC Power Loss" to Power On, enable desktop autologin (Omarchy login manager), start `fbx agent` inside the desktop session so Wayland clipboard works, and test a full reboot. Without autologin, the hub waits at the login screen until someone signs in or connects by SSH.

## Communication between the two agents

Freebuff agents cannot message each other directly. Use these two channels:

There is no shared folder, git remote or agent-to-agent chat configured, so **the user is the relay** before the hub is connected to the panel.

1. **Before Omarchy is up:** the user pastes or uploads this file into the hub-side agent's chat on the 3060 PC. When the hub-side agent finishes a stage, the user copies its four-line report back to this chat (or saves the report as `HUB-OMARCHY-REPORT.md` on a USB stick):
   - `backup: ok` (what was backed up, where)
   - `install: done` or `blocked: <reason>`, plus `lsblk`/`nvidia-smi` result
   - `network: wifi ip <ip>, hostname <name>`
   - `fbx: ok` or error; `deskflow:` ok or fallback; `idle watts:` measured
2. **After Omarchy is up (live link):** the Bufferx agent on LEGIONPC (or the user) starts the host panel on the LAN with a fresh token (never commit the token):
   - On LEGIONPC: `.\target\release\fbx.exe panel --lan --port 8788` (creates or reuses `%APPDATA%\fbx\panel_token`; links are saved in `panel-link.txt` and `join-link.txt`; allow inbound TCP 8788 for `LocalSubnet` in Windows Firewall if needed).
   - **Preferred on the hub:** open the **Pair a PC** link from the host Network tab in the hub browser and copy the **Omarchy hub setup** one-liner (`curl -fsSL 'http://<panel-ip>:8788/join/hub-install.sh?token=...' | sh`). Run it inside the Omarchy desktop terminal. It downloads `/join/fbx-linux`, installs `~/.local/bin/fbx`, writes `~/.config/systemd/user/fbx-agent.service`, and enables and starts the service as `hub3060` with name `Hub 3060` and `--tags hub`. See [HUB-TOOLS.md](HUB-TOOLS.md) for the full plan.
   - **Foreground fallback:** open the Pair a PC link and run the plain Linux `curl` one-liner (downloads `/join/fbx-linux` to `~/fbx`), or copy `target\x86_64-unknown-linux-musl\release\fbx` (rebuilt Dec 15, 2026) to `~/fbx` and run `chmod +x ~/fbx`. Then inside the Omarchy desktop terminal run:
     `~/fbx agent --coord http://10.0.0.168:8788 --id hub3060 --name "Hub 3060" --tags hub --token "<secret>"`
   - Run the installer or agent **inside the desktop session**, not over SSH: `wl-copy` needs `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`. The hub-install service writes those two values from the desktop terminal. If clipboard fails, rerun the installer in the desktop terminal or set them in the user service, then test **Send clipboard** from the host and check the delivered result on the hub card.
   - The host Network tab then shows the hub as a Bufferx PC with live stats and tool tags; **Send clipboard** sends text to the hub; jobs can run there and return output.
   - Direct shell: enable OpenSSH on the hub; on LEGIONPC create a key if needed (`ssh-keygen -t ed25519`), add the public key to `~/.ssh/authorized_keys` on the hub, and test `ssh <hub-user>@<hub-ip>`.
   - Clipboard from hub to host is not part of Bufferx v1; use Deskflow (two-way clipboard) or SSH for that.
   - The Linux `fbx` binary is built; the first real Linux run is the hub connect test. Treat that first run as a test and report errors.

## Steps for the hub-side agent (wipe/install history; done per user Dec 15, 2026)

1. **Back up and verify first (T045).** Projects, keys, browser/bookmarks, game saves and anything else wanted. Do not wipe until the copy opens elsewhere. Report `backup: ok` with what and where.
2. **Media and BIOS.** Download the Omarchy ISO on another PC (omarchy.org; ISO is over 6 GB, use an 8 GB+ USB, 16 GB preferred). In BIOS/UEFI: turn **Secure Boot off**; use the boot menu (Dell: F12) to boot the USB. Keep or disable TPM as needed for the encryption choice.
3. **Install.** Pick the internal 500 GB disk. Choose **full disk install** (not "Free space"). Confirm that Windows, the Dell recovery partition and all other partitions are erased. Create the user. Skip LUKS (or use the USB keyboard/TPM plan). Use the Ethernet cable during install; connect Wi-Fi after.
4. **First boot checks and packages** (Omarchy is Arch-based):
   ```bash
   lsblk -f                      # expect only Linux partitions; no ntfs, no Dell recovery
   nvidia-smi                    # expect RTX 3060
   nmcli device status           # Wi-Fi present
   nmcli device wifi list        # see the home network
   sudo pacman -Syu --noconfirm  # update; reboot if kernel/NVIDIA updates
   sudo pacman -S --needed openssh wl-clipboard git ethtool powertop
   sudo systemctl enable --now sshd
   ip -4 addr show               # record the Wi-Fi IP
   ```
   If `nvidia-smi` is missing, install the NVIDIA driver with Omarchy's installer/helper and test again.
   `wl-clipboard` is required for Bufferx clipboard sends on Wayland.
   Deskflow may be in the Arch repos, AUR or Flatpak; install from its official release if the package name is missing.
5. **Install the Linux fbx binary.** Preferred: run the Omarchy hub setup line from the **Pair a PC** page inside the desktop terminal (see "First 10 minutes" and [HUB-TOOLS.md](HUB-TOOLS.md)). It installs `~/.local/bin/fbx` and the `fbx-agent.service` systemd user service. Manual fallback: copy `target\x86_64-unknown-linux-musl\release\fbx` from LEGIONPC (USB or `scp` after sshd is up), then `chmod +x ~/fbx && ~/fbx --help`, and start `fbx agent` inside the Omarchy desktop terminal with the host LAN coordinator and token as above. Verify **Send clipboard** from the host. The service needs `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`; without them clipboard fails on the hub card.
   - **Power-cut behavior:** without desktop autologin + agent autostart, the hub stops at the login screen and is offline. Set BIOS Restore on AC Power Loss = Power On and test a full reboot before promising unattended uptime.
6. **Deskflow input sharing.** On the Z760 Windows host install Deskflow as server; on the Omarchy hub install it as client (Wayland). Verify the pointer crosses both screens and check clipboard sharing. If Wayland input capture fails, use a USB keyboard/mouse or a hardware KVM until fixed. Mouse Without Borders can stay installed on Windows but will not see the Linux hub.
7. **Energy settings.** See the next section; measure before and after.

## Energy plan (always-on hub, high bill)

The hub stays on, the monitor auto-shuts off, and the Z760 host shares the keyboard/mouse. The biggest waste is idle hours when no jobs run.

1. **Measure first.** Put a smart plug or wall meter on the hub. Record idle watts (desktop at login, monitor off, no jobs) and one day of kWh. Formula: `watts × 24 × 30 ÷ 1000 = kWh/month`; at 40 W that is about 29 kWh/month, at 60 W about 43 kWh/month. Multiply by your own rate. Do the same for the Z760, which is likely the larger load.
2. **Low-risk settings now.**
   - Display off after 5–10 minutes (Omarchy/Hyprland idle config); monitor auto-off already helps; do not leave the monitor on.
   - `powerprofilesctl set power-saver` if `power-profiles-daemon` is present; otherwise use the Omarchy power profile control.
   - In BIOS: Restore on AC Power Loss = Power On (only after the no-LUKS/auto-boot path works); disable motherboard RGB and always-on USB charging if present.
   - Do not leave GPU jobs, browsers with video or unused containers running at idle.
   - Run `powertop` once to find devices waking the CPU; do not blindly apply every suggestion on a desktop.
3. **Overnight savings (bigger, do after basic hub works).**
   - Tool Hub jobs are human-started, so the hub can suspend overnight or when nobody works: a systemd timer can run `systemctl suspend` at a set time.
   - Wake options: **Wake-on-LAN over Ethernet** is reliable on the E3100G once an Ethernet cable is connected (test `ethtool` WoL and BIOS); **Wake-on-WLAN over Wi-Fi is not reliable** — do not depend on it. Without Ethernet, wake by a scheduled RTC alarm, a smart plug power cycle (set BIOS restore on power loss) or the power button.
   - Test that the hub wakes and reconnects Wi-Fi before relying on it; if the hub must answer jobs 24/7, keep it on and accept the idle cost.
   - Suspend for 12 hours a day can roughly halve the idle energy; the wall meter confirms the real saving.
4. **Other loads.** Put the Z760 host to sleep when idle, turn off monitors at the wall when not used, and check always-on consoles/TVs. The hub alone may not explain a high bill.

## Windows license question

On the 3060 PC before wiping, you can check: **Settings → System → Activation**. If it says "Windows is activated with a digital license linked to your Microsoft account", it is linked. In PowerShell, `slmgr /dli` shows the license type; `OEM_DM` means a digital license in the motherboard firmware (usual for Dell/Alienware). That license stays with the PC; reinstalling the same Windows edition later activates without a key. A Windows USB is optional and only useful if you want a restore path; no USB is needed for the wipe or Omarchy.

## Report back from the hub-side agent (four lines)

- `backup: ok` — what and where:
- `install: done` or `blocked: <reason>` — encryption choice; `lsblk -f` only Linux partitions yes/no; `nvidia-smi` ok/error
- `network: wifi ip <ip>, hostname <name>`; `fbx: ok/error`; `deskflow: ok/fallback`; `idle watts:`
- `blockers:`
