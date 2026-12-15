# Freebuff source, license and upstream register

Checked Dec 15, 2026. Recheck monthly (FR-E1) and after each Freebuff desktop update.

## What is open, what is not

| Part | Source | License | Notes |
|---|---|---|---|
| Freebuff repository | https://github.com/CodebuffAI/freebuff | Apache-2.0 at the root | CLI, agents, runtime, SDK, docs, evals |
| `freebuff/` folder | same repo | MIT (its own README) | CLI build, e2e tests, website tooling |
| `packages/` | same repo | Apache-2.0 (root) | `agent-runtime`, `code-map`, `llm-providers` |
| Freebuff Desktop app | Not in the public repository | Closed (installed binary) | Installers are signed; source not published as of Dec 15, 2026 |
| Freebuff website / trust page | https://freebuff.com/trust | - | Says "CLI, agents and SDK are open source under Apache-2.0"; Desktop listed as a separate product |

Consequence: Bufferx can contribute to and fork the open repository. It cannot modify Freebuff Desktop's source, because we do not have it. Patching, decompiling or injecting the installed Desktop app is forbidden by the Terms and is not done (SPEC 5.4, D9).

Repo visibility (D19, Dec 15, 2026): keep this repo, the docs and the draft email private for now. Revisit a public release in a few months, after Freebuff answers Q12 and Q13 in writing. A private repo does not change the Terms: they apply to use, not only to publication, and the proxy/relay and device clauses still apply to a private tool.

## Terms of Service (read Dec 15, 2026)

Two texts exist:
- https://freebuff.ai/terms-of-service - updated 09/02/2026, effective September 2, 2026. This is the text in force on Dec 15, 2026.
- https://freebuff.com/terms-of-service - updated November 25, 2026, effective December 26, 2026.

The quote table below comes from the November 25 text (effective Dec 26, 2026). Its headings match the September 2 text as seen in search results, but this register has not quoted the September 2 text word for word. Apply the stricter reading now. Before relying on a clause, open the text in force and confirm the exact wording.

| Rule | Quote |
|---|---|
| One account per person | "Each person may hold one free account, which may be used across our products. Duplicate, alternate, secondary, or shared accounts are not allowed, and you may not let another person use your account." |
| No providing access to others | "Resell, rent, proxy, relay, or otherwise provide access to Service, or to the free access it offers, to other people, applications, or services, whether or not you charge for it." |
| Official product only | "Access free AI model inference except through normal use of an official Company product that offers it. You may not call the underlying servers or endpoints directly or through scripts, custom clients, wrappers, integrations, or third-party software." |
| Human present | "Use a bot, script, macro, headless browser, autonomous agent, or similar automation to operate our products or submit requests. A human must initiate each session and remain actively present while it runs. Automation performed by our products after a human starts a session is allowed." |
| Identity lock | Verify only with your own genuine identity. A false or duplicate identity can suspend every associated account, including accounts on the same device. |
| Device signals | Device and network signals (Fingerprint, application identifiers, networks) detect duplicate, shared and automated accounts. Accounts may be limited, asked to verify, or suspended. |
| No reverse engineering | "Reverse engineer, decompile, or derive Service's source code or underlying components, except where law permits." |
| Paid plans | Paid plans add usage on top of free; plan limits and prices can change. They do not change the one-person rule or allow sharing. |

## What Bufferx does with these rules

Believed allowed (L0, L1) - written confirmation requested (T118, T122).
This is our reading, not Freebuff's confirmation. The multi-profile pattern and cross-person use carry risk under the proxy/relay and device-signal clauses. Keep them opt-in and wait for the written answer.

- Launch, stop and isolate the official desktop app: `Freebuff.exe --user-data-dir=...`, separate state prefix, own TEMP.
- Use separate data folders so one account's profile never mixes with another (one account = one profile per PC; accounts belong to different people per D7).
- Read local state files to show profiles, projects, ports, memory and logs.
- Move, resize, show and hide the real Freebuff windows for Tiles view. The human types in the real app.
- Start and stop sessions on a human click or tap. Show state and logs on the phone.
- Hand chat to the official Freebuff mobile app; offer a remote-desktop guide as fallback.
- Contribute to the open repository and ask for Desktop features in writing.

Forbidden (never build):
- Any call to Freebuff or model inference endpoints, local or remote. No custom client, wrapper, proxy or relay.
- Any synthetic input: no typing into Freebuff, no clipboard+paste macro, no UI automation, no post/submit prompt, no auto-approve, no browser/electron injection.
- Any auto-start, scheduled start, unattended queue execution, or auto-retry that submits work. A "waiting list" waits for a human click.
- Any account creation, rotation, lending, or one person operating several accounts.
- Any patch, decompile, repack, DLL injection or hook of the closed Desktop app.
- Any hiding of Bufferx or another process from Freebuff, token extraction, or telemetry tampering.
- Cross-person sharing before Freebuff answers Q12 in writing (FR-F14).

