# Tool Hub contracts (T144)

Status: contract v1, Dec 15, 2026. This file is the single truth for Tool Hub
wire and state contracts and for file ownership. It does not mean the Tool Hub
is built. Each piece is marked **Built** (exists in source today) or **Planned**
(contract only; its board card owns the file).

Rules for every contract:

- JSON uses `snake_case`. Times are Unix seconds UTC. Ids are lowercase ASCII.
- No Freebuff profile, login, token or prompt is stored on the hub or in a hub
  request. A hub job is a tool command, not an AI session (SPEC 5.1, D23).
- A human starts every hub job, thin-tool command and desk session. There is
  no scheduler and no auto-start. `confirm_human` or a paired human action is
  required (FR-H14).
- Hub user-facing tools must be open source. Missing license or source refuses
  the capsule manifest. Platform pieces are listed separately (D22).
- LAN only in v1. Hub calls use per-person paired keys, not the panel
  `X-FBX-Token`. The panel token stays on the panel (FR-H10).
- Apply changes to a home copy only after a human click. Deletions are listed
  and never applied automatically. Partial transfers are never applied.
- Never log tokens, keys, prompts, file bodies or secrets. The hub owner can
  read files on the hub disk; the UI must say so (FR-H12).

## 1. Contract map and file owner

| Contract | Card | Status | File owner | Existing type or gap |
|---|---|---|---|---|
| Hub registry | T146 | Planned | `src/hub.rs` (new) | Reuses `PcInfo` in `src/jobs.rs` and `PcStats` in `src/pcstats.rs`; hub fields missing |
| Capsule manifest | T145 | Planned | `src/hub_capsule.rs` (new) | No capsule type today; T145 builds images and validation |
| Hub job | T148 | Planned | `src/hub_job.rs` (new) | Local job is `jobs::Job` in `src/jobs.rs`; hub job fields missing |
| Hub job log | T148 | Planned | `src/hub_job.rs` (new) | Local job output is one capped string in `jobs::Job.output` |
| Snapshot manifest and return patch | T147 | Planned | `src/hub_snapshot.rs` (new) | Local base64 `jobs::Snapshot`/`SnapFile` in `src/jobs.rs`; no git bundle, tar or SHA-256 manifest |
| Thin-tool wrapper | T151 | Planned | `src/wrapper.rs` (new) | No wrapper today; local fallback uses `jobs::run_command` |
| Quota, queue and GPU lease | T155 | Planned | `src/hub_queue.rs` (new) | Reuses `jobs::WaitInfo`; no quota or lease enforcement |
| Audit log | T029, T156 | Core built by T029; hub calls T156 | `src/audit.rs` | `metrics::Event` in `src/metrics.rs` is a 14-day usage log, not an audit log |
| Where request and decision | T149 | Planned | `src/where.rs` (new) | Reuses `pcstats::PcStats` and `jobs::WaitInfo`; local match/score base exists in `src/where_engine.rs` (T069), hub provider still planned |
| Hub pair key and signed request | T156 | Planned | `src/hub_auth.rs` (new) | Panel token auth is in `src/server.rs`; not a hub key |
| Port forward | T153 | Planned | `src/hub_forward.rs` (new) | No tunnel today |
| Desk session | T154 | Planned | `src/hub_desk.rs` (new) | No desk today; needs live-copy lock (T094) and GPU lease (T155) |
| Hub HTTP routes | T146, T148, T156 | Planned | `src/server.rs` shared hot file plus `src/hub.rs` | Existing `/api/*` and `/join/hub-install.sh` are in `src/server.rs` |
| Hub panel card | T150 | Planned | `src/dashboard.html` | Existing panel reads `/api/state`; no hub card yet |
| Hub CLI | T146, T151 | Planned | `src/main.rs` | No `fbx hub` or wrapper entry today |

Shared docs (`docs/TOOLHUB.md`, `docs/SPEC.md`, `docs/HANDOFF.md`,
`board/board.json`) are hot files. A card changes only its own contract rows
and notes, rebases on `main`, and never rewrites another card's section.

## 2. Hub registry (FR-H1, FR-H3)

