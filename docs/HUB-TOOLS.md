# Hub tools on Omarchy (3060): connect, install, test, next

This is the practical plan for the 3060 Tool Hub after the Windows wipe.
The hub is now Omarchy only. The hub lends open-source tools to the other PCs.
Freebuff runs on each PC, not on the hub: the hub never holds a Freebuff account, profile, token or prompt.
"Freebuff stays on each PC" is about where the real windows and logins run, not about the panel.
One Bufferx panel on your main PC can still see and control the accounts on every paired PC from its Drive view (SPEC 5.12).

See also [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md) for the wipe/install history,
hardware facts, Deskflow input sharing and the energy plan. The full Tool Hub design is in
[SPEC.md](SPEC.md) section 5.6.

## What is built now

- The hub joins the panel as a normal Bufferx worker with `fbx agent`.
- The agent sends live PC stats every heartbeat: CPU, RAM, disk, uptime and detected tools.
- The panel shows the hub on **Network** and **Fleet** cards with online state, stats, tool tags,
  job counts and clipboard delivery results.
- The host panel serves a token-checked Omarchy hub installer at
  `/join/hub-install.sh?token=...`.
  It installs `~/.local/bin/fbx` and a systemd user service, `fbx-agent.service`.
- You can send clipboard text from the panel PC to the hub.
- You can queue a human-confirmed shell/tool job for the hub from **Work**.

## What is not built yet

These Tool Hub pieces are still on the board:

- Capsules and container images (T145; contracts are in [TOOLHUB.md](TOOLHUB.md)).
- Hub scan and tool registry (T146) and a hub job runner (T148).
- Where routing that picks the hub for missing tools or GPU work (T149).
- The panel **Hub** card for capsules, GPU queue and Stop job (T150).
- Thin-tool wrapper and pilot (T151, T152).
- Port forwarding (T153), GUI desk (T154), quotas and safety (T155, T156),
  local fallback (T157), and the full Tool Hub pilot (T158).

Until those are built, the hub is a full worker PC. A job runs on the hub with its installed tools.
The panel does not yet pick the hub for you or run jobs inside containers.

## Safety rules

- No Freebuff accounts, profiles, login tokens or project prompts on the hub (D23).
  Bufferx runs only the official Freebuff apps on the PCs where a human uses them.
- Hub jobs are shell/tool commands. A human starts every job (SPEC 5.1 and FR-H14).
- Open-source tools only on the hub. The OS, NVIDIA driver, CUDA runtime and container runtime
  are allowed base pieces (D22).
- Use the home LAN only. Keep the panel token private; it allows queued commands on the PCs.
- The hub can stay on, but it is not a place for secrets or personal files.

## Stage 0: connect the hub agent

Do this on LEGIONPC first:

```powershell
.\target\release\fbx.exe panel --lan --port 8788
```

If Windows Firewall asks, allow TCP 8788 for your home network only.
Open the **Network** tab and copy the **Pair a PC** link (or open the saved panel link).

On the 3060 hub, open the Omarchy **desktop terminal** (not SSH) and run the hub setup line
from the join page. With a placeholder token it looks like this:

```bash
curl -fsSL 'http://10.0.0.168:8788/join/hub-install.sh?token=<panel-token>' | sh
```

Use the real token from the Pair a PC link only on the hub; never commit or paste it in a public place.
The installer does not use sudo. It:

1. Downloads the static Linux `fbx` binary to `~/.local/bin/fbx` and marks it executable.
2. Adds `~/.local/bin` to `PATH` in `~/.bashrc` if needed.
3. Writes `~/.config/systemd/user/fbx-agent.service` with:
   - `ExecStart` running `fbx agent --coord ... --token ... --id hub3060 --name "Hub 3060" --tags hub`
   - `Restart=always`
   - `XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` from the desktop terminal.
   - `PATH` with `~/.local/bin`, `~/.cargo/bin`, `~/.bun/bin` and the system folders, so the service sees user-installed tools.
4. Runs `systemctl --user daemon-reload`, `systemctl --user enable fbx-agent.service` and `systemctl --user restart fbx-agent.service`. A rerun restarts an existing agent, so a new token or binary takes effect.
5. Prints service and log commands.

The agent auto-detects installed tools and adds them to `--tags hub`.
So the hub appears with tags such as `hub`, `gpu`, `rust`, `bun`, `node`, `docker` and `ffmpeg`.
The service PATH includes the common user tool folders; if a tool is still missing, add its folder to `Environment=PATH` in the unit and restart the service.

Check on the hub:

```bash
systemctl --user status fbx-agent --no-pager
journalctl --user -u fbx-agent -n 50 --no-pager
```

Check in the panel:

- **Network:** the hub card is green and online, with stats and clipboard button.
- **Fleet:** the hub card shows CPU, RAM, disk, uptime and tool tags.
- Press **Send clipboard** on the hub card and check for **Clipboard delivered**.
- In **Work**, queue a small command for `hub3060` (for example `uname -a`).

Clipboard needs `wl-clipboard` and the Wayland desktop session.
If the service starts over SSH or before the desktop session, clipboard can fail.
Rerun the setup line inside the Omarchy desktop terminal, or set `WAYLAND_DISPLAY` and
`XDG_RUNTIME_DIR` in the user service, then `systemctl --user restart fbx-agent`.

