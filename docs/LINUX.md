# Linux (Omarchy): build and run fbx

The fbx command line and panel build on Linux. The panel is part of the same binary.
Tested here: `cargo check --target x86_64-unknown-linux-gnu` passes on Windows.
The static Linux binary is built. The first real Linux run is the Omarchy hub connect test; treat that first run as a test and report errors.

## Build

Omarchy is Arch-based.

```bash
sudo pacman -S --needed rust
# or: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo build --release
./target/release/fbx doctor
```

The binary is `target/release/fbx`.

## Static binary from Windows (tested)

A static Linux binary can be built on the Windows PC with the Rust linker that ships with the toolchain:

```bash
rustup target add x86_64-unknown-linux-musl
LLD="$HOME/.rustup/toolchains/$(rustup show active-toolchain | cut -d' ' -f1)/lib/rustlib/x86_64-pc-windows-gnu/bin/rust-lld.exe"
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="$LLD" \
  RUSTFLAGS="-C link-self-contained=yes" \
  cargo build --release --target x86_64-unknown-linux-musl
```

Result: `target/x86_64-unknown-linux-musl/release/fbx`, a static-pie ELF. Rebuild after feature changes. The Dec 15, 2026 build includes the command center, network view, `/hello` panel discovery, clipboard both ways, file send/fetch/relay, the LAN join flow, Move workflow, Recap, live PC stats and the one-panel Drive view for accounts on every paired PC; it has not been run on the real hub yet. Copy it to the Linux PC and run it there, or use the installer below. The host panel's join page serves this same file at `/join/fbx-linux?token=...`.

## Omarchy hub agent (systemd user service)

The panel PC (LEGIONPC) serves a token-checked installer at `/join/hub-install.sh?token=...` while it runs in LAN mode (`fbx panel --lan --port 8788`).
On the 3060 hub, inside the Omarchy desktop terminal, run the **Omarchy hub setup** line from the Network tab's **Pair a PC** page. With a placeholder token:

```bash
curl -fsSL 'http://10.0.0.168:8788/join/hub-install.sh?token=<panel-token>' | sh
```

The script needs no sudo. It downloads the static `fbx` binary from `/join/fbx-linux` to `~/.local/bin/fbx`, adds `~/.local/bin` to `PATH` in `~/.bashrc` if needed, writes `~/.config/systemd/user/fbx-agent.service`, and runs `systemctl --user enable` then `systemctl --user restart fbx-agent.service`.
The unit runs `fbx agent --coord <panel-url> --token <token> --id hub3060 --name "Hub 3060" --tags hub` with `Restart=always`.
It stores `XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` from the terminal where you ran it, so `wl-copy` works for **Send clipboard**.
It also sets `PATH` with `~/.local/bin`, `~/.cargo/bin`, `~/.bun/bin` and the system folders, so the service sees user-installed tools.
The agent detects installed tools itself and merges them with `--tags hub`; Fleet shows tags such as `hub`, `gpu`, `rust`, `bun`, `node`, `docker`, `ffmpeg`.
It also sends live CPU, RAM, disk and uptime stats on every heartbeat.

Manual unit example (if you copy the binary yourself):

```ini
# ~/.config/systemd/user/fbx-agent.service
[Unit]
Description=Bufferx agent (Tool Hub)
After=network-online.target graphical-session.target

[Service]
ExecStart=%h/.local/bin/fbx agent --coord http://10.0.0.168:8788 --token <panel-token> --id hub3060 --name "Hub 3060" --tags hub
Restart=always
RestartSec=3
Environment=XDG_RUNTIME_DIR=/run/user/%U
Environment=WAYLAND_DISPLAY=wayland-1
Environment=PATH=%h/.local/bin:%h/.cargo/bin:%h/.bun/bin:/usr/local/bin:/usr/bin:/bin

[Install]
WantedBy=default.target
```

```bash
chmod 600 ~/.config/systemd/user/fbx-agent.service
systemctl --user daemon-reload
systemctl --user enable fbx-agent.service
systemctl --user restart fbx-agent.service
```