`HubInfo` is one hub in the panel and in the Where registry.

| Field | Type | Meaning |
|---|---|---|
| `schema` | u32 | Contract version; `1` |
| `hub_pc_id` | string | PC id of the hub, same id used on Fleet |
| `name` | string | Display name |
| `os` | string | `omarchy` for the 3060 hub |
| `arch` | string | CPU architecture |
| `gpu` | object\|null | `{model, vram_mb, cuda}`; `cuda` may be null |
| `container_runtime` | enum | `docker`, `podman` or `none` |
| `lan_only` | bool | Always `true` in v1 |
| `hub_url` | string | LAN URL used by paired PCs |
| `capsules` | `HubCapsule[]` | Warm and cold capsules on the hub |
| `tools` | `HubTool[]` | `{name, version, path, ok}` from the hub tool scan |
| `free_disk_gb` | f64 | Free disk on the hub workspace volume |
| `queue_depth` | u64 | Jobs queued or running |
| `queue_wait_secs` | u64\|null | Current wait estimate, from `WaitInfo` |
| `gpu_lease` | `GpuLease`\|null | Current holder, if any |
| `last_seen` | u64 | Last hub heartbeat |
| `version` | string | Hub agent version |

`HubCapsule` summary: `id`, `manifest_ref`, `version`, `hash`, `kind`
(`container` or `desktop`), `tools` (user-facing tool names), `platform`
(platform names), `warm` (bool), `size_bytes`, `last_built`.

Existing mapping: `PcInfo` has `id`, `name`, `os`, `arch`, `cpu`, `ram_gb`,
`tags`, `version`, `ip`, `remote`, `last_seen`, `caps`, `stats`, `profiles`;
`PcStats` has `cpu_pct`, `load1`, `mem_total_gb`, `mem_used_gb`,
`mem_used_pct`, `disk_total_gb`, `disk_free_gb`, `disk_used_pct`,
`uptime_secs`, `tools`, `updated`. T146 adds `HubInfo` and `HubCapsule`; it
must not add Freebuff account fields.

## 3. Capsule manifest (FR-H2, D22)

A capsule is a versioned environment: a Linux container for CLI/GPU tools or
the Omarchy Wayland desktop for GUI tools. Manifest path:
`<config_dir>/hub/capsules/<id>.json` via `store::config_dir()`.
A manifest without a matching warm/cold image is refused at run time.

`CapsuleManifest`:

| Field | Type | Meaning |
|---|---|---|
| `schema` | u32 | Contract version; `1` |
| `id` | string | Capsule id, for example `rust-node-python` |
| `version` | string | Capsule version |
| `kind` | enum | `container` or `desktop` |
| `base_image` | string | Image reference for `container`; `omarchy-wayland` for `desktop` |
| `platform` | `PlatformEntry[]` | Base pieces, not user tools |
| `tools` | `ToolEntry[]` | User-facing open-source tools |
| `env_allowlist` | string[] | Names of environment values passed into the capsule; never secrets |
| `limits` | `CapsuleLimits` | Default caps: `cpu_cores`, `mem_mb`, `disk_mb`, `gpu_minutes`, `pids`, `timeout_secs` |
| `hash` | string | SHA-256 of the manifest plus image digest or desktop snapshot |
| `warm` | bool | Warm copy exists on the hub |
| `created` | u64 | Build time |
| `built_by` | string | Person or key id that built it |

`PlatformEntry`: `name`, `version`, `license`, `source_url` (string|null),
`role` = `platform`. Allowed platform pieces: Omarchy/Linux, NVIDIA driver,
CUDA runtime and Docker or Podman engine.

`ToolEntry`: `name`, `version`, `license`, `source_url` (string),
`role` = `tool`, `open_source` (bool). A `tool` entry with
`open_source=false`, empty `license` or empty `source_url` is refused. A
licensed or per-seat user tool is never a capsule tool. The manifest builder
returns the missing field in the refusal.

## 4. Hub job (FR-H4, FR-H8, FR-H14)

`HubJobRequest` is what a paired PC submits after a human clicks Send.