## Stage 1: install tools on the hub

Omarchy is Arch-based. First see what is already there:

```bash
command -v git curl jq rg fd ssh wl-copy nvidia-smi rustc cargo bun node npm python go clang gcc cmake docker ffmpeg
nvidia-smi
```

Install what is missing. Package names and repositories can change; check with `command -v`
after install. This is a starting point, not a guarantee for every Omarchy version:

```bash
# Base tools
sudo pacman -S --needed git curl jq ripgrep fd openssh wl-clipboard

# Build tools
sudo pacman -S --needed rust bun nodejs npm python go clang cmake

# Containers (Docker is one option; Podman is an alternative)
sudo pacman -S --needed docker docker-compose docker-buildx
sudo systemctl enable --now docker
sudo usermod -aG docker "$USER"   # log out and back in, or reboot, before using docker

# Media and optional tools
sudo pacman -S --needed ffmpeg
```

GPU notes:

- The Omarchy installer normally sets up the NVIDIA driver. Verify with `nvidia-smi`.
  It should show the RTX 3060. If it is missing, use Omarchy's NVIDIA helper or driver setup.
- Install CUDA only when a project needs it. Verify with `nvcc --version` or `nvidia-smi`.
- The GPU tag `gpu` appears when `nvidia-smi` is on `PATH`.
- Do not install proprietary user tools on the hub (D22).

Tools detected from `PATH` appear as tags on the next heartbeat:
`rust`, `node`, `python`, `git`, `docker`, `dotnet`, `java`, `bun`, `gpu`, `podman`,
`go`, `ffmpeg`, `clang`, `deno`, `ruby`, `php`.
No restart is needed for new tags in most cases; `systemctl --user restart fbx-agent` forces a fresh register.

SSH for direct admin work (T143):

```bash
sudo systemctl enable --now sshd
ip -4 addr show        # record the hub IP
```

On LEGIONPC, add your public key to `~/.ssh/authorized_keys` on the hub and test `ssh <hub-user>@<hub-ip>`.
SSH is for administration; the Bufferx service runs inside the desktop session for Wayland clipboard.

## Stage 2: test tools from the panel

Open **Work** in the panel. Queue small human-confirmed jobs and choose target `hub3060`
(or use a tag such as `gpu` or `rust`):

```bash
uname -a
nvidia-smi
rustc --version && cargo --version
bun --version
node --version && npm --version
python --version
docker --version
ffmpeg -version | head -1
```

Check that:

- The job runs on the hub, not on LEGIONPC.
- The output comes back in the panel.
- The hub card shows jobs done and the last heartbeat.
- A missing tool fails clearly, and local fallback is still on LEGIONPC.

File map on the hub is optional. The hub installer does not scan the home folder.
If you keep projects on the hub, start the agent with a root:

```bash
~/.local/bin/fbx agent --coord http://10.0.0.168:8788 --token "$FBX_TOKEN" \
  --id hub3060 --name "Hub 3060" --tags hub --root ~/projects
```

Do not copy Freebuff profiles to the hub, and do not run Freebuff accounts there.

## Stage 3: next Tool Hub work

The Tool Hub build continues from [SPEC.md](SPEC.md) section 5.6 and the board:

1. **Contracts and capsules (T144 done, T145 next).** Contract fields and file owners are in
   [TOOLHUB.md](TOOLHUB.md). Build Linux container images for open-source CLI tools on Omarchy
   against the capsule manifest contract.
2. **Hub scan and registry (T146).** Report hub role, capsules, GPU, container runtime, free disk,
   queue and last seen.
3. **Hub runner (T148).** Run one command in a capsule with logs, timeout, cancel and exit code.
   No auto-start.
4. **Where hub provider (T149) and panel Hub card (T150).** Suggest the hub when a tool is missing
   or GPU is needed; show online state, capsules, GPU, queue, free disk and Stop job.
5. **Thin tool pilot (T151, T152).** Try an opt-in wrapper such as cargo, compare with local,
   and record limits.
6. **Port forward and GUI desk (T153, T154).** Forward a dev server port; run open-source GUI
   tools on the Omarchy desktop through the live-copy lock.
7. **Quotas, safety, fallback and pilot (T155-T158).** Per-person limits, non-root containers,
   audit lines, one clear offline message, local fallback, then one real project pilot.

Input sharing and power tasks continue separately: T184 Deskflow and T185 energy plan.
OpenSSH and packages are part of T143.

## If the hub does not appear

- On the hub: `systemctl --user status fbx-agent --no-pager` and
  `journalctl --user -u fbx-agent -n 50 --no-pager`.
- Confirm the panel is in LAN mode and both PCs are on the same home Wi-Fi/LAN.
- Confirm the panel link opens from the hub browser.
- Allow inbound TCP 8788 for `LocalSubnet` in Windows Firewall on LEGIONPC if needed.
- Check the token is the current panel token (restarting with a new token needs a new setup line).
- If the hub card shows "Waiting for stats", update the agent by rerunning the hub setup line and
  check the heartbeat. A PC is online when heard in the last 20 seconds.
- If clipboard fails, install `wl-clipboard`, run the installer from the desktop terminal, and
  check `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR` in the user service.