Use `WAYLAND_DISPLAY` from your session (`echo $WAYLAND_DISPLAY`); `wayland-1` is common on Omarchy but not universal.
Install `wl-clipboard` (`sudo pacman -S --needed wl-clipboard`) for clipboard send.
For the tools to install and test next, see [HUB-TOOLS.md](HUB-TOOLS.md).

Service checks and fixes:

```bash
systemctl --user status fbx-agent --no-pager
journalctl --user -u fbx-agent -n 50 --no-pager
systemctl --user restart fbx-agent
```

- If the unit fails with "Cannot open display" or clipboard send fails, rerun the installer in the Omarchy desktop terminal, not over SSH, and restart the service.
- If the hub does not appear, confirm the panel is in LAN mode, both PCs share the home network, and inbound TCP 8788 is allowed for `LocalSubnet` on LEGIONPC.
- Keep the token private. A new panel token needs a new install line or unit edit, then `systemctl --user restart fbx-agent`; rerunning the installer now restarts the service for you.

## On the 3060 hub (Omarchy only)

The hub is now Omarchy only (user report, Dec 15, 2026); see [HUB-OMARCHY-HANDOFF.md](HUB-OMARCHY-HANDOFF.md) and [HUB-TOOLS.md](HUB-TOOLS.md). Quick checklist after boot:

```bash
sudo pacman -S --needed openssh wl-clipboard git ethtool powertop
sudo systemctl enable --now sshd
nvidia-smi
nmcli device status
ip -4 addr show
chmod +x ~/fbx && ~/fbx --help
# after the host panel listens on the LAN: on LEGIONPC run
#   .\target\release\fbx.exe panel --lan --port 8788
# easiest on the hub: open the Pair a PC link from the host Network tab in the
# browser and run the Linux one-liner, or install ~/fbx and run:
~/fbx agent --coord http://10.0.0.168:8788 --id hub3060 --name "Hub 3060" --tags hub --token "<secret>"
```

If the hub browser cannot open the host join link (`http://10.0.0.168:8788/join?token=...`), allow inbound TCP 8788 for `LocalSubnet` in Windows Firewall on LEGIONPC. `wl-clipboard` is needed for clipboard send on Wayland. Run `fbx agent` inside the Omarchy desktop terminal, not over SSH: `wl-copy` needs `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`. An autostart entry or systemd user service must set those variables after desktop autologin; test Send clipboard from the host and check the delivered result. The hub uses the AX1675x Wi-Fi daily (Intel AX210; `iwlwifi`), with the E3100G Ethernet cable for install. Deskflow replaces Mouse Without Borders for shared keyboard/mouse (Windows host + Omarchy Wayland client).

## The Freebuff app

fbx starts the Freebuff desktop app. On Linux, set the path if it is not in one of these places:

- `/usr/bin/freebuff`
- `/usr/bin/freebuff-desktop`
- `/opt/freebuff/freebuff`
- `~/.local/bin/freebuff`

```bash
export FREEBUFF_EXE=/path/to/freebuff
```

The same isolation recipe should work: `--user-data-dir`, `FREEBUFF_DESKTOP_STATE_PATH`, and `TMPDIR`.
The main app state is `~/.config/freebuff-desktop/state.json`.

## What works

- `add`, `ls`, `start`, `up`, `stop`, `down`, `restart`, `logs`, `rm`, `unlock`, `doctor`, `bench`.
- `agent`, `recap`, `migrate`, `job`, `files` and `net` are included in the Linux build.
- The agent sends live PC stats (CPU, RAM, disk, uptime, tools) and accepts human-confirmed jobs and clipboard sends.
- Process checks use `/proc`; no external tools.
- Stop sends SIGTERM, then SIGKILL after 6 s.

## What is not tested

- A real Freebuff Linux build (does one exist?).
- Window close on Linux: SIGTERM is the soft stop; Electron may need the hard stop.
- The panel on a real Linux desktop (the first real Linux run is the hub connect test).
- The phone (not built yet).

## First run on Omarchy

```bash
cargo build --release
./target/release/fbx doctor
./target/release/fbx add test
./target/release/fbx start test
./target/release/fbx ls
./target/release/fbx bench
./target/release/fbx stop test
```

Record the numbers in SPEED.md.