| Field | Type | Meaning |
|---|---|---|
| `person` | string | Paired person or key id |
| `project_id` | string | Project id from `files::FileMap` or discovery |
| `snapshot_ref` | string | Snapshot id from `SnapshotManifest.id` |
| `command` | string | One shell/tool command |
| `capsule_id` | string | Capsule that must contain the tool |
| `timeout_secs` | u64 | Clamped `5..3600`, same rule as `jobs::new_job` |
| `quota_class` | string | Quota class; default `default`, GPU work uses `gpu` |
| `return_files` | bool | Ask for changed files and artifacts back |
| `confirm_human` | bool | Must be `true`; missing or false is `400` |
| `created` | u64 | Request time |

`HubJob` state:

| Field | Type | Meaning |
|---|---|---|
| `id` | string | Hub job id, `H###` |
| `request` | `HubJobRequest` | Accepted request |
| `status` | enum | `queued`, `running`, `done`, `failed`, `canceled`, `timed_out`, `interrupted` |
| `pc_id` | string | Requesting PC id |
| `worker_id` | string | Hub slot or capsule worker that ran it |
| `queued_at` | u64 | Queue time |
| `started_at` | u64\|null | Start time |
| `ended_at` | u64\|null | End time |
| `exit_code` | i32\|null | Real command exit code |
| `duration_secs` | f64\|null | Wall time |
| `attempts` | u32 | Requeue once, fail after two attempts |
| `error` | string\|null | Refusal, timeout or failure text |
| `log_ref` | string | Path or id of the job log |
| `log_bytes` | u64 | Stored bytes; cap is 2 MB |
| `log_truncated` | bool | True when the middle was cut |
| `result_ref` | string\|null | Returned patch or artifact bundle |
| `path_map` | `PathMapEntry[]` | Hub to local path mapping |
| `returned_paths` | string[] | Paths in the returned snapshot |
| `apply_state` | enum | `none`, `pending`, `applied`, `discarded` |
| `lease_id` | string\|null | GPU lease when the job needs the GPU |

`HubLogLine`: `seq` (u64, monotonic), `stream` (`stdout` or `stderr`),
`text` (string), `ts` (u64). Stored log cap is 2 MB and truncates the middle,
never the end (SPEC 5.6.2).

Existing mapping: `jobs::Job` fields are `id`, `title`, `command`, `target`,
`require`, `project`, `root`, `send_files`, `timeout_secs`, `status`, `created`,
`started`, `ended`, `pc`, `exit_code`, `output`, `error`, `duration_secs`,
`attempts`, `returned_paths`, `apply_state`. `JobPacket` is `{job, snapshot}`;
`AgentResult` is `{job_id, pc, exit_code, output, error, duration_secs,
timed_out, files}`. `jobs::claim_job`, `complete_job`, `apply_returned` and
`discard_returned` own the local queue. T148 adds `HubJob`; it does not change
the local `jobs::Job` fields that current agents use.

## 5. Snapshot and return patch (FR-H4)

A snapshot leaves the home PC; the home copy stays unchanged until Apply.
`kind=git` sends a git bundle plus the working tree. `kind=tar` sends a
deterministic tar archive for non-git folders. Both exclude secrets and build
caches and carry a SHA-256 manifest. POSIX paths inside the capsule map back to
local paths through `path_map`.

`SnapshotManifest`:

| Field | Type | Meaning |
|---|---|---|
| `schema` | u32 | Contract version; `1` |
| `id` | string | Snapshot id; `snapshot_ref` points here |
| `project_id` | string | Project id |
| `kind` | enum | `git` or `tar` |
| `root_name` | string | Folder name only, no absolute path |
| `created` | u64 | Pack time |
| `base_commit` | string\|null | Git base commit for `git` |
| `bundle_ref` | string\|null | Git bundle blob or file ref |
| `archive_ref` | string\|null | Tar archive ref for non-git folders |
| `total_files` | u64 | File count |
| `total_bytes` | u64 | Uncompressed bytes |
| `files` | `SnapshotFile[]` | Every packed file |
| `excludes` | string[] | Applied exclude patterns |
| `path_map` | `PathMapEntry[]` | Local root to hub root mapping |
| `sha256` | string | Hash of the manifest body |