## Phone path

The open repository README states that Freebuff's iOS and Android apps let you "follow and continue your chats from your phone, including chats running on your computer while Freebuff Desktop is open." That is the honest chat path:
- Bufferx phone view: state, needs-you, start and stop sessions, focus. No prompt box.
- "Continue in Freebuff": links to the official app.
- Fallback: RDP or VNC to the real PC window over the private network (human drives; Bufferx sends no input).

## Open repo survey (Dec 15, 2026)

What we saw on GitHub (this is not a local build):
- Root: TypeScript monorepo built with Bun. CONTRIBUTING says local development requires Docker and a configured `.env.local`; the start commands are `bun install`, `bun up`, then `bun dev` for the CLI.
- `freebuff/`: CLI build and npm release files, e2e tests, website tooling. Its README says MIT and the build command `bun freebuff/cli/build.ts 1.0.0`.
- `packages/`: `agent-runtime`, `code-map`, `llm-providers`.
- Freebuff Desktop / Electron source: not present in the repository tree as of Dec 15, 2026.
- Candidate places for upstream asks: CLI entry and flags in `freebuff/cli` and `cli/`; agent runtime in `packages/agent-runtime` and `agents/`. A deeper code survey is task T142. Local build feasibility (Bun, Docker, `.env.local`) has not been tested on this PC.

## Upstream asks (for T122)

1. Supported multi-window, multi-account mode: let one install run several signed-in windows, each with its own data folder and session. Today Bufferx uses separate `--user-data-dir` copies, which works but is unofficial.
2. Account label in the window title or a documented local title source. Today the tile labels come from Bufferx's own map.
3. Open-project deep link or CLI flag: focus a project in a chosen profile window from a launcher.
4. Linux desktop build. Bufferx needs it for the Omarchy PC.
5. Documented local read-only API for state: version, profile, project, port, login state, session list. No prompt or inference endpoints needed.
6. Per-profile opt-out from auto-update, or an updater that respects `--user-data-dir`.
7. Published guidance for launchers that start several copies for different people on one PC: what is allowed, what triggers device checks, how to avoid false flags.
8. Written answer on cross-person PC sharing: one person's own account and own project, on another person's PC, with the PC owner's grant (Q12).

## Draft email (send yourself; T118 and T122)

To: support@freebuff.com
Subject: Questions about a local multi-profile launcher for separate people on shared PCs

Hello Freebuff team,

I am building Bufferx, a free local launcher and panel for Windows PCs shared by several people (roommates and family), each with their own Freebuff account. It does not call your servers; only the official app talks to Freebuff. It starts the official Freebuff desktop app with separate `--user-data-dir` folders and separate state files, one per person's account, shows state and logs, tilts and arranges the real app windows, and stops sessions. A human starts every session and types every prompt in the official app. We do not automate prompts, call inference endpoints, or modify the desktop app.

I want to stay within your Terms and would value your written guidance:
1. Is launching the official desktop app once per account with separate data folders, for different people who each have one free account on one shared PC, acceptable?
2. Is it acceptable for a person to use their own account and their own project on a friend's PC, with the PC owner's permission and with the friend using their own account too? (We will keep this feature off until you confirm.)
3. Does the desktop app support any documented local hooks for state or launch that a launcher should use?
4. Is the desktop app source available, or would you accept upstream contributions for multi-window support, a project deep link, a Linux desktop build, or per-profile auto-update control?
5. Any advice to avoid false device-sharing flags when several people use one PC?

Thank you for your time and for Freebuff.

[Your name]

## Guardrails review checklist (use before any Freebuff-related feature)

- [ ] No inference endpoint, no local orchestrator prompt POST, no WebSocket prompt send.
- [ ] No synthetic keyboard, mouse or clipboard input into Freebuff.
- [ ] No auto-start, scheduled start or unattended queue.
- [ ] No account creation, rotation or lending.
- [ ] No binary patch, decompile, injection or telemetry change.
- [ ] Only documented flags and the official mobile app.
- [ ] Sharing features are behind the written-answer gate (FR-F14).
- [ ] SPEC 5.1 updated if the Terms or Freebuff's answer changes.

## Sources

- GitHub repository: https://github.com/CodebuffAI/freebuff (read Dec 15, 2026). `freebuff/` README says MIT; root says Apache-2.0; `packages/` lists agent-runtime, code-map, llm-providers.
- Trust page: https://freebuff.com/trust (snippet read Dec 15, 2026).
- Terms: https://freebuff.com/terms-of-service (updated Nov 25, 2026, effective Dec 26, 2026) and https://freebuff.ai/terms-of-service (last updated Sept 2, 2026).
- README mobile apps and desktop worktrees: repo root README (read Dec 15, 2026).