`SnapshotFile`: `path` (POSIX relative path), `size` (u64), `sha256`
(string), `mode` (u32; from git index or tar), `mtime` (u64|null).

`PathMapEntry`: `hub_path` (string), `local_path` (string), `local_root`
(string), `hub_root` (string).

`ReturnPatch`: `schema` (u32), `base_snapshot_id` (string), `changed`
(`SnapshotFile[]`), `added` (`SnapshotFile[]`), `deleted` (`string[]`),
`patch_ref` (string|null), `artifacts` (`SnapshotFile[]`), `conflicts`
(`string[]`), `apply_state` (`pending`, `applied` or `discarded`). A conflict
when the home copy changed during the job refuses Apply and lists the paths.

Existing mapping: `jobs::Snapshot` is `{root_name, bytes, files: SnapFile[]}`
and `SnapFile` is `{path, data (base64), modified}`. That is the built local
job snapshot used by `pack_snapshot`, `unpack_snapshot`, `apply_snapshot`,
`check_apply_conflicts`, `load_result` and `apply_returned`. Its limits are
5 MB and 1,200 files in `jobs.rs` (`SNAP_MAX_BYTES`, `SNAP_MAX_FILES`); it is
not the hub snapshot contract. T147 adds git bundle, tar fallback, SHA-256
manifest, path map and return patch. `files::is_skipped_dir` and
`jobs::is_secret_file` own the current exclude rules; T147 reuses them.

## 6. Thin-tool wrapper (FR-H5, FR-H11)

The wrapper is opt-in per project. It sits before `cargo`, `node` or `python`
in PATH, sends one command to a hub capsule, streams real output and returns
changed files. It never intercepts `freebuff` and is not an interactive TTY.

`WrapperConfig`:

| Field | Type | Meaning |
|---|---|---|
| `schema` | u32 | Contract version; `1` |
| `project_id` | string | Project that opted in |
| `enabled` | bool | Master opt-in |
| `tools` | string[] | Allowed tools: `cargo`, `node`, `python` |
| `hub_url` | string | Hub LAN URL |
| `capsule_id` | string | Target capsule |
| `kill_switch` | bool | True restores the plain local tool |
| `bypass` | string[] | Always includes `freebuff`; never wrapped |
| `fallback` | enum | `local` or `error` |
| `updated` | u64 | Last change |

`WrapperRequest`: `tool`, `argv` (string[]), `cwd_rel` (string),
`project_id`, `person`, `snapshot_ref` (string; delta or base snapshot),
`timeout_secs` (u64), `origin` (`human` or `freebuff`). A missing `freebuff`
bypass entry or a TTY request is refused.

`WrapperResult`: `exit_code` (i32), `log_ref` (string), `duration_secs`
(f64), `return_patch_ref` (string|null), `fallback_used` (bool),
`hub_offline` (bool), `error` (string). Offline prints one clear line and then
runs the local tool when `fallback=local`; it never retries in a loop.

Existing mapping: no wrapper exists today. `jobs::run_command` owns local
command execution and timeout; T151 adds `src/wrapper.rs` and a `fbx` hidden
entry in `src/main.rs` for the shim. T152 tests it in a real Freebuff session.

## 7. Quota, queue and GPU lease (FR-H8, FR-H14)

One queue, human starts only. Caps are per person; every refusal shows numbers,
not a vague error. One GPU lease is shared by container batch jobs and the GUI
desk.

`QuotaLimits`: `schema` (u32), `person` (string), `cpu_cores` (f64), `mem_mb`
(u64), `gpu_minutes` (u64), `disk_mb` (u64), `max_concurrency` (u64),
`max_queue` (u64), `log_mb` (u64; 2), `snapshot_mb` (u64; hub value chosen by
T155 and shown before upload), `window_secs` (u64).

`QuotaUsage`: `person`, `cpu_cores`, `mem_mb`, `gpu_minutes_used`, `disk_mb`,
`running_jobs`, `queued_jobs`, `window_start`, `window_secs`.

`QuotaDecision`: `allowed` (bool), `reason` (enum: `ok`, `over_cpu`,
`over_mem`, `over_gpu_minutes`, `over_disk`, `over_concurrency`, `over_queue`),
`numbers` (object with requested and limit values), `wait_estimate_secs`
(u64|null), `basis` (string). Wait uses `WaitInfo`.

`GpuLease`: `id`, `holder` (person or job), `kind` (`batch` or `desk`),
`job_id` (string|null), `desk_id` (string|null), `acquired` (u64),
`expires` (u64), `released` (u64|null), `status` (`free`, `held`, `expired`).
Only one lease is `held` at a time. A second GPU request waits and shows the
holder and estimated release.

Existing mapping: `jobs::WaitInfo` fields are `estimate_secs`, `basis`,
`samples`, `workers`, `ahead`, `avg_job_secs`; `PcInfo.stats` and `PcStats`
give CPU, RAM and disk numbers. No quota or lease exists today. T155 owns
`src/hub_queue.rs`.

## 8. Audit log (FR-H12)

The audit log is a separate append-only file, not the usage metrics log.
At least these actions write a readable line: job start, stop, cancel, finish,
snapshot send/receive, sync, apply, discard, quota refuse, auth fail, lease
acquire/release, capsule build and wrapper bypass.

`AuditEvent`: `schema` (u32), `ts` (u64), `kind` (enum: `pair`, `job_start`,
`job_stop`, `job_cancel`, `job_done`, `job_fail`, `snapshot_send`,
`snapshot_recv`, `sync`, `apply`, `discard`, `quota_refuse`, `auth_fail`,
`lease_acquire`, `lease_release`, `capsule_build`, `wrapper_bypass`), `actor`
(person, key id or PC id), `person` (string|null), `pc` (string|null), `hub`
(string|null), `job_id` (string|null), `project_id` (string|null),
`capsule_id` (string|null), `result` (`ok`, `refused` or `error`), `detail`
(short text; no secrets or file bodies).

File: `<config_dir>/audit.jsonl`. T029 built `src/audit.rs`: `AuditEvent`,
`AuditKind`, `AuditResult`, append (rotates to `audit.jsonl.1`..`.3` above
1 MB), bad-line skip on read, readable UTC export and `fbx audit` CLI.
Local kinds used with the same event shape: `start`, `stop`, `stop_all`,
`restart`, `unlock`, `delete`, `policy_change`, `transfer_send`,
`transfer_recv`, `share`, `revoke`. T156 adds the hub calls to the same file.
Existing mapping: `metrics::Event` is `{ts, kind, profile, pc, job, title,
duration_secs, detail}` in `src/metrics.rs` (append to `metrics.jsonl`, 14-day
summary). It is not an audit log; do not claim audit coverage from metrics.

## 9. Where request and decision (FR-H3, FR-H11)

Where never starts anything. It returns a choice and two short reasons; a
human clicks to start.

`WhereRequest`: `schema` (u32), `project_id` (string), `tool` (string),
`command` (string), `needed_tools` (string[]), `needs_gpu` (bool),
`snapshot_bytes` (u64), `person` (string), `local_available` (bool),
`prefer` (`local`, `hub` or `auto`), `wait_ok` (bool).

`WhereCandidate`: `kind` (`local` or `hub`), `pc_id` (string), `capsule_id`
(string|null), `available` (bool), `missing_tools` (string[]), `sync_secs`
(u64|null), `wait_secs` (u64|null), `queue_depth` (u64), `quota_ok` (bool),
`gpu_available` (bool), `reason` (string).

`WhereDecision`: `choice` (`local`, `hub` or `none`), `pc_id` (string|null),
`capsule_id` (string|null), `reasons` (string[]; two short lines),
`missing_tools` (string[]), `sync_bytes` (u64), `wait_estimate_secs`
(u64|null), `fallback` (`local` or `none`), `human_action_required` (always
`true`). If the hub is offline, choice is `local` when local tools fit, with
one offline reason; otherwise `none` with the missing tool.

Existing mapping: `PcStats.tools` and `PcInfo.tags` are the tool scan today;
`WaitInfo` gives the wait number; `jobs::eligible` gives tag matching. No
Local match/score exists in `src/where_engine.rs` (T069); the hub provider and contract types above still belong to T149 in `src/where.rs`.

## 10. Hub auth and transport (FR-H10, FR-S6)

V1 is LAN only. The hub API is not the panel API and does not accept the
shared `X-FBX-Token`.

`HubPairCode`: `code` (one-time string), `created` (u64), `expires` (u64;
short lived), `uses_left` (u32; `1`), `person` (string).

`HubDeviceKey`: `key_id` (string), `person` (string), `label` (string),
`public_key` (string), `created` (u64), `last_seen` (u64), `revoked_at`
(u64|null). Stored in the OS credential store or a `0600` file under
`<config_dir>/hub/keys.json`; never printed or committed.

`HubRequestEnvelope` headers: `X-FBX-Hub-Key` (key id), `X-FBX-Hub-Ts`
(Unix seconds), `X-FBX-Hub-Nonce` (random hex), `X-FBX-Hub-Signature`
(signature over method, path, timestamp, nonce and body SHA-256). The hub
rejects a timestamp older than 60 seconds or a reused nonce with `401`; the
panel says to re-pair and does not retry with the same nonce.

Existing mapping: `src/server.rs` has shared-token auth (`X-FBX-Token`,
constant-time compare, JSON POST and same-origin guard). T156 owns
`src/hub_auth.rs`; pair codes and keys live under `<config_dir>/hub/`.

## 11. Port forward, desk and optional mirrors

`PortForward`: `id`, `job_id`, `local_port` (u16), `hub_port` (u16),
`protocol` (`tcp`), `status` (`opening`, `open`, `closed`, `failed`),
`created` (u64), `closed_at` (u64|null). Stop closes the tunnel and frees the
local port. Owner: `src/hub_forward.rs` (T153).

`DeskSession`: `id`, `person`, `project_id`, `snapshot_ref`, `lease_id`,
`tool` (`blender`, `godot` or another open-source GUI tool), `status`
(`preparing`, `open`, `returning`, `closed`), `started` (u64), `expires`
(u64), `return_patch_ref` (string|null). One desk session per GPU lease; it
uses the live-copy lock (T094). Owner: `src/hub_desk.rs` (T154).

`CacheMirror` (optional, FR-H9, later): `kind` (`npm`, `pip`, `cargo`,
`docker` or `models`), `url`, `size_bytes`, `updated`, `enabled`. Not in the
v1 pilot; no card starts it before S1-S4 pass.

## 12. Hub file layout and ownership

All hub state is under `<config_dir>/hub/` (Windows `%APPDATA%\fbx\hub\`,
Linux `~/.config/fbx/hub/`), resolved through `store::config_dir()`. Never
under `profiles/`.

| Path | Content | Owner |
|---|---|---|
| `hub/hub.json` | `HubInfo` registry and last seen | T146 |
| `hub/capsules/<id>.json` | `CapsuleManifest` | T145 |
| `hub/capsules/<id>/` | Warm/cold capsule files or image metadata | T145 |
| `hub/workspaces/<job_id>/` | Unpacked snapshot and run workspace | T147, T148 |
| `hub/logs/<job_id>.log` | `HubLogLine` stream, 2 MB cap | T148 |
| `hub/results/<job_id>/` | `ReturnPatch` and artifacts | T147 |
| `hub/queue.json` | Queue, quota usage and GPU lease | T155 |
| `hub/keys.json` | `HubDeviceKey[]`, mode `0600` | T156 |
| `hub/pair-codes.json` | `HubPairCode[]`, short lived, mode `0600` | T156 |
| `audit.jsonl` | `AuditEvent[]` (top-level config dir, shared with local audit) | T029 |

Existing source ownership that hub cards must reuse, not duplicate:

| File | Owns today | Hub use |
|---|---|---|
| `src/jobs.rs` | `Job`, `JobPacket`, `AgentResult`, `Snapshot`, `SnapFile`, `WaitInfo`, `CoordState`; queue, pack, apply, run command | Local job and local snapshot baseline; hub contracts add new types in hub files |
| `src/agent.rs` | `AgentOptions`, register/heartbeat/poll, job execution, clipboard and transfer handling | Hub agent bootstrap (`--tags hub`) and future hub polling; do not move existing panel protocol |
| `src/server.rs` | `ServeOptions`, `Ctx`, token auth, `/api/*`, `/join/hub-install.sh` | Add hub routes and hub installer only; keep panel token checks unchanged |
| `src/files.rs` | `FileMap`, `FileEntry`, `RootInfo`, `is_skipped_dir` | Project ids and snapshot excludes |
| `src/pcstats.rs` | `PcStats`, `Sampler` | Hub registry CPU/RAM/disk/tool fields |
| `src/transfers.rs` | `Transfer`, `TransferState` | File send/fetch only; not a snapshot transport |
| `src/metrics.rs` | `Event`, `metrics.jsonl` | Usage metrics only; not the audit log |
| `src/store.rs` | `config_dir()`, `Profile`, profile paths | Hub config root and 0600 files |
| `src/main.rs` | CLI commands | `fbx hub status` (T146) and wrapper entry (T151) |

## 13. Parallel card handoff

Each card below can start from this contract without waiting for another card,
except for the stated shared files.

| Card | Owns | Consumes | Must not change |
|---|---|---|---|
| T145 | `src/hub_capsule.rs`, `hub/capsules/` | `CapsuleManifest` | `CapsuleManifest` fields without updating this doc |
| T146 | `src/hub.rs`, `/api/hub/status` hook in `src/server.rs`, `fbx hub status` in `src/main.rs` | `HubInfo`, `HubCapsule` | `HubJob`, `SnapshotManifest`, `WhereDecision` |
| T147 | `src/hub_snapshot.rs`, `hub/workspaces/`, `hub/results/` | `SnapshotManifest`, `SnapshotFile`, `PathMapEntry`, `ReturnPatch` | Local `jobs::Snapshot` wire format used by current agents |
| T148 | `src/hub_job.rs`, `hub/logs/` | `HubJobRequest`, `HubJob`, `HubLogLine` | Queue quotas and GPU lease (T155) |
| T149 | `src/where.rs` | `WhereRequest`, `WhereCandidate`, `WhereDecision`, `PcStats`, `WaitInfo` | Local tool execution; it only suggests |
| T150 | `src/dashboard.html` | `HubInfo`, `HubJob`, `QuotaDecision` | API routes; read-only card plus Stop job |
| T151 | `src/wrapper.rs`, wrapper entry in `src/main.rs` | `WrapperConfig`, `WrapperRequest`, `WrapperResult` | `freebuff` interception (never) |
| T152 | tests and notes only | `WrapperConfig`, `WrapperResult` | Product code unless a real bug is found |
| T153 | `src/hub_forward.rs` | `PortForward` | Hub job runner |
| T154 | `src/hub_desk.rs` | `DeskSession`, `GpuLease`, live-copy lock | GPU lease policy in T155 |
| T155 | `src/hub_queue.rs`, `hub/queue.json` | `QuotaLimits`, `QuotaUsage`, `QuotaDecision`, `GpuLease` | Job runner in T148 |
| T156 | `src/hub_auth.rs`, `src/audit.rs` calls, `hub/keys.json`, `hub/pair-codes.json` | `HubPairCode`, `HubDeviceKey`, `HubRequestEnvelope`, `AuditEvent` | Panel `X-FBX-Token` auth |
| T157 | fallback checks/tests | `WrapperResult.fallback_used`, `WhereDecision.fallback` | New queue or scheduler |
| T158 | pilot notes | all above | No new contract fields without updating this doc |

Open contract gaps (do not mark as built):

- No hub module, capsule, hub job, quota, hub Where provider, wrapper,
  port forward or desk exists in `src/` today.
- `jobs::Job` and `jobs::Snapshot` are the built local worker path only.
- The hub joins today as a normal agent with live stats and tool tags
  (FR-H15, T193); it has no hub role flag, capsule list or queue yet.
- T145-T158 must update `docs/SPEC.md` 5.6/6.14 and `docs/HANDOFF.md` when a
  contract becomes built; field changes must update this file first.
