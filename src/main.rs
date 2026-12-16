//! fbx: run several isolated Freebuff instances from one machine.

use fbx::{agent, archive_transfer, audit, copy_archive, copy_guard, copies, delta_transfer, direct_transfer, discover, files, git_transfer, hooks, hub_snapshot, jobs, launch, limits, live_copy, local_edit, lock, metrics, migrate, needs, network, packaging, policy, probe, proc, recap, router, server, store, tasks, tools, transfer_plan, transfer_source, transfer_speed, transfer_verify, waiting_list, where_engine};
use std::path::PathBuf;
use std::process::exit;
use std::time::Instant;

const DEFAULT_MAX: usize = 4;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        None => easy_panel(),
        Some("help") | Some("-h") | Some("--help") => {
            usage();
            0
        }
        Some("add") => cmd_add(&args[1..]),
        Some("ls") | Some("list") | Some("ps") => cmd_ls(),
        Some("start") => cmd_start(&args[1..]),
        Some("up") => cmd_up(&args[1..]),
        Some("stop") => cmd_stop(&args[1..]),
        Some("down") => cmd_down(&args[1..]),
        Some("restart") => cmd_restart(&args[1..]),
        Some("logs") => cmd_logs(&args[1..]),
        Some("rm") | Some("remove") => cmd_rm(&args[1..]),
        Some("unlock") => cmd_unlock(&args[1..]),
        Some("doctor") => cmd_doctor(),
        Some("discover") => cmd_discover(&args[1..]),
        Some("projects") => cmd_projects(&args[1..]),
        Some("copies") => cmd_copies(&args[1..]),
        Some("plan") | Some("transfer-plan") => cmd_plan(&args[1..]),
        Some("transfer-git") | Some("transfergit") => cmd_transfer_git(&args[1..]),
        Some("transfer-archive") | Some("transferarchive") => cmd_transfer_archive(&args[1..]),
        Some("transfer-delta") | Some("transferdelta") => cmd_transfer_delta(&args[1..]),
        Some("verify-transfer") | Some("verifytransfer") | Some("transfer-verify") | Some("transferverify") => cmd_verify_transfer(&args[1..]),
        Some("transfer-source") | Some("transfersource") | Some("source-keep") | Some("sourcekeep") => cmd_transfer_source(&args[1..]),
        Some("transfer-direct") | Some("transferdirect") => cmd_transfer_direct(&args[1..]),
        Some("snapshot") | Some("snapshots") => cmd_snapshot(&args[1..]),
        Some("speed") | Some("transfer-speed") => cmd_speed(&args[1..]),
        Some("live-copy") | Some("copy-record") => cmd_live_copy(&args[1..]),
        Some("copy-guard") | Some("guard") => cmd_copy_guard(&args[1..]),
        Some("local-edit") | Some("localedit") | Some("local_edit") => cmd_local_edit(&args[1..]),
        Some("policy") => cmd_policy(&args[1..]),
        Some("tools") => cmd_tools(&args[1..]),
        Some("hooks") | Some("hook") => cmd_hooks(&args[1..]),
        Some("needs") => cmd_needs(&args[1..]),
        Some("where") => cmd_where(&args[1..]),
        Some("route") => cmd_route(&args[1..]),
        Some("waiting") | Some("queue") => cmd_waiting(&args[1..]),
        Some("task") | Some("tasks") => cmd_task(&args[1..]),
        Some("probe") => cmd_probe(&args[1..]),
        Some("panel") => cmd_panel(&args[1..]),
        Some("serve") => cmd_serve(&args[1..]),
        Some("agent") => cmd_agent(&args[1..]),
        Some("files") => cmd_files(&args[1..]),
        Some("net") | Some("network") => cmd_net(&args[1..]),
        Some("pcs") => cmd_pcs(&args[1..]),
        Some("pair") => cmd_pair(&args[1..]),
        Some("job") | Some("jobs") => cmd_job(&args[1..]),
        Some("label") => cmd_label(&args[1..]),
        Some("health") => cmd_health(),
        Some("migrate") => cmd_migrate(&args[1..]),
        Some("recap") => cmd_recap(&args[1..]),
        Some("audit") => cmd_audit(&args[1..]),
        Some("package") | Some("pkg") => cmd_package(&args[1..]),
        Some("bench") => cmd_bench(),
        Some(other) => {
            eprintln!("unknown command: {}\n", other);
            usage();
            2
        }
    }
}

fn usage() {
    println!(
        "fbx - run several isolated Freebuff instances from one machine

Easy start:
  Double-click fbx.exe (or Start Bufferx.cmd). With no command, fbx starts
  the panel on your home network, opens the simple Home screen in your browser,
  and reuses the saved login link when the panel is already running.
  fbx help                           show this full command list

Usage:
  fbx add <name> [--label \"text\"]   create a profile (one account)
  fbx ls                             list profiles and their state
  fbx start <name> [--timeout N]     start one copy and wait for ready
  fbx up [name...] [--timeout N] [--force]
                                     start several profiles at once
  fbx stop <name>                    stop one copy and its child processes
  fbx down [name...]                 stop several profiles at once
  fbx bench                          time the hot paths
  fbx restart <name>                 stop then start
  fbx logs <name> [-n N]             show the tail of the log
  fbx rm <name> [--force]            delete a stopped profile
  fbx unlock <name>                  clear folder locks for allowed projects in a profile's state
  fbx unlock main [--all] [--project <path>]
                                     clear folder locks in the main app's state
                                     (default: this project folder only)
  fbx doctor                         show paths, exe, limits
  fbx discover [--json] [--dry-run]  read the PC, accounts, projects and locks
  fbx projects [--json]              list projects with policy, account, copies and home PC
  fbx copies [project] [--json]      list project copies: PC, path, size, git state, home or archived
  fbx plan <project> [--from PC] [--to PC] [--mode move|copy] [--json]
                                     show the transfer plan before any byte moves
  fbx transfer-git <project> [--from <path>] --to <path> [--apply] [--json]
                                     dry run or apply a Git bundle + working tree sync with excludes
  fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply] [--json]
                                     dry run or apply a zip/7z archive with excludes and checksums
  fbx transfer-delta <project> [--from <path>] --to <path> [--apply] [--json]
                                     copy once, then send only new or changed files with checksums
  fbx verify-transfer <project> [--from <path>] --to <path> [--from-pc PC] [--to-pc PC] [--no-archive] [--json]
                                     check file count, SHA-256 checksums, git fsck and open test;
                                     after a pass, make the verified copy home and archive the old copy
  fbx transfer-source explain <move|copy> [--json]
                                     plain words: what happens to the source and when it can go
  fbx transfer-source list [--json]  list kept-source records, state and delete rule
  fbx transfer-source keep <project> [--from <path>] --to <path> [--mode move|copy] [--method M]
                                     verify the target and record the kept source (profiles, logins and secrets excluded)
  fbx transfer-source delete-source <id> --confirm-source-delete [--json]
                                     delete only transferred files from the source after verify and your explicit yes
  fbx transfer-source rollback <id> [--json]
                                     one-click rollback: source home again, target archived (restores deleted files from target)
  fbx transfer-direct send <project> --file <path> --to <pc> [--url URL] [--token T] [--json]
  fbx transfer-direct list|stop <id>|resume <id> [--url URL] [--token T] [--json]
                                     direct PC-to-PC pull over HTTP: resumable, progress and stop
  fbx snapshot pack <project> [--hub DIR] [--id ID] [--json]
                                     pack a hub workspace snapshot (git bundle + tree, or deterministic tar)
  fbx snapshot verify <id> [--hub DIR] [--json]
                                     check workspace files and payload against manifest checksums
  fbx snapshot return <id> [--hub DIR] [--json]
                                     build a return patch from the hub workspace (home copy unchanged)
  fbx snapshot apply <id> [--hub DIR] [--json]
                                     accept a pending return patch into the home copy (never deletes)
  fbx snapshot discard <id> [--hub DIR] [--json]
                                     discard the return patch and hub workspace (home copy unchanged)
  fbx snapshot map <id> <hub-path> [--hub DIR] [--json]
                                     map a hub workspace path back to the local home path
  fbx speed [--probe] [--size MB] [--json]
                                     show the learned transfer speed or run a 20 MB local probe
  fbx speed record --bytes N --seconds S [--project P] [--estimate MB/s]
                                     record a real transfer and show estimate vs actual
  fbx live-copy [list] [--json]
                                     list live copy records: home PC, copies, writer lock, last synced
  fbx live-copy <project> [--json]
                                     show one live copy record and its writer lock
  fbx live-copy <project> home <PC> [--path PATH]
                                     set the home copy; other copies become archived
  fbx live-copy <project> add-copy <PC> <PATH>
                                     record another copy (archived unless it is home)
  fbx live-copy <project> lock <holder> [--kind session|editor|transfer|writer|sync|desk] [--pc PC] [--ttl SECS]
                                     take the writer lock on the home copy; names the holder
  fbx live-copy <project> release <holder>
                                     release the writer lock (only the holder can)
  fbx live-copy <project> writable --pc PC [--path PATH] [--holder NAME]
                                     check if this copy may be written now
  fbx live-copy <project> synced [--at UNIX_TIME]
                                     record the last synced time
  fbx copy-guard <project> [open|write|transfer] [--pc PC] [--path PATH] [--holder NAME] [--json]
                                     check live copy lock, offline home PC and read-only options
  fbx local-edit <project> [status|checkout|sync|cancel|run-check] [--holder NAME]
                     [--checkout-pc PC] [--checkout-path PATH] [--ttl SECS] [--json]
                                     local edit checkout, visible sync-back state and guarded sync
  fbx live-copy <project> open [PC] [PATH] [--read-only] [--holder NAME] [--json]
                                     open a copy: archived copies warn and offer read-only or move home here
  fbx live-copy <project> move-home <PC> <PATH> [--json]
                                     make an archived copy home; the old home copy becomes archived
  fbx policy <project> [--json]      show one project's policy (name, id or path)
  fbx policy <project> exclusive [account]
                                     lock the project to one account (default: its locked account)
  fbx policy <project> shared [account,...]
                                     share with an allow-list (no accounts = all accounts)
  fbx tools [--refresh] [--json]    scan installed tools, OS, RAM and disk; store the scan with time
  fbx hooks [--json]                 list supported Freebuff hooks with source and checked date
  fbx hooks --check [--json]         compare the app signature/version; exit 1 when a recheck is due
  fbx hooks --confirm                record a fresh check after a Freebuff app update
  fbx hooks --disable <id> --reason TEXT | --enable <id>
                                     turn off only one broken hook's feature
  fbx needs <project> [--json]       show detected and manual project needs
  fbx needs <project> add <tool>     add a required tool
  fbx needs <project> remove <tool>  remove a detected or added tool
  fbx needs <project> set <field> <value>
                                     set gpu on|off, os, ram, disk or notes (GB)
  fbx needs <project> clear <field>  clear gpu, os, ram, disk or notes
  fbx needs <project> version <tool> <version>
  fbx needs <project> remove-version <tool>
  fbx needs <project> action <action> gpu on|off
  fbx needs <project> action <action> add <tool> | remove <tool>
  fbx needs <project> action <action> notes <text> | clear
  fbx where <project> [--action <action>] [--json]
                                     suggest the best PC for a project and action, with reasons
  fbx route <project|task-id> [--account ACCOUNT] [--action <action>] [--json]
                                     route a task to a PC with allowed account, tools and free copy slot
  fbx task create <project> --account <account> [--action start|edit|build|test|run|render]
                           [--note TEXT] [--json]
                                     create a visible task; Where suggests a PC before any files move
  fbx task list [--json]             list tasks with state, suggestion and note
  fbx task show <id> [--json]        show one task
  fbx task start <id> --confirm-human [--pc PC] [--job J003] [--json]
                                     record your start by hand (Bufferx never starts Freebuff or prompts)
  fbx task cancel <id> [--json]      mark a task cancelled
  fbx waiting [--json]               one waiting list across PCs: cap per PC, ready or waiting tasks
  fbx probe [--json]                 run a real probe on this PC: tool versions, login state, GPU
  fbx panel [--port 8787] [--lan] [--bind 127.0.0.1 --token T] [--tags rust,node] [--open]
                                     start the rich web panel + coordinator (local worker)
                                     --lan binds 0.0.0.0 and reuses/creates a saved token
                                     --open opens the panel link in your browser when ready
  fbx serve [coordinator] [panel options]
                                     same as fbx panel: one binary runs agent or coordinator
  fbx serve agent [--coord http://PC:8787] [--id NAME] [--name NAME]
                  [--tags rust,node] [--token T] [--join-token J] [--scan] [--root DIR]
                                     same as fbx agent: join a panel as a worker
  fbx agent [--coord http://PC:8787] [--id NAME] [--name NAME] [--tags rust,node] [--token T]
            [--join-token J] [--scan]
                                     join another PC's panel as a paired worker
  fbx files scan [folder...]         map files on this PC (default: its projects)
  fbx files find <text>              search files across all mapped PCs
  fbx net [--scan] [--json] [--ping IP]
                                     show PCs and phones on this network
  fbx pcs [--json] [--url URL] [--token T]
                                     one list of every PC on the panel: state, copies, sizes, last sync
  fbx pair [list] [--json] [--url URL] [--token T]
                                     show paired PCs and open join tokens
  fbx pair token [--ttl SECS] [--json]
                                     make a one-time join token for another PC
  fbx pair revoke <pc> [--json]
                                     revoke a paired PC; its token is refused and it drops from the PC list
  fbx job add <command> [--title T] [--target auto|PC] [--require rust] [--root DIR]
              [--send-files] [--url http://127.0.0.1:8787] [--token T]
                                     queue a human-started job on the panel
  fbx migrate [--json]               show what is left to move the Freebuff workflow into Bufferx
  fbx recap [--json] [--md FILE|-] [--html FILE|-] [--note TEXT [--tag TAG]]
                                     show today, last session and this week; add a note; export a share page
  fbx label <name> <text>            rename a profile label
  fbx audit [--tail N] [--kind K] [--json] [--export FILE|-] [--force]
                                     show or export the readable audit log
  fbx package zip [--out FILE] [--bin-dir DIR] [--root DIR] [--force] [--json]
                                     make a portable zip (fbx.exe, fbx-board.exe, README, NEW-USER, SPEC)
  fbx package startup [--exe PATH] [--workdir DIR] [--startup-dir DIR] [--remove] [--json]
                                     add or remove a Startup shortcut for the LAN panel (no admin)
  fbx package uninstall [--dir DIR] [--startup-dir DIR] [--yes] [--json]
                                     remove program files and the shortcut; keep projects, profiles and data
  fbx health                         profile health check in one screen

Notes:
  fbx up with no names starts every profile, in parallel.
  fbx start clears folder locks in that profile's state before launch.
  If you switch accounts inside a running window, run: fbx restart <name>

Env:
  FBX_PROFILES   folder for profiles (default ./profiles)
  FBX_MAX        max running copies (default {})
  FBX_DISK_FLOOR_GB  free disk floor before start (default 5, 0 disables)
  FBX_MEM_WARN_GB     low memory warning floor in GB (default 2)
  FREEBUFF_EXE   full path to Freebuff.exe
  FBX_TIMEOUT    ready timeout in seconds (default 180)
  FBX_HUB_DIR    folder for hub snapshots (default <config>/hub)",
        DEFAULT_MAX
    );
}

fn max_copies() -> usize {
    std::env::var("FBX_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_MAX)
}

fn timeout_secs() -> u64 {
    std::env::var("FBX_TIMEOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(180)
}

fn cmd_add(args: &[String]) -> i32 {
    let mut name: Option<String> = None;
    let mut label = String::new();
    let mut email = String::new();
    let mut person = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--label" | "-l" => {
                i += 1;
                if i < args.len() {
                    label = args[i].clone();
                }
            }
            "--email" => {
                i += 1;
                if i < args.len() {
                    email = args[i].clone();
                }
            }
            "--person" => {
                i += 1;
                if i < args.len() {
                    person = args[i].clone();
                }
            }
            other if name.is_none() => name = Some(other.to_string()),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }

    let id = match name {
        Some(v) => v,
        None => {
            eprintln!("usage: fbx add <name> [--label \"text\"]");
            return 2;
        }
    };
    if !store::valid_id(&id) {
        eprintln!("name must be letters, digits, dot, dash or underscore: {}", id);
        return 2;
    }
    if store::exists(&id) {
        eprintln!("profile already exists: {}", id);
        return 1;
    }

    let profile = store::Profile {
        id: id.clone(),
        label: if label.is_empty() { id.clone() } else { label },
        note: String::new(),
        created: store::now(),
        args: Vec::new(),
        last_started: 0,
        email,
        person,
    };
    if let Err(e) = store::save(&profile) {
        eprintln!("{}", e);
        return 1;
    }
    println!("created profile {}", id);
    println!("folder: {}", store::dir(&id).display());
    println!("next:   fbx start {}", id);
    0
}

fn cmd_ls() -> i32 {
    let list = match store::list() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if list.is_empty() {
        println!("no profiles yet. create one: fbx add work");
        return 0;
    }

    // One process table scan for every running profile.
    let mut rows: Vec<(store::Profile, Option<store::RunState>)> = Vec::new();
    for p in list {
        let rs = match store::read_run(&p.id) {
            Some(rs) if proc::alive(rs.pid) => Some(rs),
            _ => {
                store::clear_run(&p.id);
                None
            }
        };
        rows.push((p, rs));
    }
    let pids: Vec<u32> = rows
        .iter()
        .filter_map(|(_, rs)| rs.as_ref().map(|r| r.pid))
        .collect();
    let mems = proc::tree_memory_many(&pids);

    println!(
        "{:<14} {:<9} {:<7} {:<6} {:<9} {}",
        "NAME", "STATE", "PID", "PORT", "UPTIME", "MEM"
    );
    let mut mi = 0;
    for (p, rs) in rows {
        match rs {
            Some(rs) => {
                println!(
                    "{:<14} {:<9} {:<7} {:<6} {:<9} {}",
                    p.id,
                    "running",
                    rs.pid,
                    rs.port.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                    uptime(rs.started),
                    mb(mems[mi])
                );
                mi += 1;
            }
            None => println!(
                "{:<14} {:<9} {:<7} {:<6} {:<9} {}",
                p.id, "stopped", "-", "-", "-", "-"
            ),
        }
    }
    0
}

fn cmd_start(args: &[String]) -> i32 {
    let mut name: Option<String> = None;
    let mut timeout = timeout_secs();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--timeout" | "-t" => {
                i += 1;
                if i < args.len() {
                    timeout = args[i].parse().unwrap_or(timeout);
                }
            }
            "--force" | "-f" => force = true,
            other if name.is_none() => name = Some(other.to_string()),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }

    let id = match name {
        Some(v) => v,
        None => {
            eprintln!("usage: fbx start <name> [--timeout N]");
            return 2;
        }
    };
    let profile = match store::load(&id) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };

    if let Some(rs) = store::read_run(&id) {
        if proc::alive(rs.pid) {
            println!("{} is already running (pid {})", id, rs.pid);
            return 0;
        }
    }

    let running = launch::running().len();
    let cap = max_copies();
    if running >= cap && !force {
        eprintln!(
            "already {} copies running (cap {}). stop one or use --force.",
            running, cap
        );
        return 1;
    }

    println!("starting {} ...", id);
    match launch::start_with_options(&profile, timeout, true, force) {
        Ok(rs) => {
            println!(
                "{} is ready: pid {}, port {}, folders under {}",
                id,
                rs.pid,
                rs.port.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                store::dir(&id).display()
            );
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_up(args: &[String]) -> i32 {
    let mut names: Vec<String> = Vec::new();
    let mut timeout = timeout_secs();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--timeout" | "-t" => {
                i += 1;
                if i < args.len() {
                    timeout = args[i].parse().unwrap_or(timeout);
                }
            }
            "--force" | "-f" => force = true,
            other if !other.starts_with('-') => {
                if !names.iter().any(|n| n == other) {
                    names.push(other.to_string());
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }

    let list = if names.is_empty() {
        match store::list() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    } else {
        let mut out = Vec::new();
        for n in &names {
            match store::load(n) {
                Ok(p) => out.push(p),
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            }
        }
        out
    };
    if list.is_empty() {
        eprintln!("no profiles yet. create one: fbx add work");
        return 1;
    }

    let running_ids: Vec<String> = launch::running().into_iter().map(|(id, _)| id).collect();
    let mut to_start = Vec::new();
    let mut already = Vec::new();
    for p in list {
        if running_ids.contains(&p.id) {
            already.push(p.id);
        } else {
            to_start.push(p);
        }
    }
    for id in &already {
        println!("{:<14} already running", id);
    }
    if to_start.is_empty() {
        println!("nothing to start");
        return 0;
    }

    let cap = max_copies();
    if running_ids.len() + to_start.len() > cap && !force {
        eprintln!(
            "{} running + {} to start is over the cap of {}. stop one or use --force.",
            running_ids.len(),
            to_start.len(),
            cap
        );
        return 1;
    }

    match limits::preflight(force) {
        Ok(warnings) => {
            for w in &warnings {
                eprintln!("{}", w);
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    }

    let t0 = Instant::now();
    let mut handles = Vec::new();
    for p in to_start {
        let id = p.id.clone();
        handles.push(std::thread::spawn(move || {
            let t = Instant::now();
            let r = launch::start_with_options(&p, timeout, false, force);
            (id, r, t.elapsed())
        }));
    }
    let mut ok = 0;
    let mut fail = 0;
    for h in handles {
        match h.join() {
            Ok((id, Ok(rs), d)) => {
                ok += 1;
                println!(
                    "{:<14} ready   pid {:<7} port {:<6} {:.1}s",
                    id,
                    rs.pid,
                    rs.port.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                    d.as_secs_f32()
                );
            }
            Ok((id, Err(e), d)) => {
                fail += 1;
                println!("{:<14} FAILED  {:.1}s", id, d.as_secs_f32());
                eprintln!("{}", e);
            }
            Err(_) => {
                fail += 1;
                eprintln!("a start thread panicked");
            }
        }
    }
    println!(
        "{} ready, {} failed in {:.1}s",
        ok,
        fail,
        t0.elapsed().as_secs_f32()
    );
    if fail > 0 { 1 } else { 0 }
}

fn cmd_down(args: &[String]) -> i32 {
    let names: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .cloned()
        .collect();
    let ids: Vec<String> = if names.is_empty() {
        launch::running().into_iter().map(|(id, _)| id).collect()
    } else {
        names
    };
    if ids.is_empty() {
        println!("nothing is running");
        return 0;
    }

    let t0 = Instant::now();
    let mut handles = Vec::new();
    for id in ids {
        handles.push(std::thread::spawn(move || {
            let r = launch::stop(&id);
            (id, r)
        }));
    }
    let mut ok_count = 0;
    let mut fail = 0;
    for h in handles {
        match h.join() {
            Ok((id, Ok(msg))) => {
                ok_count += 1;
                println!("{:<14} {}", id, msg);
            }
            Ok((id, Err(e))) => {
                fail += 1;
                eprintln!("{}: {}", id, e);
            }
            Err(_) => {
                fail += 1;
                eprintln!("a stop thread panicked");
            }
        }
    }
    audit::log(
        audit::AuditKind::StopAll,
        "local",
        if fail == 0 { audit::AuditResult::Ok } else { audit::AuditResult::Error },
        &format!("stopped {} profile(s), {} failed (fbx down)", ok_count, fail),
    );
    println!("done in {:.1}s", t0.elapsed().as_secs_f32());
    if fail > 0 { 1 } else { 0 }
}

fn cmd_stop(args: &[String]) -> i32 {
    let id = match args.first() {
        Some(v) => v.clone(),
        None => {
            eprintln!("usage: fbx stop <name>");
            return 2;
        }
    };
    match launch::stop(&id) {
        Ok(msg) => {
            println!("{}: {}", id, msg);
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_restart(args: &[String]) -> i32 {
    let id = match args.first() {
        Some(v) => v.clone(),
        None => {
            eprintln!("usage: fbx restart <name>");
            return 2;
        }
    };
    if let Err(e) = launch::stop(&id) {
        eprintln!("{}", e);
        return 1;
    }
    println!("{}: stopped, starting again", id);
    cmd_start(&[id])
}

fn cmd_logs(args: &[String]) -> i32 {
    let mut id: Option<String> = None;
    let mut n = 40usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-n" | "--lines" => {
                i += 1;
                if i < args.len() {
                    n = args[i].parse().unwrap_or(n);
                }
            }
            other if id.is_none() => id = Some(other.to_string()),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let id = match id {
        Some(v) => v,
        None => {
            eprintln!("usage: fbx logs <name> [-n N]");
            return 2;
        }
    };
    let text = launch::tail(&id, n);
    if text.is_empty() {
        println!("{}: no log yet", id);
    } else {
        println!("{}", text);
    }
    0
}

fn cmd_rm(args: &[String]) -> i32 {
    let mut id: Option<String> = None;
    let mut force = false;
    for a in args {
        match a.as_str() {
            "--force" | "-f" => force = true,
            other if id.is_none() => id = Some(other.to_string()),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let id = match id {
        Some(v) => v,
        None => {
            eprintln!("usage: fbx rm <name> [--force]");
            return 2;
        }
    };
    if !store::exists(&id) {
        eprintln!("no such profile: {}", id);
        return 1;
    }
    if let Some(rs) = store::read_run(&id) {
        if proc::alive(rs.pid) {
            if !force {
                eprintln!("{} is running (pid {}). stop it first or use --force.", id, rs.pid);
                return 1;
            }
            let _ = launch::stop(&id);
        }
    }
    match std::fs::remove_dir_all(store::dir(&id)) {
        Ok(_) => {
            audit::log(
                audit::AuditKind::Delete,
                "local",
                audit::AuditResult::Ok,
                &format!("profile {} removed", id),
            );
            println!("removed {}", id);
            0
        }
        Err(e) => {
            audit::log(
                audit::AuditKind::Delete,
                "local",
                audit::AuditResult::Error,
                &format!("profile {}: {}", id, e),
            );
            eprintln!("cannot remove {}: {}", store::dir(&id).display(), e);
            1
        }
    }
}

fn cmd_unlock(args: &[String]) -> i32 {
    let target = match args.first() {
        Some(t) => t.as_str(),
        None => {
            eprintln!("usage: fbx unlock <profile>\n       fbx unlock main [--all] [--project <path>]");
            return 2;
        }
    };

    if target == "main" {
        let mut all = false;
        let mut projects: Vec<String> = Vec::new();
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--all" => all = true,
                "--project" | "-p" => {
                    i += 1;
                    if i < args.len() {
                        projects.push(args[i].clone());
                    } else {
                        eprintln!("--project needs a path");
                        return 2;
                    }
                }
                other => {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
            }
            i += 1;
        }
        let path = match lock::main_state_path() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let only: Option<Vec<String>> = if all {
            None
        } else {
            if projects.is_empty() {
                match std::env::current_dir() {
                    Ok(d) => projects.push(d.display().to_string()),
                    Err(e) => {
                        eprintln!("cannot read the current folder: {}", e);
                        return 1;
                    }
                }
            }
            Some(projects)
        };
        return run_unlock(&path, only.as_deref(), true);
    }

    if !store::exists(target) {
        eprintln!(
            "no such profile: {}\n(for the main app use: fbx unlock main)",
            target
        );
        return 1;
    }
    let path = store::state_file(target);
    let allowed = policy::allowed_unlock_paths(&path);
    if allowed.is_empty() {
        println!("state file: {}", path.display());
        println!("no allowed project folders; nothing to unlock");
        return 0;
    }
    run_unlock(&path, Some(&allowed), false)
}

fn run_unlock(path: &std::path::Path, only: Option<&[String]>, main_app: bool) -> i32 {
    println!("state file: {}", path.display());
    match lock::unlock_state_file(path, only) {
        Ok(rep) => {
            if rep.wrote {
                audit::log(
                    audit::AuditKind::Unlock,
                    "local",
                    audit::AuditResult::Ok,
                    &format!(
                        "unlocked {} folder(s), removed {} field(s) in {}",
                        rep.entries_cleared,
                        rep.fields_removed,
                        path.display()
                    ),
                );
                println!("folders unlocked : {}", rep.entries_cleared);
                println!("fields removed   : {}", rep.fields_removed);
                if rep.removed_cleared > 0 {
                    println!("folders re-opened : {}", rep.removed_cleared);
                }
                if let Some(b) = rep.backup {
                    println!("backup           : {}", b.display());
                }
                if main_app {
                    println!("note: if the main Freebuff app is open, it can write the lock back.");
                    println!("      Run this again after the app is closed, or right before you sign in");
                    println!("      with another account.");
                }
            } else {
                println!("no folder lock found; nothing to change");
            }
            0
        }
        Err(e) => {
            audit::log(
                audit::AuditKind::Unlock,
                "local",
                audit::AuditResult::Error,
                &format!("{}: {}", path.display(), e),
            );
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_audit(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut tail: Option<usize> = None;
    let mut export: Option<String> = None;
    let mut kind: Option<String> = None;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--force" | "-f" => force = true,
            "--tail" | "-n" => {
                i += 1;
                let n = args.get(i).and_then(|v| v.parse::<usize>().ok());
                match n {
                    Some(v) => tail = Some(v),
                    None => {
                        eprintln!("--tail needs a number");
                        return 2;
                    }
                }
            }
            "--export" | "-o" => {
                i += 1;
                match args.get(i) {
                    Some(v) => export = Some(v.clone()),
                    None => {
                        eprintln!("--export needs a file path or -");
                        return 2;
                    }
                }
            }
            "--kind" => {
                i += 1;
                match args.get(i) {
                    Some(v) => kind = Some(v.trim().to_lowercase().replace(' ', "_")),
                    None => {
                        eprintln!("--kind needs a name");
                        return 2;
                    }
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let mut events = audit::load();
    if let Some(k) = &kind {
        events.retain(|e| e.kind.as_str() == k);
    }
    if let Some(n) = tail {
        if events.len() > n {
            let skip = events.len() - n;
            events = events[skip..].to_vec();
        }
    }
    let text = if json_out {
        match audit::export_json(&events) {
            Ok(mut s) => {
                s.push('\n');
                s
            }
            Err(e) => {
                eprintln!("cannot format audit log: {}", e);
                return 1;
            }
        }
    } else {
        audit::export_text(&events)
    };
    let Some(dest) = export else {
        if events.is_empty() && !json_out {
            println!("audit log is empty: {}", audit::audit_file().display());
        } else {
            print!("{}", text);
        }
        return 0;
    };
    if dest == "-" {
        print!("{}", text);
        return 0;
    }
    let path = std::path::Path::new(&dest);
    if let Err(e) = audit::validate_export_path(path, force) {
        eprintln!("{}", e);
        return 1;
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!("cannot create {}: {}", parent.display(), e);
                return 1;
            }
        }
    }
    match std::fs::write(path, &text) {
        Ok(_) => {
            println!("Wrote {} audit line(s) to {}", events.len(), path.display());
            0
        }
        Err(e) => {
            eprintln!("cannot write {}: {}", path.display(), e);
            1
        }
    }
}

fn package_usage() {
    println!(
        "Usage:
  fbx package zip [--out FILE] [--bin-dir DIR] [--root DIR] [--force] [--json]
  fbx package startup [--exe PATH] [--workdir DIR] [--startup-dir DIR] [--remove] [--json]
  fbx package uninstall [--dir DIR] [--startup-dir DIR] [--yes] [--json]

zip: make a portable zip with fbx.exe, fbx-board.exe, README.md, docs/NEW-USER.md and docs/SPEC.md.
startup: add or remove a Startup shortcut for the LAN panel (panel --lan --port 8788); no admin needed.
uninstall: remove program files and the startup shortcut only; projects, profiles and fbx data stay."
    );
}

fn cmd_package(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("zip") => cmd_package_zip(&args[1..]),
        Some("startup") | Some("shortcut") => cmd_package_startup(&args[1..]),
        Some("uninstall") | Some("remove") => cmd_package_uninstall(&args[1..]),
        _ => {
            package_usage();
            2
        }
    }
}

fn cmd_package_zip(args: &[String]) -> i32 {
    let mut out: Option<String> = None;
    let mut bin_dir: Option<String> = None;
    let mut root: Option<String> = None;
    let mut force = false;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                match args.get(i) {
                    Some(v) => out = Some(v.clone()),
                    None => {
                        eprintln!("--out needs a file path");
                        return 2;
                    }
                }
            }
            "--bin-dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => bin_dir = Some(v.clone()),
                    None => {
                        eprintln!("--bin-dir needs a folder");
                        return 2;
                    }
                }
            }
            "--root" => {
                i += 1;
                match args.get(i) {
                    Some(v) => root = Some(v.clone()),
                    None => {
                        eprintln!("--root needs the Bufferx folder");
                        return 2;
                    }
                }
            }
            "--force" | "-f" => force = true,
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let out_path = out
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("bufferx-portable.zip"));
    let bin_path = bin_dir
        .map(PathBuf::from)
        .unwrap_or_else(packaging::default_bin_dir);
    let root_path = root.map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    });
    match packaging::build_portable_zip(&out_path, &bin_path, &root_path, force) {
        Ok(rep) => {
            if json_out {
                let files: Vec<serde_json::Value> = rep
                    .files
                    .iter()
                    .map(|f| serde_json::json!({"name": f.name, "bytes": f.bytes}))
                    .collect();
                println!(
                    "{}",
                    serde_json::json!({"ok": true, "out": rep.out, "bytes": rep.bytes, "files": files})
                );
            } else {
                println!("Portable zip: {} ({} bytes)", rep.out, rep.bytes);
                for f in &rep.files {
                    println!("  {} ({} bytes)", f.name, f.bytes);
                }
                println!("No profiles, tokens, logs or board files are in the zip.");
            }
            0
        }
        Err(e) => {
            if json_out {
                println!("{}", serde_json::json!({"ok": false, "error": e}));
            }
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_package_startup(args: &[String]) -> i32 {
    let mut exe: Option<String> = None;
    let mut workdir: Option<String> = None;
    let mut startup: Option<String> = None;
    let mut remove = false;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--exe" => {
                i += 1;
                match args.get(i) {
                    Some(v) => exe = Some(v.clone()),
                    None => {
                        eprintln!("--exe needs the path to fbx.exe");
                        return 2;
                    }
                }
            }
            "--workdir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => workdir = Some(v.clone()),
                    None => {
                        eprintln!("--workdir needs a folder");
                        return 2;
                    }
                }
            }
            "--startup-dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => startup = Some(v.clone()),
                    None => {
                        eprintln!("--startup-dir needs a folder");
                        return 2;
                    }
                }
            }
            "--remove" => remove = true,
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let startup_dir = match startup.map(PathBuf::from).or_else(|| packaging::startup_dir().ok()) {
        Some(p) => p,
        None => {
            let msg = packaging::startup_dir()
                .err()
                .unwrap_or_else(|| "cannot find the Startup folder; pass --startup-dir DIR".to_string());
            if json_out {
                println!("{}", serde_json::json!({"ok": false, "error": msg}));
            }
            eprintln!("{}", msg);
            return 1;
        }
    };
    if remove {
        let path = packaging::shortcut_file(&startup_dir);
        return match packaging::remove_startup_at(&startup_dir) {
            Ok(removed) => {
                if json_out {
                    println!(
                        "{}",
                        serde_json::json!({"ok": true, "removed": removed, "path": path.display().to_string()})
                    );
                } else if removed {
                    println!("Startup shortcut removed: {}", path.display());
                } else {
                    println!("No startup shortcut at {}", path.display());
                }
                0
            }
            Err(e) => {
                if json_out {
                    println!("{}", serde_json::json!({"ok": false, "error": e}));
                }
                eprintln!("{}", e);
                1
            }
        };
    }
    let exe_path = exe
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("fbx.exe"));
    let work_path = workdir.map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    });
    match packaging::install_startup_at(&exe_path, &work_path, &startup_dir) {
        Ok(rep) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "path": rep.path,
                        "target": rep.target,
                        "args": rep.args,
                        "workdir": rep.workdir,
                        "removed": rep.removed
                    })
                );
            } else {
                println!("Startup shortcut: {}", rep.path);
                println!("  target: {}", rep.target);
                println!("  args: {}", rep.args);
                println!("  workdir: {}", rep.workdir);
                println!("The panel starts at sign-in; no admin rights are needed.");
            }
            0
        }
        Err(e) => {
            if json_out {
                println!("{}", serde_json::json!({"ok": false, "error": e}));
            }
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_package_uninstall(args: &[String]) -> i32 {
    let mut dir: Option<String> = None;
    let mut startup: Option<String> = None;
    let mut yes = false;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => dir = Some(v.clone()),
                    None => {
                        eprintln!("--dir needs the Bufferx program folder");
                        return 2;
                    }
                }
            }
            "--startup-dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => startup = Some(v.clone()),
                    None => {
                        eprintln!("--startup-dir needs a folder");
                        return 2;
                    }
                }
            }
            "--yes" | "-y" => yes = true,
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if json_out && !yes {
        eprintln!("--json needs --yes for uninstall");
        return 2;
    }
    let app_dir = dir
        .map(PathBuf::from)
        .unwrap_or_else(packaging::default_bin_dir);
    let startup_dir = match startup.map(PathBuf::from).or_else(|| packaging::startup_dir().ok()) {
        Some(p) => p,
        None => {
            let msg = packaging::startup_dir()
                .err()
                .unwrap_or_else(|| "cannot find the Startup folder; pass --startup-dir DIR".to_string());
            if json_out {
                println!("{}", serde_json::json!({"ok": false, "error": msg}));
            }
            eprintln!("{}", msg);
            return 1;
        }
    };
    if !app_dir.is_dir() {
        let msg = format!(
            "app folder not found: {}; pass --dir DIR",
            app_dir.display()
        );
        if json_out {
            println!("{}", serde_json::json!({"ok": false, "error": msg}));
        }
        eprintln!("{}", msg);
        return 1;
    }
    if !yes {
        let targets = packaging::plan_uninstall(&app_dir, &startup_dir);
        println!("Uninstall Bufferx in {}", app_dir.display());
        for p in &targets.files {
            println!(
                "  {} {}",
                if p.is_file() { "remove" } else { "missing" },
                p.display()
            );
        }
        if targets.startup_present {
            println!("  remove startup shortcut {}", targets.startup.display());
        } else {
            println!("  no startup shortcut at {}", targets.startup.display());
        }
        println!("Kept: profiles/ (logins), project folders, fbx data in the config folder.");
        print!("Remove these program files and the shortcut? [y/N] ");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let ok = std::io::stdin().read_line(&mut line).is_ok()
            && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes");
        if !ok {
            println!("Cancelled; nothing removed.");
            return 0;
        }
    }
    match packaging::uninstall_at(&app_dir, &startup_dir) {
        Ok(rep) => {
            let result = if rep.failed.is_empty() {
                audit::AuditResult::Ok
            } else {
                audit::AuditResult::Error
            };
            let detail = format!(
                "uninstall in {}: removed {} file(s); shortcut removed {}; failed {}",
                rep.app_dir,
                rep.removed.len(),
                rep.startup_removed,
                rep.failed.len()
            );
            audit::log(audit::AuditKind::Delete, "local", result, &detail);
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": rep.failed.is_empty(),
                        "app_dir": rep.app_dir,
                        "startup_dir": rep.startup_dir,
                        "startup_path": rep.startup_path,
                        "removed": rep.removed,
                        "missing": rep.missing,
                        "failed": rep.failed,
                        "startup_removed": rep.startup_removed,
                        "kept": rep.kept
                    })
                );
            } else {
                println!("Uninstall Bufferx in {}", rep.app_dir);
                for r in &rep.removed {
                    println!("  removed: {}", r);
                }
                if rep.startup_removed {
                    println!("  removed startup shortcut: {}", rep.startup_path);
                } else {
                    println!("  startup shortcut: not removed (missing or failed): {}", rep.startup_path);
                }
                for m in &rep.missing {
                    println!("  missing: {}", m);
                }
                for f in &rep.failed {
                    eprintln!("  failed: {}", f);
                }
                println!("  kept: profiles/ (logins), project folders, fbx data in the config folder");
            }
            if rep.failed.is_empty() { 0 } else { 1 }
        }
        Err(e) => {
            audit::log(
                audit::AuditKind::Delete,
                "local",
                audit::AuditResult::Error,
                &format!("uninstall failed: {}", e),
            );
            if json_out {
                println!("{}", serde_json::json!({"ok": false, "error": e}));
            }
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_tools(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut refresh = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            "--refresh" => refresh = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let (scan, refreshed) = if refresh {
        match tools::scan_and_save() {
            Ok(s) => (s, true),
            Err(e) => {
                eprintln!("tool scan failed: {}", e);
                return 1;
            }
        }
    } else {
        match tools::sync() {
            Ok(v) => v,
            Err(_) => match tools::scan_and_save() {
                Ok(s) => (s, true),
                Err(e) => {
                    eprintln!("tool scan failed: {}", e);
                    return 1;
                }
            },
        }
    };
    let now = store::now();
    let age = tools::age_secs(&scan, now);
    let stale = tools::is_stale(&scan, now);
    if json_out {
        let mut v = match serde_json::to_value(&scan) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("cannot format tool scan: {}", e);
                return 1;
            }
        };
        if let Some(obj) = v.as_object_mut() {
            obj.insert("stale".to_string(), serde_json::json!(stale));
            obj.insert("age_secs".to_string(), serde_json::json!(age));
            obj.insert("age_text".to_string(), serde_json::json!(tools::age_text(age)));
        }
        match serde_json::to_string_pretty(&v) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format tool scan: {}", e);
                return 1;
            }
        }
        return 0;
    }
    println!(
        "Tools on {} (scanned {}, {}{}) [{} {}]",
        scan.hostname,
        audit::format_time(scan.scanned_at),
        tools::age_text(age),
        if stale { ", STALE" } else { "" },
        scan.os,
        scan.arch
    );
    if refreshed {
        println!("  refreshed: scan updated");
    }
    if stale {
        println!(
            "  STALE: scan is older than 1 day or empty; run `fbx tools --refresh` to refresh"
        );
    }
    if !scan.cpu.is_empty() {
        println!("  cpu  : {}", scan.cpu);
    }
    println!("  ram  : {:.1} GB total", scan.ram_total_gb);
    println!(
        "  disk : {:.1} GB free of {:.1} GB",
        scan.disk_free_gb, scan.disk_total_gb
    );
    let found = scan.tools.iter().filter(|t| t.found).count();
    println!("  tools: {} of {} found", found, scan.tools.len());
    for t in &scan.tools {
        let state = if t.found { "found" } else { "missing" };
        let path = t.path.as_deref().unwrap_or("");
        if path.is_empty() {
            println!("    {:<11} {}", t.name, state);
        } else {
            println!("    {:<11} {:<7} {}", t.name, state, path);
        }
    }
    println!("  saved: {}", tools::scan_path().display());
    0
}

fn cmd_projects(args: &[String]) -> i32 {
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let d = discover::run();
    if json_out {
        let out = serde_json::json!({
            "pc": d.pc.name,
            "generated": d.generated,
            "projects": d.projects,
            "warnings": d.warnings,
        });
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format projects: {}", e);
                return 1;
            }
        }
        return 0;
    }
    let exclusive = d.projects.iter().filter(|p| p.policy == "exclusive").count();
    let shared = d.projects.iter().filter(|p| p.policy == "shared").count();
    println!(
        "Projects on {}: {} ({} exclusive, {} shared)",
        d.pc.name,
        d.projects.len(),
        exclusive,
        shared
    );
    for p in &d.projects {
        let account = p
            .account_id
            .as_deref()
            .map(|s| s.chars().take(8).collect::<String>())
            .unwrap_or_else(|| "-".to_string());
        let copies = if p.copies.is_empty() {
            "scan".to_string()
        } else {
            p.copies.join(",")
        };
        let home = if p.home_pc.is_empty() { "-" } else { &p.home_pc };
        let missing = if p.exists { "" } else { "  [missing]" };
        let allow = if p.allowed_accounts.is_empty() {
            String::new()
        } else {
            format!("  allow {}", p.allowed_accounts.join(","))
        };
        let need_text = format_needs_line(&p.needs);
        println!(
            "  {:<24} {:<9} acct {:<9} copies {:<10} home {:<12} {}{}{}{}",
            p.name, p.policy, account, copies, home, p.path, missing, allow, need_text
        );
    }
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    0
}

fn cmd_copies(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut key: Option<String> = None;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
    }
    let d = discover::run();
    let maps = files::load_all();
    let local = files::local_pc_id();
    let mut inv = copies::inventory(&d.projects, &maps, &local);
    if let Some(k) = &key {
        let norm = |s: &str| {
            s.replace('\\', "/")
                .trim_end_matches('/')
                .to_ascii_lowercase()
        };
        let nk = norm(k);
        inv.retain(|p| {
            p.name.to_ascii_lowercase() == nk
                || (!p.project_id.is_empty() && p.project_id.to_ascii_lowercase() == nk)
                || norm(&p.path) == nk
        });
        if inv.is_empty() {
            eprintln!("project not found: {} (run `fbx projects` to list projects)", k);
            return 1;
        }
    }
    if json_out {
        let out = serde_json::json!({
            "local_pc": local,
            "projects": inv,
            "warnings": d.warnings,
        });
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format copies: {}", e);
                return 1;
            }
        }
        return 0;
    }
    for p in &inv {
        let id = if p.project_id.is_empty() {
            "-"
        } else {
            &p.project_id
        };
        println!(
            "{} (id {})  home {}  {}",
            p.name, id, p.home_pc, p.path
        );
        if p.copies.is_empty() {
            println!("  no copies on disk");
        }
        for c in &p.copies {
            println!(
                "  {:<12} {:<8} {:>9} {:>5} files  {:<24} {}{}",
                truncate(&c.pc, 12),
                c.role,
                human_bytes(c.bytes),
                c.files,
                truncate(&c.git.state, 24),
                c.path,
                if c.truncated { "  [cap reached]" } else { "" }
            );
        }
    }
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    0
}

fn cmd_plan(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut mode = "copy".to_string();
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--from" | "--to" | "--mode" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("usage: fbx plan <project> [--from PC] [--to PC] [--mode move|copy] [--json]");
                    return 2;
                }
                match a {
                    "--from" => from = Some(args[i].clone()),
                    "--to" => to = Some(args[i].clone()),
                    _ => mode = args[i].clone(),
                }
            }
            other if other.starts_with("--from=") => from = Some(other["--from=".len()..].to_string()),
            other if other.starts_with("--to=") => to = Some(other["--to=".len()..].to_string()),
            other if other.starts_with("--mode=") => mode = other["--mode=".len()..].to_string(),
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(key) = key else {
        eprintln!("usage: fbx plan <project> [--from PC] [--to PC] [--mode move|copy] [--json]");
        return 2;
    };
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let st = jobs::load_state(&d.pc.name);
    let local_id = files::local_pc_id();
    let local_name = if d.pc.name.trim().is_empty() {
        local_id.clone()
    } else {
        d.pc.name.clone()
    };
    let plan = match transfer_plan::plan_from_discovery(
        &d,
        &st,
        &local_name,
        &local_id,
        &key,
        from.as_deref(),
        to.as_deref(),
        &mode,
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if json_out {
        match serde_json::to_string_pretty(&plan) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format transfer plan: {}", e);
                return 1;
            }
        }
        return 0;
    }
    println!(
        "Transfer plan for {} ({} -> {})",
        plan.project, plan.from_pc, plan.to_pc
    );
    println!("  mode: {} - {}", plan.mode, plan.mode_note);
    println!("  source: {}", plan.source_kept_note);
    if !plan.excluded_protected.is_empty() {
        println!(
            "  never moves (profiles, logins, secrets): {}",
            plan.excluded_protected.join(", ")
        );
    }
    println!("  method: {} ({})", plan.method, plan.method_detail);
    println!(
        "  bytes: {} in {} files ({} GB)",
        human_bytes(plan.bytes),
        plan.files,
        plan.gb
    );
    println!("  time: {}", plan.time_text);
    println!("  disk: {}", plan.disk_note);
    println!("  power: {}", plan.power_note);
    for s in &plan.sessions_to_stop {
        println!("  stop session: {}", s);
    }
    for e in &plan.editors_to_stop {
        println!("  editor: {}", e);
    }
    println!("  attention: {}", plan.attention);
    for w in &plan.warnings {
        println!("  warning: {}", w);
    }
    for b in &plan.blockers {
        println!("  blocked: {}", b);
    }
    println!("  cost: {}", plan.cost_line);
    println!(
        "  {}",
        if plan.ready {
            "Ready for one confirm; no byte moves until then."
        } else {
            "Not ready; fix the blockers first."
        }
    );
    0
}

fn cmd_speed(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut probe = false;
    let mut record = false;
    let mut size_mb = 20.0f64;
    let mut bytes: Option<u64> = None;
    let mut seconds: Option<f64> = None;
    let mut project = String::new();
    let mut estimate: Option<f64> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--probe" => probe = true,
            "record" => record = true,
            "--bytes" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<u64>().ok()) {
                    Some(v) => bytes = Some(v),
                    None => {
                        eprintln!("--bytes needs a number");
                        return 2;
                    }
                }
            }
            "--seconds" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<f64>().ok()) {
                    Some(v) => seconds = Some(v),
                    None => {
                        eprintln!("--seconds needs a number");
                        return 2;
                    }
                }
            }
            "--size" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<f64>().ok()) {
                    Some(v) if v > 0.0 => size_mb = v,
                    _ => {
                        eprintln!("--size needs a positive number in MB");
                        return 2;
                    }
                }
            }
            "--project" => {
                i += 1;
                match args.get(i) {
                    Some(v) => project = v.clone(),
                    None => {
                        eprintln!("--project needs a name");
                        return 2;
                    }
                }
            }
            "--estimate" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<f64>().ok()) {
                    Some(v) => estimate = Some(v),
                    None => {
                        eprintln!("--estimate needs a number in MB/s");
                        return 2;
                    }
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if probe && record {
        eprintln!("choose one: --probe or record");
        return 2;
    }
    let now = store::now();
    let result = if record {
        let Some(b) = bytes else {
            eprintln!("usage: fbx speed record --bytes N --seconds S [--project P] [--estimate MB/s]");
            return 2;
        };
        let Some(s) = seconds else {
            eprintln!("usage: fbx speed record --bytes N --seconds S [--project P] [--estimate MB/s]");
            return 2;
        };
        transfer_speed::record_transfer(
            &project,
            b,
            s,
            estimate.unwrap_or(transfer_speed::DEFAULT_SPEED_MB_S),
            now,
        )
    } else if probe {
        transfer_speed::probe_speed((size_mb * 1024.0 * 1024.0) as u64, now)
    } else {
        Ok(transfer_speed::load_status())
    };
    let status = match result {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if json_out {
        match serde_json::to_string_pretty(&status) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format transfer speed: {}", e);
                return 1;
            }
        }
        return 0;
    }
    println!("Transfer speed: {}", status.note);
    println!(
        "  active: {} MB/s ({})",
        transfer_speed::speed_label(status.active_mb_s),
        status.source
    );
    match &status.last {
        Some(last) => println!("  last:   {}", last.text),
        None => println!("  last:   no real transfer recorded yet"),
    }
    println!("  file:   {}", transfer_speed::speed_path().display());
    0
}

fn live_project_info(key: &str) -> Result<(String, String, String, String, String), String> {
    let d = discover::run();
    let p = find_project(&d.projects, key)?;
    let local_name = if d.pc.name.trim().is_empty() {
        files::local_pc_id()
    } else {
        d.pc.name.clone()
    };
    let home_pc = if p.home_pc.trim().is_empty() {
        local_name.clone()
    } else {
        p.home_pc.clone()
    };
    Ok((
        p.id.clone().unwrap_or_default(),
        p.name.clone(),
        p.path.clone(),
        home_pc,
        local_name,
    ))
}

fn live_same_pc(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

fn print_live_record(rec: &live_copy::LiveCopyRecord, now: u64) {
    let id = if rec.project_id.trim().is_empty() {
        "-"
    } else {
        rec.project_id.as_str()
    };
    println!("Live copy for {} (id {})", rec.project, id);
    println!("  home PC    : {}", rec.home_pc);
    println!("  home path  : {}", rec.home_path);
    println!("  copies     : {}", rec.copies.len());
    for c in &rec.copies {
        let sync = c
            .last_synced
            .map(|t| format!("  last synced {}", audit::format_time(t)))
            .unwrap_or_default();
        println!("    {:<10} {:<12} {}{}", c.role, c.pc, c.path, sync);
    }
    println!("  writer lock: {}", live_copy::holder_text(rec, now));
    println!(
        "  last synced: {}",
        rec.last_synced
            .map(|t| format!("{} ({})", t, audit::format_time(t)))
            .unwrap_or_else(|| "never".to_string())
    );
    println!(
        "  record     : {}",
        live_copy::record_path_in(&live_copy::records_dir(), rec).display()
    );
    if !rec.home_path.trim().is_empty() {
        println!(
            "  lock file  : {}",
            live_copy::lock_file_path(&rec.home_path).display()
        );
    }
}

fn cmd_live_copy(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut pos: Vec<String> = Vec::new();
    let mut path_opt: Option<String> = None;
    let mut pc_opt: Option<String> = None;
    let mut kind_opt: Option<String> = None;
    let mut ttl_opt: Option<u64> = None;
    let mut at_opt: Option<u64> = None;
    let mut holder_opt: Option<String> = None;
    let mut read_only = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--read-only" => read_only = true,
            "--path" | "--pc" | "--kind" | "--ttl" | "--at" | "--holder" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("{} needs a value", a);
                    return 2;
                };
                match a {
                    "--path" => path_opt = Some(v.clone()),
                    "--pc" => pc_opt = Some(v.clone()),
                    "--kind" => kind_opt = Some(v.clone()),
                    "--holder" => holder_opt = Some(v.clone()),
                    "--ttl" => match v.parse::<u64>() {
                        Ok(n) => ttl_opt = Some(n),
                        Err(_) => {
                            eprintln!("--ttl needs a number of seconds");
                            return 2;
                        }
                    },
                    "--at" => match v.parse::<u64>() {
                        Ok(n) => at_opt = Some(n),
                        Err(_) => {
                            eprintln!("--at needs a unix time in seconds");
                            return 2;
                        }
                    },
                    _ => {}
                }
            }
            other if other.starts_with("--path=") => path_opt = Some(other["--path=".len()..].to_string()),
            other if other.starts_with("--pc=") => pc_opt = Some(other["--pc=".len()..].to_string()),
            other if other.starts_with("--kind=") => kind_opt = Some(other["--kind=".len()..].to_string()),
            other if other.starts_with("--holder=") => holder_opt = Some(other["--holder=".len()..].to_string()),
            other if other.starts_with("--ttl=") => {
                match other["--ttl=".len()..].parse::<u64>() {
                    Ok(n) => ttl_opt = Some(n),
                    Err(_) => {
                        eprintln!("--ttl needs a number of seconds");
                        return 2;
                    }
                }
            }
            other if other.starts_with("--at=") => {
                match other["--at=".len()..].parse::<u64>() {
                    Ok(n) => at_opt = Some(n),
                    Err(_) => {
                        eprintln!("--at needs a unix time in seconds");
                        return 2;
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }

    let now = store::now();
    if pos.is_empty() || pos[0] == "list" {
        let records = live_copy::load_all();
        if json_out {
            let rows: Vec<serde_json::Value> = records
                .iter()
                .map(|r| live_copy::record_json(r, now))
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": true,
                    "now": now,
                    "records": rows,
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
            return 0;
        }
        if records.is_empty() {
            println!("no live copy records yet");
            println!("create one: fbx live-copy <project> home <PC> --path <folder>");
            return 0;
        }
        for r in &records {
            let id = if r.project_id.trim().is_empty() {
                "-"
            } else {
                r.project_id.as_str()
            };
            println!(
                "{:<24} id {:<12} home {:<12} copies {:<3} lock: {}",
                r.project,
                id,
                r.home_pc,
                r.copies.len(),
                live_copy::holder_text(r, now)
            );
        }
        return 0;
    }

    let key = pos[0].clone();
    let action = pos
        .get(1)
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "show".to_string());
    let records = live_copy::load_all();
    let existing = live_copy::find_record(&records, &key).cloned();

    if action == "show" {
        let Some(rec) = existing else {
            eprintln!(
                "no live copy record for {}; create one with `fbx live-copy {} home <PC> --path <folder>`",
                key, key
            );
            return 1;
        };
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&live_copy::record_json(&rec, now))
                    .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            print_live_record(&rec, now);
        }
        return 0;
    }

    if action == "open" {
        let Some(rec) = existing.as_ref() else {
            eprintln!(
                "no live copy record for {}; create one with `fbx live-copy {} home <PC> --path <folder>`",
                key, key
            );
            return 1;
        };
        let pc = pos
            .get(2)
            .cloned()
            .or_else(|| pc_opt.clone())
            .unwrap_or_else(|| rec.home_pc.clone());
        let path = pos
            .get(3)
            .cloned()
            .or_else(|| path_opt.clone())
            .unwrap_or_else(|| rec.home_path.clone());
        let actor = holder_opt.clone().unwrap_or_default();
        let decision = copy_archive::open_copy(rec, &pc, &path, &actor, read_only, now);
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": decision.allowed,
                    "open": decision,
                    "record": live_copy::record_json(rec, now),
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            if !decision.warning.is_empty() {
                eprintln!("warning: {}", decision.warning);
            }
            println!("{}", decision.message);
            if !decision.options.is_empty() {
                println!("options: {}", decision.options.join(", "));
            }
        }
        return if decision.allowed { 0 } else { 1 };
    }

    if !matches!(
        action.as_str(),
        "home" | "add-copy" | "lock" | "release" | "writable" | "synced" | "move-home"
    ) {
        eprintln!(
            "unknown live-copy action: {} (use show, open, home, move-home, add-copy, lock, release, writable or synced)",
            action
        );
        return 2;
    }

    let dir = live_copy::records_dir();
    let mut rec;
    if action == "home" {
        if let Some(mut r) = existing.clone() {
            let target_pc = pc_opt
                .clone()
                .or_else(|| pos.get(2).cloned())
                .unwrap_or_else(|| r.home_pc.clone());
            let target_path = path_opt.clone().or_else(|| {
                if live_same_pc(&target_pc, &r.home_pc) && !r.home_path.is_empty() {
                    Some(r.home_path.clone())
                } else {
                    r.copies
                        .iter()
                        .find(|c| live_same_pc(&c.pc, &target_pc) && !c.path.is_empty())
                        .map(|c| c.path.clone())
                }
            });
            let Some(target_path) = target_path else {
                eprintln!(
                    "no known path for {} on {}; pass --path <folder>",
                    r.project, target_pc
                );
                return 2;
            };
            if let Err(e) = live_copy::set_home_at(&dir, &mut r, &target_pc, &target_path, now) {
                eprintln!("{}", e);
                return 1;
            }
            rec = r;
        } else {
            let (id, name, path, home_pc, _local) = match live_project_info(&key) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            };
            let target_pc = pc_opt
                .clone()
                .or_else(|| pos.get(2).cloned())
                .unwrap_or_else(|| home_pc.clone());
            let target_path = path_opt.clone().or_else(|| {
                if live_same_pc(&target_pc, &home_pc) {
                    Some(path.clone())
                } else {
                    None
                }
            });
            let Some(target_path) = target_path else {
                eprintln!("path required for copy on {}: pass --path <folder>", target_pc);
                return 2;
            };
            let mut fresh = live_copy::new_record(&id, &name, &target_pc, &target_path, now);
            if target_path != path {
                fresh.copies.push(live_copy::CopyEntry {
                    pc: home_pc,
                    path,
                    role: "archived".to_string(),
                    last_synced: None,
                });
            }
            if let Err(e) = live_copy::save_record_at(&dir, &fresh) {
                eprintln!("{}", e);
                return 1;
            }
            rec = fresh;
        }
    } else {
        rec = match existing {
            Some(r) => r,
            None => {
                let (id, name, path, home_pc, _local) = match live_project_info(&key) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("{}", e);
                        return 1;
                    }
                };
                match live_copy::create_or_load_at(&dir, &id, &name, &home_pc, &path, now) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("{}", e);
                        return 1;
                    }
                }
            }
        };
    }

    let result: Result<Option<String>, String> = match action.as_str() {
        "home" => Ok(Some(format!(
            "home copy of {} set to {} ({})",
            rec.project, rec.home_pc, rec.home_path
        ))),
        "move-home" => {
            let pc = pos
                .get(2)
                .cloned()
                .or_else(|| pc_opt.clone())
                .unwrap_or_else(|| rec.home_pc.clone());
            let path = pos
                .get(3)
                .cloned()
                .or_else(|| path_opt.clone())
                .unwrap_or_else(|| {
                    rec.copies
                        .iter()
                        .find(|c| live_same_pc(&c.pc, &pc) && c.role == "archived")
                        .map(|c| c.path.clone())
                        .unwrap_or_else(|| rec.home_path.clone())
                });
            copy_archive::move_home_here_at(&dir, &mut rec, &pc, &path, now)
                .map(|out| Some(out.message))
        }
        "add-copy" => {
            let Some(pc) = pos.get(2).cloned().or_else(|| pc_opt.clone()) else {
                eprintln!("usage: fbx live-copy <project> add-copy <PC> <PATH>");
                return 2;
            };
            let Some(path) = pos.get(3).cloned().or_else(|| path_opt.clone()) else {
                eprintln!("usage: fbx live-copy <project> add-copy <PC> <PATH>");
                return 2;
            };
            live_copy::add_copy_at(&dir, &mut rec, &pc, &path, now).map(|_| {
                Some(format!("recorded {} copy of {} at {}", pc, rec.project, path))
            })
        }
        "lock" => {
            let Some(holder) = holder_opt
                .clone()
                .or_else(|| pos.get(2).cloned())
                .filter(|s| !s.trim().is_empty())
            else {
                eprintln!("usage: fbx live-copy <project> lock <holder> [--kind K] [--pc PC] [--ttl SECS]");
                return 2;
            };
            let pc = pc_opt.clone().unwrap_or_else(|| rec.home_pc.clone());
            let kind = kind_opt.clone().unwrap_or_else(|| "writer".to_string());
            live_copy::acquire_lock_at(&dir, &mut rec, &holder, &kind, &pc, now, ttl_opt.unwrap_or(0))
                .map(|lock| {
                    Some(format!(
                        "{} now holds the writer lock on {} until {} ({})",
                        lock.holder, rec.project, lock.expires_at, lock.kind
                    ))
                })
        }
        "release" => {
            let Some(holder) = holder_opt
                .clone()
                .or_else(|| pos.get(2).cloned())
                .filter(|s| !s.trim().is_empty())
            else {
                eprintln!("usage: fbx live-copy <project> release <holder>");
                return 2;
            };
            live_copy::release_lock_at(&dir, &mut rec, &holder, now).map(|released| {
                Some(if released {
                    format!("{} released the writer lock on {}", holder, rec.project)
                } else {
                    format!("no active writer lock on {}", rec.project)
                })
            })
        }
        "writable" => {
            let pc = pc_opt.clone().unwrap_or_else(|| rec.home_pc.clone());
            let path = path_opt.clone().unwrap_or_else(|| rec.home_path.clone());
            let actor = holder_opt.clone().unwrap_or_default();
            let local_id = files::local_pc_id();
            let state = jobs::load_state(&local_id);
            let home_online =
                copy_guard::pc_is_online(&rec.home_pc, &state, &local_id, &local_id, now);
            let g = copy_guard::check_write(&rec, &pc, &path, &actor, now, home_online);
            if g.allowed {
                Ok(Some(format!("{} ({}) is writable", rec.project, path)))
            } else {
                Err(copy_guard_error_text(&g))
            }
        }
        "synced" => {
            let at = at_opt.unwrap_or(now);
            live_copy::mark_synced_at(&dir, &mut rec, at, now).map(|_| {
                Some(format!("{} last synced at {}", rec.project, at))
            })
        }
        _ => Ok(None),
    };

    match result {
        Ok(msg) => {
            if json_out {
                let mut out = live_copy::record_json(&rec, now);
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("ok".into(), serde_json::json!(true));
                    if let Some(m) = msg {
                        obj.insert("message".into(), serde_json::json!(m));
                    }
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string())
                );
            } else {
                if let Some(m) = msg {
                    println!("{}", m);
                }
                print_live_record(&rec, now);
            }
            0
        }
        Err(e) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({"ok": false, "error": e}).to_string()
                );
            } else {
                eprintln!("{}", e);
            }
            1
        }
    }
}

fn copy_guard_error_text(g: &copy_guard::GuardCheck) -> String {
    let mut s = g.message.clone();
    for (i, o) in g.options.iter().enumerate() {
        s.push_str(&format!("\n{}. {}", i + 1, o));
    }
    s
}

fn cmd_copy_guard(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut read_only = false;
    let mut pc_opt: Option<String> = None;
    let mut path_opt: Option<String> = None;
    let mut holder_opt: Option<String> = None;
    let mut action_opt: Option<String> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--read-only" => read_only = true,
            "--pc" | "--path" | "--holder" | "--action" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("{} needs a value", a);
                    return 2;
                };
                match a {
                    "--pc" => pc_opt = Some(v.clone()),
                    "--path" => path_opt = Some(v.clone()),
                    "--holder" => holder_opt = Some(v.clone()),
                    "--action" => action_opt = Some(v.clone()),
                    _ => {}
                }
            }
            other if other.starts_with("--pc=") => pc_opt = Some(other["--pc=".len()..].to_string()),
            other if other.starts_with("--path=") => path_opt = Some(other["--path=".len()..].to_string()),
            other if other.starts_with("--holder=") => holder_opt = Some(other["--holder=".len()..].to_string()),
            other if other.starts_with("--action=") => action_opt = Some(other["--action=".len()..].to_string()),
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }
    let Some(project) = pos.first() else {
        eprintln!("usage: fbx copy-guard <project> [open|write|transfer] [--pc PC] [--path PATH] [--holder NAME] [--json]");
        return 2;
    };
    let action = action_opt
        .or_else(|| pos.get(1).cloned())
        .unwrap_or_else(|| if read_only { "open".to_string() } else { "write".to_string() })
        .trim()
        .to_ascii_lowercase();
    if !matches!(action.as_str(), "open" | "write" | "writable" | "transfer") {
        eprintln!("unknown guard action: {} (use open, write or transfer)", action);
        return 2;
    }
    let now = store::now();
    let d = discover::run();
    let p = match find_project(&d.projects, project) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let local_id = files::local_pc_id();
    let local_name = if !d.pc.name.trim().is_empty() {
        d.pc.name.clone()
    } else {
        local_id.clone()
    };
    let pid = p.id.clone().unwrap_or_default();
    let records = live_copy::load_all();
    let rec = match live_copy::find_record_for(&records, &pid, &p.name, &p.path) {
        Some(r) => r.clone(),
        None => {
            let home_pc = if p.home_pc.trim().is_empty() {
                local_name.clone()
            } else {
                p.home_pc.clone()
            };
            live_copy::new_record(&pid, &p.name, &home_pc, &p.path, now)
        }
    };
    let state = jobs::load_state(&local_name);
    let home_online = copy_guard::pc_is_online(&rec.home_pc, &state, &local_name, &local_id, now);
    let pc = pc_opt
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| rec.home_pc.clone());
    let path = path_opt
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if live_same_pc(&pc, &rec.home_pc) {
                rec.home_path.clone()
            } else {
                rec.copies
                    .iter()
                    .find(|c| live_same_pc(&c.pc, &pc) && !c.path.is_empty())
                    .map(|c| c.path.clone())
                    .unwrap_or_else(|| rec.home_path.clone())
            }
        });
    let holder = holder_opt.unwrap_or_default();
    if action == "open" {
        let open = copy_guard::check_open(&rec, &pc, &path, &holder, now, home_online);
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": true,
                    "action": "open",
                    "open": open,
                    "guard": open.guard,
                    "record": live_copy::record_json(&rec, now),
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            println!("{}", open.guard.message);
            for (n, o) in open.guard.options.iter().enumerate() {
                println!("  {}. {}", n + 1, o);
            }
            println!("read-only: {}", if open.read_only { "yes" } else { "no" });
        }
        return 0;
    }
    let g = if action == "transfer" {
        copy_guard::check_transfer(Some(&rec), &holder, now, home_online)
    } else {
        copy_guard::check_write(&rec, &pc, &path, &holder, now, home_online)
    };
    if g.allowed {
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": true,
                    "action": action,
                    "allowed": true,
                    "guard": g,
                    "record": live_copy::record_json(&rec, now),
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            println!("{}", g.message);
        }
        0
    } else {
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": false,
                    "action": action,
                    "allowed": false,
                    "error": copy_guard_error_text(&g),
                    "guard": g,
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            eprintln!("{}", copy_guard_error_text(&g));
        }
        1
    }
}

fn cmd_local_edit(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut holder_opt: Option<String> = None;
    let mut checkout_pc_opt: Option<String> = None;
    let mut checkout_path_opt: Option<String> = None;
    let mut ttl_opt: u64 = 0;
    let mut at_opt: Option<u64> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--holder" | "--checkout-pc" | "--checkout-path" | "--ttl" | "--at" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("{} needs a value", a);
                    return 2;
                };
                match a {
                    "--holder" => holder_opt = Some(v.clone()),
                    "--checkout-pc" => checkout_pc_opt = Some(v.clone()),
                    "--checkout-path" => checkout_path_opt = Some(v.clone()),
                    "--ttl" => match v.parse::<u64>() {
                        Ok(n) => ttl_opt = n,
                        Err(_) => {
                            eprintln!("--ttl needs a number of seconds");
                            return 2;
                        }
                    },
                    "--at" => match v.parse::<u64>() {
                        Ok(n) => at_opt = Some(n),
                        Err(_) => {
                            eprintln!("--at needs a unix time in seconds");
                            return 2;
                        }
                    },
                    _ => {}
                }
            }
            other if other.starts_with("--holder=") => {
                holder_opt = Some(other["--holder=".len()..].to_string())
            }
            other if other.starts_with("--checkout-pc=") => {
                checkout_pc_opt = Some(other["--checkout-pc=".len()..].to_string())
            }
            other if other.starts_with("--checkout-path=") => {
                checkout_path_opt = Some(other["--checkout-path=".len()..].to_string())
            }
            other if other.starts_with("--ttl=") => match other["--ttl=".len()..].parse::<u64>() {
                Ok(n) => ttl_opt = n,
                Err(_) => {
                    eprintln!("--ttl needs a number of seconds");
                    return 2;
                }
            },
            other if other.starts_with("--at=") => match other["--at=".len()..].parse::<u64>() {
                Ok(n) => at_opt = Some(n),
                Err(_) => {
                    eprintln!("--at needs a unix time in seconds");
                    return 2;
                }
            },
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }
    let usage = "usage: fbx local-edit <project> [status|checkout|sync|cancel|run-check] --holder NAME [--checkout-pc PC] [--checkout-path PATH] [--ttl SECS] [--json]";
    let Some(project) = pos.first() else {
        eprintln!("{}", usage);
        return 2;
    };
    let action = pos
        .get(1)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "status".to_string());
    if !matches!(
        action.as_str(),
        "status" | "show" | "checkout" | "sync" | "cancel" | "run-check" | "runcheck"
    ) {
        eprintln!("unknown local-edit action: {} (use status, checkout, sync, cancel or run-check)", action);
        return 2;
    }
    let now = at_opt.unwrap_or_else(store::now);
    let d = discover::run();
    let p = match find_project(&d.projects, project) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let local_id = files::local_pc_id();
    let local_name = if !d.pc.name.trim().is_empty() {
        d.pc.name.clone()
    } else {
        local_id.clone()
    };
    let pid = p.id.clone().unwrap_or_default();
    let edit_dir = local_edit::edits_dir();
    let live_dir = live_copy::records_dir();
    let records = live_copy::load_all();
    let mut live_record = match live_copy::find_record_for(&records, &pid, &p.name, &p.path) {
        Some(r) => r.clone(),
        None => {
            let home_pc = if p.home_pc.trim().is_empty() {
                local_name.clone()
            } else {
                p.home_pc.clone()
            };
            live_copy::new_record(&pid, &p.name, &home_pc, &p.path, now)
        }
    };
    let fail = |json_out: bool, action: &str, msg: &str, code: i32| -> i32 {
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": false,
                    "action": action,
                    "error": msg,
                }))
                .unwrap_or_else(|_| "{}".to_string())
            );
        } else {
            eprintln!("{}", msg);
        }
        code
    };

    if action == "status" || action == "show" {
        match local_edit::load_at(&edit_dir, &pid, &p.name) {
            Ok(Some(rec)) => {
                let j = local_edit::record_json(&rec);
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "status",
                            "run_allowed": j["run_allowed"],
                            "record": j,
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("{}: {} ({})", rec.project, rec.state, rec.sync_label);
                    println!("  holder: {} on {} ({})", rec.holder, rec.checkout_pc, rec.checkout_path);
                    println!("  home: {} ({})", rec.home_pc, rec.home_path);
                    println!("  sync back before run: {}", if rec.sync_required { "yes" } else { "no" });
                    if let Some(m) = j["message"].as_str() {
                        println!("  {}", m);
                    }
                }
                0
            }
            Ok(None) => {
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "status",
                            "run_allowed": true,
                            "record": serde_json::Value::Null,
                            "message": format!("No local edit checkout for {}; run is allowed.", p.name),
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("no local edit checkout for {}; run is allowed", p.name);
                }
                0
            }
            Err(e) => fail(json_out, "status", &e, 1),
        }
    } else if action == "run-check" || action == "runcheck" {
        match local_edit::check_run_at(&edit_dir, &pid, &p.name) {
            Ok(()) => {
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "run-check",
                            "run_allowed": true,
                            "message": format!("Run allowed for {}: no pending local edit sync.", p.name),
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("run allowed for {}: no pending local edit sync", p.name);
                }
                0
            }
            Err(e) => fail(json_out, "run-check", &e, 1),
        }
    } else if action == "checkout" {
        let holder = holder_opt.clone().unwrap_or_default();
        let checkout_pc = checkout_pc_opt.clone().unwrap_or_default();
        let checkout_path = checkout_path_opt.clone().unwrap_or_default();
        if holder.trim().is_empty()
            || checkout_pc.trim().is_empty()
            || checkout_path.trim().is_empty()
        {
            eprintln!("{}", usage);
            return 2;
        }
        let state = jobs::load_state(&local_name);
        let home_online = copy_guard::pc_is_online(
            &live_record.home_pc,
            &state,
            &local_name,
            &local_id,
            now,
        );
        match local_edit::checkout_at(
            &edit_dir,
            &live_dir,
            &mut live_record,
            &holder,
            &checkout_pc,
            &checkout_path,
            now,
            ttl_opt,
            home_online,
        ) {
            Ok(rec) => {
                let j = local_edit::record_json(&rec);
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "checkout",
                            "run_allowed": false,
                            "record": j,
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("checked out {} for {} on {} ({})", rec.project, rec.holder, rec.checkout_pc, rec.checkout_path);
                    println!("  sync back before run: yes (home copy on {} is locked by {})", rec.home_pc, rec.holder);
                    if let Some(m) = j["message"].as_str() {
                        println!("  {}", m);
                    }
                }
                0
            }
            Err(e) => fail(json_out, "checkout", &e, 1),
        }
    } else if action == "sync" {
        let holder = holder_opt.clone().unwrap_or_default();
        if holder.trim().is_empty() {
            eprintln!("{}", usage);
            return 2;
        }
        match local_edit::sync_at(&edit_dir, &live_dir, &mut live_record, &holder, now) {
            Ok(out) => {
                if json_out {
                    let record_json = local_edit::record_json(&out.record);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "sync",
                            "run_allowed": true,
                            "outcome": out,
                            "record": record_json,
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("{}", out.message);
                }
                0
            }
            Err(e) => fail(json_out, "sync", &e, 1),
        }
    } else {
        let holder = holder_opt.clone().unwrap_or_default();
        if holder.trim().is_empty() {
            eprintln!("{}", usage);
            return 2;
        }
        match local_edit::cancel_at(&edit_dir, &live_dir, &mut live_record, &holder, now) {
            Ok(rec) => {
                let j = local_edit::record_json(&rec);
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "ok": true,
                            "action": "cancel",
                            "run_allowed": true,
                            "record": j,
                        }))
                        .unwrap_or_else(|_| "{}".to_string())
                    );
                } else {
                    println!("checkout cancelled for {}; home copy unchanged and run is allowed", rec.project);
                }
                0
            }
            Err(e) => fail(json_out, "cancel", &e, 1),
        }
    }
}

fn cmd_transfer_git(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut apply = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--apply" => apply = true,
            "--from" | "--to" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("usage: fbx transfer-git <project> [--from <path>] --to <path> [--apply] [--json]");
                    return 2;
                }
                if a == "--from" {
                    from = Some(args[i].clone());
                } else {
                    to = Some(args[i].clone());
                }
            }
            other if other.starts_with("--from=") => {
                from = Some(other["--from=".len()..].to_string())
            }
            other if other.starts_with("--to=") => {
                to = Some(other["--to=".len()..].to_string())
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(project) = key else {
        eprintln!("usage: fbx transfer-git <project> [--from <path>] --to <path> [--apply] [--json]");
        return 2;
    };
    let Some(to_arg) = to else {
        eprintln!("--to <path> is required for transfer-git");
        return 2;
    };
    let from_path = if let Some(f) = from {
        std::path::PathBuf::from(f)
    } else {
        let d = discover::run();
        for w in &d.warnings {
            eprintln!("warning: {}", w);
        }
        match find_project(&d.projects, &project) {
            Ok(p) => std::path::PathBuf::from(&p.path),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    };
    let source = from_path.as_path();
    let target = std::path::Path::new(&to_arg);
    if apply {
        let report = match git_transfer::apply(source, target, &project) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let verified = report.verified;
        if json_out {
            let out = serde_json::json!({"ok": verified, "report": report});
            match serde_json::to_string_pretty(&out) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("cannot format git transfer report: {}", e);
                    return 1;
                }
            }
        } else {
            let p = &report.plan;
            println!(
                "Git transfer applied for {} ({} -> {})",
                p.project, p.source, p.target
            );
            println!(
                "  commit: {} (branch {})",
                p.commit,
                if p.branch == "HEAD" { "detached" } else { &p.branch }
            );
            println!(
                "  target: {} file(s) copied, {} deleted",
                report.copied_files, report.deleted_files
            );
            println!(
                "  checks: HEAD {}, dirty files {}, git fsck {}, bundle {}",
                yes_no(report.head_match),
                yes_no(report.dirty_match),
                yes_no(report.fsck_ok),
                yes_no(report.bundle_ok)
            );
            println!("  {}", report.message);
        }
        return if verified { 0 } else { 1 };
    }
    let plan = match git_transfer::plan(source, target, &project) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let ready = plan.ready;
    if json_out {
        let out = serde_json::json!({"ok": ready, "plan": plan});
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format git transfer plan: {}", e);
                return 1;
            }
        }
    } else {
        println!(
            "Git transfer plan for {} ({} -> {})",
            plan.project, plan.source, plan.target
        );
        println!(
            "  method: {} (git bundle for history + working tree sync)",
            plan.method
        );
        println!(
            "  source: branch {} at {}",
            if plan.branch == "HEAD" { "detached" } else { &plan.branch },
            plan.commit
        );
        println!(
            "  target: {} ({})",
            plan.target_state,
            if plan.target_commit.is_empty() {
                "no commit yet".to_string()
            } else {
                format!("commit {}", plan.target_commit)
            }
        );
        println!("  dirty files: {}", plan.dirty_files.len());
        for f in &plan.dirty_files {
            println!("    {:<9} {} ({} bytes)", f.kind, f.path, f.bytes);
        }
        if plan.excluded_count > 0 {
            println!(
                "  excluded: {} path(s) skipped (caches, profiles, logs, secrets)",
                plan.excluded_count
            );
            for f in &plan.excluded_skipped {
                println!("    skipped {}", f);
            }
        }
        for w in &plan.warnings {
            println!("  warning: {}", w);
        }
        for b in &plan.blockers {
            println!("  blocked: {}", b);
        }
        println!(
            "  {}",
            if plan.ready {
                "Dry run: no bytes moved. Add --apply to transfer and verify."
            } else {
                "Not ready; fix the blockers first."
            }
        );
    }
    if ready { 0 } else { 1 }
}

fn cmd_transfer_archive(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut apply = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut format: Option<String> = None;
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--apply" => apply = true,
            "--from" | "--to" | "--format" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("usage: fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply] [--json]");
                    return 2;
                }
                match a {
                    "--from" => from = Some(args[i].clone()),
                    "--to" => to = Some(args[i].clone()),
                    _ => format = Some(args[i].clone()),
                }
            }
            other if other.starts_with("--from=") => {
                from = Some(other["--from=".len()..].to_string())
            }
            other if other.starts_with("--to=") => {
                to = Some(other["--to=".len()..].to_string())
            }
            other if other.starts_with("--format=") => {
                format = Some(other["--format=".len()..].to_string())
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(project) = key else {
        eprintln!("usage: fbx transfer-archive <project> [--from <path>] --to <path> [--format zip|7z] [--apply] [--json]");
        return 2;
    };
    let Some(to_arg) = to else {
        eprintln!("--to <path> is required for transfer-archive");
        return 2;
    };
    let fmt = format.unwrap_or_else(|| "auto".to_string());
    let from_path = if let Some(f) = from {
        std::path::PathBuf::from(f)
    } else {
        let d = discover::run();
        for w in &d.warnings {
            eprintln!("warning: {}", w);
        }
        match find_project(&d.projects, &project) {
            Ok(p) => std::path::PathBuf::from(&p.path),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    };
    let source = from_path.as_path();
    let target = std::path::Path::new(&to_arg);
    if apply {
        let report = match archive_transfer::apply_with_format(source, target, &project, &fmt) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let verified = report.verified;
        if json_out {
            let out = serde_json::json!({"ok": verified, "report": report});
            match serde_json::to_string_pretty(&out) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("cannot format archive transfer report: {}", e);
                    return 1;
                }
            }
        } else {
            let p = &report.plan;
            println!(
                "Archive transfer applied for {} ({} -> {})",
                p.project, p.source, p.target
            );
            println!("  method: {}", p.method);
            println!(
                "  files: {} ({} bytes), archive {} bytes",
                p.total_files, p.total_bytes, report.archive_bytes
            );
            println!(
                "  target: {} file(s) checked, checksums {}",
                report.files_checked,
                yes_no(report.checksums_match)
            );
            println!("  archive sha256: {}", report.archive_sha256);
            println!("  {}", report.message);
        }
        return if verified { 0 } else { 1 };
    }
    let plan = match archive_transfer::plan_with_format(source, target, &project, &fmt) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let ready = plan.ready;
    if json_out {
        let out = serde_json::json!({"ok": ready, "plan": plan});
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format archive transfer plan: {}", e);
                return 1;
            }
        }
    } else {
        println!(
            "Archive transfer plan for {} ({} -> {})",
            plan.project, plan.source, plan.target
        );
        println!(
            "  method: {} ({})",
            plan.method,
            if plan.format == "7z" {
                "7z archive with excludes and SHA-256 checksums"
            } else {
                "zip archive with excludes and SHA-256 checksums"
            }
        );
        println!(
            "  target: {} folder",
            plan.target_state
        );
        println!(
            "  files: {} ({} bytes)",
            plan.total_files, plan.total_bytes
        );
        for f in &plan.files {
            println!("    {} ({} bytes) {}", f.path, f.size, f.sha256);
        }
        if plan.excluded_count > 0 {
            println!(
                "  excluded: {} path(s) skipped (caches, profiles, logs, secrets)",
                plan.excluded_count
            );
            for f in &plan.excluded_skipped {
                println!("    skipped {}", f);
            }
        }
        for w in &plan.warnings {
            println!("  warning: {}", w);
        }
        for b in &plan.blockers {
            println!("  blocked: {}", b);
        }
        println!(
            "  {}",
            if plan.ready {
                "Dry run: no bytes moved. Add --apply to transfer and verify checksums."
            } else {
                "Not ready; fix the blockers first."
            }
        );
    }
    if ready { 0 } else { 1 }
}

fn cmd_transfer_delta(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut apply = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--apply" => apply = true,
            "--from" | "--to" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("usage: fbx transfer-delta <project> [--from <path>] --to <path> [--apply] [--json]");
                    return 2;
                }
                match a {
                    "--from" => from = Some(args[i].clone()),
                    _ => to = Some(args[i].clone()),
                }
            }
            other if other.starts_with("--from=") => {
                from = Some(other["--from=".len()..].to_string())
            }
            other if other.starts_with("--to=") => {
                to = Some(other["--to=".len()..].to_string())
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(project) = key else {
        eprintln!("usage: fbx transfer-delta <project> [--from <path>] --to <path> [--apply] [--json]");
        return 2;
    };
    let Some(to_arg) = to else {
        eprintln!("--to <path> is required for transfer-delta");
        return 2;
    };
    let from_path = if let Some(f) = from {
        std::path::PathBuf::from(f)
    } else {
        let d = discover::run();
        for w in &d.warnings {
            eprintln!("warning: {}", w);
        }
        match find_project(&d.projects, &project) {
            Ok(p) => std::path::PathBuf::from(&p.path),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    };
    let source = from_path.as_path();
    let target = std::path::Path::new(&to_arg);
    if apply {
        let report = match delta_transfer::apply(source, target, &project) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let verified = report.verified;
        if json_out {
            let out = serde_json::json!({"ok": verified, "report": report});
            match serde_json::to_string_pretty(&out) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("cannot format delta transfer report: {}", e);
                    return 1;
                }
            }
        } else {
            let p = &report.plan;
            println!(
                "Delta transfer applied for {} ({} -> {})",
                p.project, p.source, p.target
            );
            println!("  method: {}", p.method);
            println!(
                "  sent: {} file(s), {} bytes ({} unchanged)",
                report.files_sent, report.bytes_sent, report.files_unchanged
            );
            println!("  removed: {}", report.removed_applied.len());
            for r in &report.removed_applied {
                println!("    removed {}", r);
            }
            println!(
                "  target: {} file(s) checked, checksums {}",
                report.files_checked,
                yes_no(report.checksums_match)
            );
            if !report.manifest_path.is_empty() {
                println!("  manifest: {}", report.manifest_path);
            }
            println!("  {}", report.message);
        }
        return if verified { 0 } else { 1 };
    }
    let plan = match delta_transfer::plan(source, target, &project) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let ready = plan.ready;
    if json_out {
        let out = serde_json::json!({"ok": ready, "plan": plan});
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format delta transfer plan: {}", e);
                return 1;
            }
        }
    } else {
        println!(
            "Delta transfer plan for {} ({} -> {})",
            plan.project, plan.source, plan.target
        );
        println!(
            "  method: {} (copy once, then new or changed files only, SHA-256 checksums)",
            plan.method
        );
        println!(
            "  target: {} folder ({})",
            plan.target_state,
            if plan.first_transfer {
                "first transfer: all files"
            } else {
                "previous delta manifest found"
            }
        );
        println!(
            "  source files: {} ({} bytes)",
            plan.total_files, plan.total_bytes
        );
        println!(
            "  send: {} file(s) ({} bytes); unchanged: {} file(s) ({} bytes); removed: {} file(s)",
            plan.send_files,
            plan.send_bytes,
            plan.unchanged_files,
            plan.unchanged_bytes,
            plan.removed_count
        );
        for f in &plan.send {
            println!("    {} {} ({} bytes) {}", f.action, f.path, f.size, f.sha256);
        }
        for r in &plan.removed {
            println!("    removed {}", r);
        }
        if plan.excluded_count > 0 {
            println!(
                "  excluded: {} path(s) skipped (caches, profiles, logs, secrets)",
                plan.excluded_count
            );
            for f in &plan.excluded_skipped {
                println!("    skipped {}", f);
            }
        }
        for w in &plan.warnings {
            println!("  warning: {}", w);
        }
        for b in &plan.blockers {
            println!("  blocked: {}", b);
        }
        println!(
            "  {}",
            if plan.ready {
                "Dry run: no bytes moved. Add --apply to copy these files and verify checksums."
            } else {
                "Not ready; fix the blockers first."
            }
        );
    }
    if ready { 0 } else { 1 }
}

fn verify_transfer_usage() {
    eprintln!("usage: fbx verify-transfer <project> [--from <path>] --to <path> [--from-pc PC] [--to-pc PC] [--no-archive] [--json]");
}

fn main_norm_path(s: &str) -> String {
    let replaced = s.replace('\\', "/");
    let trimmed = replaced.trim_end_matches('/');
    let plain = trimmed.strip_prefix("//?/").unwrap_or(trimmed);
    plain.trim_end_matches('/').to_ascii_lowercase()
}

fn main_same_path(a: &str, b: &str) -> bool {
    let na = main_norm_path(a);
    let nb = main_norm_path(b);
    !na.is_empty() && na == nb
}

fn live_pc_for_path(rec: &live_copy::LiveCopyRecord, path: &str, fallback: &str) -> String {
    if main_same_path(&rec.home_path, path) && !rec.home_pc.trim().is_empty() {
        return rec.home_pc.clone();
    }
    if let Some(c) = rec
        .copies
        .iter()
        .find(|c| main_same_path(&c.path, path) && !c.pc.trim().is_empty())
    {
        return c.pc.clone();
    }
    fallback.to_string()
}

fn archive_verified_copy(
    project_key: &str,
    report: &transfer_verify::VerifyReport,
    from_pc_opt: Option<&str>,
    to_pc_opt: Option<&str>,
) -> Result<copy_archive::ArchiveOutcome, String> {
    let dir = live_copy::records_dir();
    let now = store::now();
    let records = live_copy::load_all_at(&dir);
    let existing = live_copy::find_record_for(&records, project_key, project_key, &report.source)
        .or_else(|| live_copy::find_record_for(&records, project_key, project_key, &report.target))
        .cloned();
    let local_pc = files::local_pc_id();
    let (pid, pname, project_home_pc, local_name) = match live_project_info(project_key) {
        Ok((id, name, _path, home_pc, local)) => (id, name, home_pc, local),
        Err(_) => (
            String::new(),
            project_key.to_string(),
            local_pc.clone(),
            local_pc.clone(),
        ),
    };
    let mut rec = match existing {
        Some(r) => r,
        None => {
            let from_pc = from_pc_opt
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if project_home_pc.trim().is_empty() {
                        local_name.clone()
                    } else {
                        project_home_pc.clone()
                    }
                });
            live_copy::create_or_load_at(&dir, &pid, &pname, &from_pc, &report.source, now)?
        }
    };
    let old_pc = from_pc_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| live_pc_for_path(&rec, &report.source, &local_name));
    let new_pc = to_pc_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| live_pc_for_path(&rec, &report.target, &local_name));
    copy_archive::archive_old_after_verify_at(
        &dir,
        &mut rec,
        report,
        &old_pc,
        &report.source,
        &new_pc,
        &report.target,
        now,
    )
}

fn cmd_verify_transfer(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut from_pc: Option<String> = None;
    let mut to_pc: Option<String> = None;
    let mut no_archive = false;
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--no-archive" => no_archive = true,
            "--from" | "--to" | "--from-pc" | "--to-pc" => {
                i += 1;
                if i >= args.len() {
                    verify_transfer_usage();
                    return 2;
                }
                match a {
                    "--from" => from = Some(args[i].clone()),
                    "--to" => to = Some(args[i].clone()),
                    "--from-pc" => from_pc = Some(args[i].clone()),
                    _ => to_pc = Some(args[i].clone()),
                }
            }
            other if other.starts_with("--from=") => {
                from = Some(other["--from=".len()..].to_string())
            }
            other if other.starts_with("--to=") => {
                to = Some(other["--to=".len()..].to_string())
            }
            other if other.starts_with("--from-pc=") => {
                from_pc = Some(other["--from-pc=".len()..].to_string())
            }
            other if other.starts_with("--to-pc=") => {
                to_pc = Some(other["--to-pc=".len()..].to_string())
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if key.is_some() {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
                key = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(project) = key else {
        verify_transfer_usage();
        return 2;
    };
    let Some(to_arg) = to else {
        eprintln!("--to <path> is required for verify-transfer");
        return 2;
    };
    let source_path = if let Some(f) = from {
        std::path::PathBuf::from(f)
    } else {
        let d = discover::run();
        for w in &d.warnings {
            eprintln!("warning: {}", w);
        }
        match find_project(&d.projects, &project) {
            Ok(p) => std::path::PathBuf::from(&p.path),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    };
    let report = transfer_verify::verify(
        source_path.as_path(),
        std::path::Path::new(&to_arg),
        &project,
    );
    let ok = report.ok;
    let archive = if ok && !no_archive {
        Some(archive_verified_copy(
            &project,
            &report,
            from_pc.as_deref(),
            to_pc.as_deref(),
        ))
    } else {
        None
    };
    if json_out {
        let archive_json = match &archive {
            Some(Ok(out)) => serde_json::json!({"ok": true, "outcome": out, "message": out.message}),
            Some(Err(e)) => serde_json::json!({"ok": false, "error": e}),
            None => serde_json::Value::Null,
        };
        let out = serde_json::json!({"ok": ok, "report": report, "archive": archive_json});
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format verification report: {}", e);
                return 1;
            }
        }
    } else {
        println!(
            "Transfer verification for {} ({} -> {})",
            report.project, report.source, report.target
        );
        println!("  result: {}", if ok { "VERIFIED" } else { "FAILED" });
        println!(
            "  file count: source {}, target {} ({})",
            report.source_files,
            report.target_files,
            if report.file_count_match { "match" } else { "mismatch" }
        );
        println!(
            "  checksums: {} ({} file(s), {} bytes checked)",
            if report.checksums_match { "match" } else { "mismatch" },
            report.files_checked,
            report.bytes_checked
        );
        println!(
            "  open test: {} ({} zip archive(s) checked)",
            if report.open_test_ok { "pass" } else { "fail" },
            report.zip_archives_checked
        );
        if report.git_repo {
            let src = if report.source_commit.is_empty() {
                "none".to_string()
            } else {
                report.source_commit.chars().take(8).collect()
            };
            let dst = if report.target_commit.is_empty() {
                "none".to_string()
            } else {
                report.target_commit.chars().take(8).collect()
            };
            println!(
                "  git: fsck {}; source commit {}, target commit {}{}",
                if report.git_fsck_ok { "ok" } else { "failed" },
                src,
                dst,
                if report.git_branch.is_empty() {
                    String::new()
                } else {
                    format!(" (branch {})", report.git_branch)
                }
            );
        } else {
            println!("  git: not a Git repository");
        }
        if !ok {
            println!("  stopped at: {}", report.stage);
            println!("  error: {}", report.error);
        }
        println!("  {}", report.message);
        if let Some(a) = &archive {
            match a {
                Ok(out) => println!("  archive: {}", out.message),
                Err(e) => println!("  archive warning: {}", e),
            }
        }
    }
    if ok { 0 } else { 1 }
}

fn transfer_source_usage() {
    eprintln!(
        "usage: fbx transfer-source explain <move|copy> [--json]\n\
         \x20      fbx transfer-source list [--json]\n\
         \x20      fbx transfer-source keep <project> [--from <path>] --to <path> [--mode move|copy] [--method M] [--from-pc PC] [--to-pc PC] [--json]\n\
         \x20      fbx transfer-source delete-source <id> --confirm-source-delete [--json]\n\
         \x20      fbx transfer-source rollback <id> [--json]"
    );
}

fn cmd_transfer_source(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut confirm_delete = false;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut mode = "copy".to_string();
    let mut method = "local-transfer".to_string();
    let mut from_pc = String::new();
    let mut to_pc = String::new();
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--confirm-source-delete" | "--yes" => confirm_delete = true,
            "--from" | "--to" | "--mode" | "--method" | "--from-pc" | "--to-pc" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("{} needs a value", a);
                    return 2;
                };
                match a {
                    "--from" => from = Some(v.clone()),
                    "--to" => to = Some(v.clone()),
                    "--mode" => mode = v.clone(),
                    "--method" => method = v.clone(),
                    "--from-pc" => from_pc = v.clone(),
                    "--to-pc" => to_pc = v.clone(),
                    _ => {}
                }
            }
            other if other.starts_with("--from=") => from = Some(other["--from=".len()..].to_string()),
            other if other.starts_with("--to=") => to = Some(other["--to=".len()..].to_string()),
            other if other.starts_with("--mode=") => mode = other["--mode=".len()..].to_string(),
            other if other.starts_with("--method=") => method = other["--method=".len()..].to_string(),
            other if other.starts_with("--from-pc=") => from_pc = other["--from-pc=".len()..].to_string(),
            other if other.starts_with("--to-pc=") => to_pc = other["--to-pc=".len()..].to_string(),
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    let Some(action) = positional.first().map(|s| s.to_ascii_lowercase()) else {
        transfer_source_usage();
        return 2;
    };
    match action.as_str() {
        "explain" => {
            let Some(m) = positional.get(1) else {
                transfer_source_usage();
                return 2;
            };
            let exp = transfer_source::explain_mode(m);
            if json_out {
                println!("{}", serde_json::json!({"ok": true, "explanation": exp}));
            } else {
                println!("{} - {}", exp.title, exp.plain);
                println!("  source: {}", exp.source_effect);
                println!("  target: {}", exp.target_effect);
                println!("  delete rule: {}", exp.delete_rule);
            }
            0
        }
        "list" => match transfer_source::load_all() {
            Ok(records) => {
                if json_out {
                    let rows: Vec<serde_json::Value> = records
                        .iter()
                        .map(transfer_source::record_json)
                        .collect();
                    println!("{}", serde_json::json!({"ok": true, "records": rows}));
                } else if records.is_empty() {
                    println!("no kept-source transfer records yet.");
                } else {
                    for rec in &records {
                        let v = transfer_source::record_json(rec);
                        println!(
                            "{}  {}  {}  mode {}  source {}\n  target: {}\n  {}",
                            rec.id,
                            rec.project,
                            v["source_state"].as_str().unwrap_or(""),
                            rec.mode,
                            rec.source_path,
                            rec.target_path,
                            v["state_text"].as_str().unwrap_or("")
                        );
                    }
                }
                0
            }
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        },
        "keep" => {
            let Some(project) = positional.get(1) else {
                transfer_source_usage();
                return 2;
            };
            let Some(to_arg) = to.clone() else {
                eprintln!("--to <path> is required for transfer-source keep");
                return 2;
            };
            let source_path = if let Some(f) = from.clone() {
                PathBuf::from(f)
            } else {
                let d = discover::run();
                match find_project(&d.projects, project) {
                    Ok(p) => PathBuf::from(&p.path),
                    Err(e) => {
                        eprintln!("{}", e);
                        return 1;
                    }
                }
            };
            let target_path = PathBuf::from(&to_arg);
            let report = transfer_verify::verify(
                source_path.as_path(),
                target_path.as_path(),
                project,
            );
            if !report.ok {
                if json_out {
                    println!(
                        "{}",
                        serde_json::json!({"ok": false, "report": report})
                    );
                } else {
                    eprintln!(
                        "source not recorded: verification failed at {}: {}",
                        report.stage, report.error
                    );
                }
                return 1;
            }
            match transfer_source::record_verified(
                project,
                &from_pc,
                &to_pc,
                source_path.as_path(),
                target_path.as_path(),
                &mode,
                &method,
                &report,
                store::now(),
            ) {
                Ok(rec) => {
                    if json_out {
                        println!(
                            "{}",
                            serde_json::json!({"ok": true, "record": transfer_source::record_json(&rec), "report": report})
                        );
                    } else {
                        println!("source kept: {} ({})", rec.source_path, rec.id);
                        println!("  {}", rec.mode_plain);
                        println!("  note: {}", rec.kept_note);
                        println!("  delete: {}", rec.delete_rule);
                        println!("  never moves: profiles, logins and secrets are excluded from the transfer list");
                    }
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "delete-source" => {
            let Some(id) = positional.get(1) else {
                transfer_source_usage();
                return 2;
            };
            match transfer_source::delete_source_after_approval(id, confirm_delete, store::now()) {
                Ok(rep) => {
                    audit::log(
                        audit::AuditKind::Delete,
                        "local",
                        audit::AuditResult::Ok,
                        &format!("transfer {} source files deleted: {}", rep.id, rep.deleted_files),
                    );
                    if json_out {
                        println!("{}", serde_json::json!({"ok": true, "report": rep}));
                    } else {
                        println!("{}", rep.message);
                    }
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "rollback" => {
            let Some(id) = positional.get(1) else {
                transfer_source_usage();
                return 2;
            };
            match transfer_source::rollback(id, store::now()) {
                Ok(rep) => {
                    if json_out {
                        println!("{}", serde_json::json!({"ok": true, "report": rep}));
                    } else {
                        println!("{}", rep.message);
                    }
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        other => {
            eprintln!("unknown transfer-source action: {}", other);
            transfer_source_usage();
            2
        }
    }
}

fn direct_transfer_usage() {
    eprintln!(
        "usage: fbx transfer-direct send <project> --file <path> --to <pc> [--url URL] [--token T] [--json]\n\
         \x20      fbx transfer-direct list [--url URL] [--token T] [--json]\n\
         \x20      fbx transfer-direct stop <id> [--url URL] [--token T] [--json]\n\
         \x20      fbx transfer-direct resume <id> [--url URL] [--token T] [--json]"
    );
}

fn cmd_transfer_direct(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut url = std::env::var("FBX_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
    let mut token = std::env::var("FBX_TOKEN").unwrap_or_default();
    let mut file = String::new();
    let mut to = String::new();
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--url" => {
                i += 1;
                match args.get(i) {
                    Some(v) => url = v.clone(),
                    None => {
                        eprintln!("--url needs a URL");
                        return 2;
                    }
                }
            }
            "--token" => {
                i += 1;
                match args.get(i) {
                    Some(v) => token = v.clone(),
                    None => {
                        eprintln!("--token needs a value");
                        return 2;
                    }
                }
            }
            "--file" | "-f" => {
                i += 1;
                match args.get(i) {
                    Some(v) => file = v.clone(),
                    None => {
                        eprintln!("--file needs a path");
                        return 2;
                    }
                }
            }
            "--to" => {
                i += 1;
                match args.get(i) {
                    Some(v) => to = v.clone(),
                    None => {
                        eprintln!("--to needs a PC id");
                        return 2;
                    }
                }
            }
            other if other.starts_with("--url=") => url = other["--url=".len()..].to_string(),
            other if other.starts_with("--token=") => token = other["--token=".len()..].to_string(),
            other if other.starts_with("--file=") => file = other["--file=".len()..].to_string(),
            other if other.starts_with("--to=") => to = other["--to=".len()..].to_string(),
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    if token.trim().is_empty() {
        token = saved_panel_token();
    }
    let tok = if token.trim().is_empty() { None } else { Some(token.trim()) };
    let base = url.trim_end_matches('/');
    let Some(action) = positional.first().map(String::as_str) else {
        direct_transfer_usage();
        return 2;
    };
    let print_reply = |status: u16, v: &serde_json::Value, ok_text: &str| -> i32 {
        if json_out {
            print_json_value(v.clone())
        } else if status == 200 {
            let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or(ok_text);
            println!("{}", msg);
            0
        } else {
            let err = v
                .get("error")
                .and_then(|x| x.as_str())
                .unwrap_or("request refused");
            eprintln!("refused ({}): {}", status, err);
            1
        }
    };
    match action {
        "send" => {
            let project = positional.get(1).cloned().unwrap_or_default();
            if project.trim().is_empty() || file.trim().is_empty() || to.trim().is_empty() {
                direct_transfer_usage();
                return 2;
            }
            let body = serde_json::json!({
                "project": project.trim(),
                "path": file.trim(),
                "to": to.trim()
            });
            match server::http_post(&format!("{}/api/direct/send", base), &body, tok) {
                Ok((status, v)) => print_reply(status, &v, "Direct transfer queued."),
                Err(e) => {
                    eprintln!("cannot queue direct transfer: {}", e);
                    1
                }
            }
        }
        "list" => match server::http_get(&format!("{}/api/direct/list", base), tok) {
            Ok((200, v)) => {
                if json_out {
                    return print_json_value(v);
                }
                let items = v.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default();
                println!("Bufferx direct transfers: {}", items.len());
                for it in &items {
                    let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let n = |k: &str| it.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
                    let extra = if !s("saved_path").is_empty() {
                        format!("  saved: {}", s("saved_path"))
                    } else if !s("error").is_empty() {
                        format!("  error: {}", s("error"))
                    } else {
                        String::new()
                    };
                    println!(
                        "{}  {:<8} {:>3}% ({}/{})  {} -> {}  [{}] {}{}",
                        s("id"),
                        s("status"),
                        n("percent"),
                        direct_transfer::human_bytes(n("offset")),
                        direct_transfer::human_bytes(n("bytes")),
                        s("from"),
                        s("to"),
                        s("project"),
                        s("name"),
                        extra
                    );
                }
                0
            }
            Ok((status, v)) => print_reply(status, &v, ""),
            Err(e) => {
                eprintln!("cannot list direct transfers: {}", e);
                1
            }
        },
        "stop" | "resume" => {
            let Some(id) = positional.get(1).cloned() else {
                direct_transfer_usage();
                return 2;
            };
            let body = serde_json::json!({"id": id.trim()});
            let path = if action == "stop" {
                "/api/direct/stop"
            } else {
                "/api/direct/resume"
            };
            match server::http_post(&format!("{}{}", base, path), &body, tok) {
                Ok((status, v)) => print_reply(
                    status,
                    &v,
                    if action == "stop" {
                        "Direct transfer stopping."
                    } else {
                        "Direct transfer queued again."
                    },
                ),
                Err(e) => {
                    eprintln!("cannot {} direct transfer: {}", action, e);
                    1
                }
            }
        }
        other => {
            eprintln!("unknown transfer-direct action: {}", other);
            direct_transfer_usage();
            2
        }
    }
}

fn snapshot_usage() {
    eprintln!(
        "usage: fbx snapshot pack <project> [--hub DIR] [--id ID] [--json]\n\
         \x20      fbx snapshot verify <id> [--hub DIR] [--json]\n\
         \x20      fbx snapshot return <id> [--hub DIR] [--json]\n\
         \x20      fbx snapshot apply <id> [--hub DIR] [--json]\n\
         \x20      fbx snapshot discard <id> [--hub DIR] [--json]\n\
         \x20      fbx snapshot show <id> [--hub DIR] [--json]\n\
         \x20      fbx snapshot map <id> <hub-path> [--hub DIR] [--json]"
    );
}

fn print_json_value(v: serde_json::Value) -> i32 {
    match serde_json::to_string_pretty(&v) {
        Ok(s) => {
            println!("{}", s);
            0
        }
        Err(e) => {
            eprintln!("cannot format JSON: {}", e);
            1
        }
    }
}

fn cmd_snapshot(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut hub = hub_snapshot::default_hub_dir();
    let mut id_opt: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json_out = true,
            "--hub" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--hub needs a folder");
                    return 2;
                }
                hub = std::path::PathBuf::from(&args[i]);
            }
            "--id" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--id needs a value");
                    return 2;
                }
                id_opt = Some(args[i].clone());
            }
            other if other.starts_with("--hub=") => {
                hub = std::path::PathBuf::from(&other["--hub=".len()..]);
            }
            other if other.starts_with("--id=") => {
                id_opt = Some(other["--id=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    let Some(sub) = positional.first().cloned() else {
        snapshot_usage();
        return 2;
    };
    let target_id = positional.get(1).cloned().or_else(|| id_opt.clone());
    match sub.as_str() {
        "pack" => {
            let Some(key) = positional.get(1) else {
                snapshot_usage();
                return 2;
            };
            let path = if std::path::Path::new(key).is_dir() {
                std::path::PathBuf::from(key)
            } else {
                let d = discover::run();
                for w in &d.warnings {
                    eprintln!("warning: {}", w);
                }
                match find_project(&d.projects, key) {
                    Ok(p) => std::path::PathBuf::from(&p.path),
                    Err(e) => {
                        eprintln!("{}", e);
                        return 1;
                    }
                }
            };
            match hub_snapshot::pack_snapshot_with_id(&path, "", &hub, id_opt.as_deref()) {
                Ok(m) => {
                    if json_out {
                        return print_json_value(serde_json::json!({"ok": true, "manifest": m}));
                    }
                    println!("Snapshot {} packed ({})", m.id, m.kind);
                    println!("  project: {} (root {})", m.project_id, m.root_name);
                    println!("  files: {} ({} bytes uncompressed)", m.total_files, m.total_bytes);
                    if let Some(c) = &m.base_commit {
                        println!("  base commit: {}", c);
                    }
                    if let Some(b) = &m.bundle_ref {
                        println!("  bundle: {}", b);
                    }
                    if let Some(a) = &m.archive_ref {
                        println!("  archive: {}", a);
                    }
                    if let Some(p) = m.path_map.first() {
                        println!("  workspace: {}", p.hub_root);
                    }
                    println!("  manifest sha256: {}", m.sha256);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "verify" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::verify_workspace(&hub, &id) {
                Ok(report) => {
                    let ok = report.ok;
                    if json_out {
                        return print_json_value(
                            serde_json::json!({"ok": ok, "report": report}),
                        );
                    }
                    println!(
                        "Snapshot {} verification: {}",
                        report.snapshot_id,
                        if ok { "ok" } else { "FAILED" }
                    );
                    println!(
                        "  files checked: {} · manifest hash: {}",
                        report.checked,
                        yes_no(report.manifest_ok)
                    );
                    for p in &report.missing {
                        println!("  missing: {}", p);
                    }
                    for p in &report.mismatched {
                        println!("  checksum mismatch: {}", p);
                    }
                    for p in &report.extra {
                        println!("  extra file in workspace: {}", p);
                    }
                    println!("  {}", report.message);
                    if ok { 0 } else { 1 }
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "return" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::return_patch(&hub, &id) {
                Ok(patch) => {
                    if json_out {
                        return print_json_value(serde_json::json!({"ok": true, "patch": patch}));
                    }
                    println!(
                        "Return patch for snapshot {} ({}): {} changed, {} added, {} deleted, {} artifact(s), {} conflict(s)",
                        patch.base_snapshot_id,
                        patch.apply_state,
                        patch.changed.len(),
                        patch.added.len(),
                        patch.deleted.len(),
                        patch.artifacts.len(),
                        patch.conflicts.len()
                    );
                    for f in &patch.changed {
                        println!("  changed: {} ({} bytes)", f.path, f.size);
                    }
                    for f in &patch.added {
                        println!("  added:   {} ({} bytes)", f.path, f.size);
                    }
                    for p in &patch.deleted {
                        println!("  deleted (not applied automatically): {}", p);
                    }
                    for f in &patch.artifacts {
                        println!("  artifact: {} ({} bytes)", f.path, f.size);
                    }
                    for p in &patch.conflicts {
                        println!("  conflict (home copy changed): {}", p);
                    }
                    println!("  home copy unchanged. Run `fbx snapshot apply {}` to accept or `fbx snapshot discard {}` to reject.", id, id);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "apply" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::apply_return(&hub, &id) {
                Ok(report) => {
                    if json_out {
                        return print_json_value(serde_json::json!({"ok": report.applied, "report": report}));
                    }
                    println!("Snapshot {}: {}", report.snapshot_id, report.message);
                    for p in &report.written {
                        println!("  wrote: {}", p);
                    }
                    for p in &report.deleted_not_applied {
                        println!("  deletion not applied: {}", p);
                    }
                    for p in &report.artifacts_not_applied {
                        println!("  artifact saved only: {}", p);
                    }
                    println!("  state: {}", report.apply_state);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "discard" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::discard_return(&hub, &id) {
                Ok(patch) => {
                    if json_out {
                        return print_json_value(serde_json::json!({"ok": true, "patch": patch}));
                    }
                    println!(
                        "Snapshot {} discarded ({}): hub workspace and returned files removed; home copy unchanged.",
                        patch.base_snapshot_id, patch.apply_state
                    );
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "show" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::load_manifest(&hub, &id) {
                Ok(m) => {
                    if json_out {
                        return print_json_value(serde_json::json!({"ok": true, "manifest": m}));
                    }
                    println!("Snapshot {} ({})", m.id, m.kind);
                    println!("  project: {} (root {})", m.project_id, m.root_name);
                    println!(
                        "  files: {} ({} bytes) · created {}",
                        m.total_files, m.total_bytes, m.created
                    );
                    if let Some(c) = &m.base_commit {
                        println!("  base commit: {}", c);
                    }
                    if let Some(b) = &m.bundle_ref {
                        println!("  bundle: {}", b);
                    }
                    if let Some(a) = &m.archive_ref {
                        println!("  archive: {}", a);
                    }
                    for p in &m.path_map {
                        println!("  map: {} -> {}", p.hub_root, p.local_root);
                    }
                    println!("  manifest sha256: {}", m.sha256);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "map" => {
            let Some(id) = target_id else {
                snapshot_usage();
                return 2;
            };
            let Some(hub_path) = positional.get(2) else {
                snapshot_usage();
                return 2;
            };
            match hub_snapshot::map_hub_to_local(&hub, &id, hub_path) {
                Ok(local) => {
                    if json_out {
                        return print_json_value(serde_json::json!({
                            "ok": true,
                            "snapshot_id": id,
                            "hub_path": hub_path,
                            "local_path": local,
                        }));
                    }
                    println!("{}", local);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        other => {
            eprintln!("unknown snapshot command: {}\n", other);
            snapshot_usage();
            2
        }
    }
}

fn yes_no(v: bool) -> &'static str {
    if v { "ok" } else { "FAILED" }
}


fn find_project<'a>(
    projects: &'a [discover::ProjectInfo],
    key: &str,
) -> Result<&'a discover::ProjectInfo, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("project name, id or path is empty".to_string());
    }
    let norm = |s: &str| {
        s.replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    let nk = norm(k);
    if let Some(p) = projects.iter().find(|p| norm(&p.path) == nk) {
        return Ok(p);
    }
    if let Some(p) = projects
        .iter()
        .find(|p| p.id.as_deref().map(|id| id.eq_ignore_ascii_case(k)).unwrap_or(false))
    {
        return Ok(p);
    }
    let by_name: Vec<&discover::ProjectInfo> = projects
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(k))
        .collect();
    match by_name.len() {
        1 => Ok(by_name[0]),
        0 => Err(format!(
            "project not found: {} (run `fbx projects` to list projects)",
            k
        )),
        _ => Err(format!(
            "project name {} matches {} projects; use the full path or project id: {}",
            k,
            by_name.len(),
            by_name
                .iter()
                .map(|p| p.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn actor_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "local".to_string())
}

fn show_policy(p: &discover::ProjectInfo, file: &Option<policy::Policy>, pol: &policy::Policy, json_out: bool) -> i32 {
    if json_out {
        let out = serde_json::json!({
            "project": p,
            "policy": pol,
            "policy_file": file.is_some(),
            "policy_path": policy::file_path(&p.path),
        });
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format policy: {}", e);
                return 1;
            }
        }
        return 0;
    }
    let source = if file.is_some() { "file" } else { "default D1" };
    let allowed = if pol.allowed_accounts.is_empty() {
        if pol.policy == policy::Kind::Shared {
            "all accounts".to_string()
        } else {
            "-".to_string()
        }
    } else {
        pol.allowed_accounts.join(", ")
    };
    let locked = p
        .account_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("-");
    println!("Project: {}", p.name);
    println!("  path: {}", p.path);
    println!("  id: {}", p.id.as_deref().unwrap_or("-"));
    println!("  policy: {} ({})", pol.policy.as_str(), source);
    println!("  allowed accounts: {}", allowed);
    println!("  locked account: {}", locked);
    if file.is_some() {
        println!("  policy file: {}", policy::file_path(&p.path).display());
    } else {
        println!("  policy file: none (using default D1)");
    }
    0
}

fn cmd_policy(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut positional: Vec<String> = Vec::new();
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other if other.starts_with("--") => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
    }
    if positional.is_empty() {
        eprintln!(
            "usage: fbx policy <project> [--json]\n       fbx policy <project> exclusive [account]\n       fbx policy <project> shared [account,...]"
        );
        return 2;
    }
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let p = match find_project(&d.projects, &positional[0]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if positional.len() == 1 {
        let file = match policy::load(&p.path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let pol = policy::effective(file.as_ref(), p.account_id.as_deref(), p.api_host.as_deref());
        return show_policy(p, &file, &pol, json_out);
    }
    let kind = match policy::parse_kind(&positional[1]) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    let mut accounts = positional[2..].to_vec();
    if kind == policy::Kind::Exclusive && accounts.is_empty() {
        match p.account_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(a) => accounts.push(a.to_string()),
            None => {
                eprintln!("exclusive policy needs an account id (this project has no locked account)");
                return 2;
            }
        }
    }
    if !p.exists {
        eprintln!("project folder is missing: {}", p.path);
        return 1;
    }
    let pol = match policy::set_policy(&p.path, kind, &accounts, &actor_name()) {
        Ok(pol) => pol,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let file = policy::load(&p.path).unwrap_or(None);
    if json_out {
        return show_policy(p, &file, &pol, true);
    }
    println!("Saved {} policy for {} ({})", pol.policy.as_str(), p.name, policy::file_path(&p.path).display());
    show_policy(p, &file, &pol, false)
}

fn format_needs_line(n: &needs::NeedsInfo) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !n.tools.is_empty() {
        parts.push(format!("tools={}", n.tools.join("+")));
    }
    if !n.versions.is_empty() {
        let versions = n
            .versions
            .iter()
            .map(|(k, v)| format!("{}>={}", k, v))
            .collect::<Vec<_>>()
            .join("+");
        parts.push(format!("versions={}", versions));
    }
    if n.gpu {
        parts.push("gpu".to_string());
    }
    if !n.os.is_empty() {
        parts.push(format!("os={}", n.os));
    }
    if let Some(gb) = n.min_ram_gb {
        parts.push(format!("ram>={}GB", gb));
    }
    if let Some(gb) = n.min_disk_gb {
        parts.push(format!("disk>={}GB", gb));
    }
    if !n.notes.is_empty() {
        parts.push(format!("notes={}", n.notes));
    }
    if !n.error.is_empty() {
        parts.push(format!("needs_error={}", n.error));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("  needs {}", parts.join(" "))
    }
}

fn join_or_dash(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_string()
    } else {
        items.join(", ")
    }
}

fn show_needs(p: &discover::ProjectInfo, json_out: bool) -> i32 {
    let n = &p.needs;
    if json_out {
        let out = serde_json::json!({
            "project": {
                "name": p.name,
                "id": p.id,
                "path": p.path,
            },
            "needs": n,
        });
        match serde_json::to_string_pretty(&out) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format needs: {}", e);
                return 1;
            }
        }
        return 0;
    }
    println!("Project: {}", p.name);
    println!("  path: {}", p.path);
    println!(
        "  needs file: {} ({})",
        if n.file { "present" } else { "none" },
        n.path
    );
    if !n.error.is_empty() {
        println!("  error: {}", n.error);
    }
    println!("  detected tools: {}", join_or_dash(&n.detected_tools));
    println!("  added tools: {}", join_or_dash(&n.added_tools));
    println!("  removed tools: {}", join_or_dash(&n.removed_tools));
    println!("  tools: {}", join_or_dash(&n.tools));
    if n.versions.is_empty() {
        println!("  versions: -");
    } else {
        let versions = n
            .versions
            .iter()
            .map(|(k, v)| format!("{} {}", k, v))
            .collect::<Vec<_>>()
            .join(", ");
        println!("  versions: {}", versions);
    }
    println!("  gpu: {}", if n.gpu { "yes" } else { "no" });
    println!(
        "  os: {}",
        if n.os.is_empty() { "-" } else { &n.os }
    );
    println!(
        "  min ram gb: {}",
        n.min_ram_gb
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string())
    );
    println!(
        "  min disk gb: {}",
        n.min_disk_gb
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string())
    );
    println!(
        "  notes: {}",
        if n.notes.is_empty() { "-" } else { &n.notes }
    );
    if n.actions.is_empty() {
        println!("  actions: -");
    } else {
        println!("  actions:");
        for action in needs::ACTIONS {
            if let Some(a) = n.actions.get(action) {
                let notes = if a.notes.is_empty() {
                    String::new()
                } else {
                    format!(" notes={}", a.notes)
                };
                println!(
                    "    {}: tools={} gpu={} source={}{}",
                    action,
                    join_or_dash(&a.tools),
                    if a.gpu { "yes" } else { "no" },
                    a.source,
                    notes
                );
            }
        }
    }
    if !n.extra.is_empty() {
        println!(
            "  other fields: {}",
            serde_json::to_string(&n.extra).unwrap_or_default()
        );
    }
    0
}

fn print_route(route: &router::RouteDecision, project_name: &str) {
    println!(
        "Route for {} (action {}, account {}): {}",
        project_name,
        route.action,
        if route.account.is_empty() {
            "any allowed"
        } else {
            route.account.as_str()
        },
        match route.outcome.as_str() {
            "suggested" => "suggested",
            "transfer" => "suggested with transfer offer",
            "waiting" => "waiting list",
            _ => "no PC matches",
        }
    );
    if let Some(pc) = &route.pc_name {
        println!("  PC: {}", pc);
        for r in &route.reasons {
            println!("  reason: {}", r);
        }
        if let Some(offer) = &route.transfer_offer {
            println!("  transfer: {}", offer.reason);
            println!("  command: {}", offer.command);
        }
    }
    if let Some(w) = &route.waiting {
        println!("  waiting: {}", w.reason);
        for f in &w.full_pcs {
            println!("  full: {} {}/{} copies in use", f.name, f.used, f.max);
        }
        for a in &w.next_actions {
            println!("  next: {}", a);
        }
    }
    if !route.missing.is_empty() {
        println!("  missing: {}", join_or_dash(&route.missing));
    }
    if let Some(nm) = &route.no_match {
        for a in &nm.next_actions {
            println!("  next: {}", a);
        }
    }
    for c in &route.candidates {
        if c.ok {
            println!(
                "  {}: score {} ({})",
                c.name,
                c.score,
                c.reasons.join("; ")
            );
        } else {
            println!("  {}: missing {}", c.name, c.missing.join(", "));
        }
    }
    println!("  Bufferx only suggests. A human starts every task; no prompt text is sent.");
}

fn cmd_route(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut account_arg: Option<String> = None;
    let mut action_arg: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--account" | "-a" => {
                i += 1;
                match args.get(i) {
                    Some(v) => account_arg = Some(v.clone()),
                    None => {
                        eprintln!("usage: fbx route <project|task-id> [--account ACCOUNT] [--action <action>] [--json]");
                        return 2;
                    }
                }
            }
            "--action" => {
                i += 1;
                match args.get(i) {
                    Some(v) => action_arg = Some(v.clone()),
                    None => {
                        eprintln!("usage: fbx route <project|task-id> [--account ACCOUNT] [--action <action>] [--json]");
                        return 2;
                    }
                }
            }
            other if other.starts_with("--account=") => {
                account_arg = Some(other["--account=".len()..].to_string());
            }
            other if other.starts_with("--action=") => {
                action_arg = Some(other["--action=".len()..].to_string());
            }
            other if other.starts_with("--") => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        eprintln!("usage: fbx route <project|task-id> [--account ACCOUNT] [--action start|edit|build|test|run|render] [--json]");
        return 2;
    }
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let st = jobs::load_state(&d.pc.name);
    let tstore = tasks::load_store();
    let key = positional[0].clone();
    let (project, account, action, exclude) = if let Some(t) = tasks::find_task(&tstore, &key) {
        let pkey = if t.project_path.trim().is_empty() {
            t.project.clone()
        } else {
            t.project_path.clone()
        };
        let p = match tasks::resolve_project(&d, &pkey) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        (
            p,
            account_arg.unwrap_or_else(|| t.account.clone()),
            action_arg.unwrap_or_else(|| {
                if t.action.trim().is_empty() {
                    "start".to_string()
                } else {
                    t.action.clone()
                }
            }),
            Some(t.id.clone()),
        )
    } else {
        let p = match tasks::resolve_project(&d, &key) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        (
            p,
            account_arg.unwrap_or_default(),
            action_arg.unwrap_or_else(|| "start".to_string()),
            None,
        )
    };
    let action = match router::check_action(&action) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    let route = router::route_project(
        &d,
        Some(&st),
        &tstore.tasks,
        &project,
        &account,
        &action,
        exclude.as_deref(),
    );
    if json_out {
        match serde_json::to_string_pretty(&serde_json::json!({"ok": true, "route": route})) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format route: {}", e);
                return 1;
            }
        }
        return 0;
    }
    print_route(&route, &project.name);
    0
}

fn cmd_where(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut action = "start".to_string();
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--action" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("usage: fbx where <project> [--action <action>] [--json]");
                    return 2;
                }
                action = args[i].clone();
            }
            other if other.starts_with("--action=") => {
                action = other["--action=".len()..].to_string();
            }
            other if other.starts_with("--") => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        eprintln!("usage: fbx where <project> [--action start|edit|build|test|run|render] [--json]");
        return 2;
    }
    if needs::normalize_action(&action).is_none() {
        eprintln!(
            "unknown action: {} (use start, edit, build, test, run or render)",
            action
        );
        return 2;
    }
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let p = match find_project(&d.projects, &positional[0]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let st = jobs::load_state(&d.pc.name);
    let now = store::now();
    let mut cands = where_engine::candidates(&d, Some(&st), now);
    where_engine::apply_project(&mut cands, p);
    let decision = where_engine::suggest(p, &action, &cands);
    if json_out {
        match serde_json::to_string_pretty(&decision) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format where decision: {}", e);
                return 1;
            }
        }
        return 0;
    }
    match &decision.choice {
        Some(_) => {
            println!(
                "Where for {} (action {}): {}",
                p.name,
                decision.action,
                decision.pc_name.as_deref().unwrap_or("-")
            );
            for r in &decision.reasons {
                println!("  reason: {}", r);
            }
        }
        None => {
            println!(
                "Where for {} (action {}): no PC matches",
                p.name, decision.action
            );
            println!("  missing: {}", join_or_dash(&decision.missing));
            if let Some(nm) = &decision.no_match {
                println!("  next actions:");
                for g in &nm.guide {
                    println!("    - install guide for {}: {}", g.need, g.action);
                }
                println!("    - move project: {}", nm.move_project);
                if nm.picks.is_empty() {
                    println!(
                        "    - pick another PC: no other PCs are known yet. Pair a PC or run fbx discover."
                    );
                } else {
                    for pick in &nm.picks {
                        println!("    - {}", pick.warning);
                    }
                }
            }
        }
    }
    for c in &decision.candidates {
        if c.ok {
            println!(
                "  {}: score {} ({})",
                c.name,
                c.score,
                join_or_dash(&c.reasons)
            );
        } else {
            println!("  {}: missing {}", c.name, join_or_dash(&c.missing));
        }
    }
    0
}

fn task_usage() {
    println!(
        "Usage:
  fbx task create <project> --account <account> [--action start|edit|build|test|run|render] [--note \"text\"] [--json]
  fbx task list [--json]
  fbx task show <id> [--json]
  fbx task start <id> --confirm-human [--pc PC] [--job J003] [--json]
  fbx task cancel <id> [--json]

Tasks are created and started by a human. A task is visible before start.
Creating a task asks Where for the best PC first; no files move and no prompt text is
stored or sent. Starting records the human's start only; the human does the work in
the real Freebuff window."
    );
}

fn print_task(task: &tasks::Task) {
    println!("Task {}  {}  {}", task.id, task.state, task.project);
    if !task.project_path.is_empty() {
        println!("  project: {}", task.project_path);
    }
    println!("  account: {}", task.account);
    println!("  action: {}", task.action);
    if !task.note.is_empty() {
        println!("  note: {}", task.note);
    }
    match &task.suggested_pc {
        Some(pc) => {
            println!(
                "  where: {}",
                task.suggested_pc_name.as_deref().unwrap_or(pc)
            );
            for r in &task.suggested_reasons {
                println!("    reason: {}", r);
            }
        }
        None => {
            println!(
                "  where: no PC matches{}",
                if task.suggested_missing.is_empty() {
                    String::new()
                } else {
                    format!(" (missing: {})", task.suggested_missing.join(", "))
                }
            );
            for n in task.suggested_next.iter().take(4) {
                println!("    next: {}", n);
            }
        }
    }
    println!("  created: {} by {}", audit::format_time(task.created), task.created_by);
    if let Some(pc) = &task.chosen_pc {
        println!(
            "  started: {} by {} on {}",
            task.started.map(audit::format_time).unwrap_or_else(|| "-".to_string()),
            task.started_by.as_deref().unwrap_or("human"),
            task.chosen_pc_name.as_deref().unwrap_or(pc)
        );
    }
    if let Some(link) = &task.log_link {
        println!("  log: {}", link);
    }
}

fn cmd_task(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("create") | Some("add") | Some("new") => cmd_task_create(&args[1..]),
        Some("list") | Some("ls") => cmd_task_list(&args[1..]),
        Some("show") => cmd_task_show(&args[1..]),
        Some("start") => cmd_task_start(&args[1..]),
        Some("cancel") | Some("stop") => cmd_task_cancel(&args[1..]),
        _ => {
            task_usage();
            2
        }
    }
}

fn cmd_task_create(args: &[String]) -> i32 {
    let mut project = String::new();
    let mut account = String::new();
    let mut action = "start".to_string();
    let mut note = String::new();
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--account" | "-a" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    account = v.clone();
                } else {
                    eprintln!("--account needs an account id, label or email");
                    return 2;
                }
            }
            "--action" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    action = v.clone();
                } else {
                    eprintln!("--action needs start, edit, build, test, run or render");
                    return 2;
                }
            }
            "--note" | "-n" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    note = v.clone();
                } else {
                    eprintln!("--note needs text");
                    return 2;
                }
            }
            "--json" => json_out = true,
            other if other.starts_with("--") => {
                let low = other.trim_start_matches('-').to_ascii_lowercase();
                if ["prompt", "prompt-text", "command", "submit", "input", "message"].contains(&low.as_str()) {
                    eprintln!("Tasks do not hold prompt text. Bufferx never submits prompts; write the prompt in the real Freebuff window.");
                } else {
                    eprintln!("unexpected argument: {}", other);
                }
                return 2;
            }
            other if project.is_empty() => project = other.to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if project.is_empty() {
        eprintln!("usage: fbx task create <project> --account <account> [--action start|edit|build|test|run|render] [--note \"text\"] [--json]");
        return 2;
    }
    let d = discover::run();
    let p = match tasks::resolve_project(&d, &project) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let st = jobs::load_state(&d.pc.name);
    let now = store::now();
    let mut tstore = tasks::load_store();
    let route = router::route_project(
        &d,
        Some(&st),
        &tstore.tasks,
        &p,
        &account,
        &action,
        None,
    );
    let input = tasks::CreateInput {
        project: project.clone(),
        account,
        action,
        note,
    };
    let task = match tasks::add_routed_task(&mut tstore, &input, &p, &route, now) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if let Err(e) = tasks::save_store(&tstore) {
        eprintln!("{}", e);
        return 1;
    }
    if json_out {
        println!(
            "{}",
            serde_json::json!({"ok": true, "task": task, "where": route.to_decision(), "route": route})
        );
        return 0;
    }
    println!("Task {} created (visible before start)", task.id);
    print_task(&task);
    println!(
        "Start it by hand: fbx task start {} --confirm-human (Bufferx never starts Freebuff or sends a prompt)",
        task.id
    );
    0
}

fn cmd_waiting(args: &[String]) -> i32 {
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let st = jobs::load_state(&d.pc.name);
    let list = waiting_list::build_for(&d, Some(&st), store::now());
    if json_out {
        match serde_json::to_string_pretty(&serde_json::json!({"ok": true, "waiting": list})) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format waiting list: {}", e);
                return 1;
            }
        }
        return 0;
    }
    print_waiting_list(&list);
    0
}

fn print_waiting_list(list: &waiting_list::WaitingList) {
    println!(
        "Waiting list across {} PC(s): {} item(s), {} ready, {} waiting",
        list.pcs.len(),
        list.count,
        list.ready_count,
        list.waiting_count
    );
    for s in &list.pcs {
        println!(
            "  {}: {}/{} copies in use ({}, {} running, {} ready tasks){} · {}",
            s.name,
            s.used,
            s.max_copies,
            if s.online { "online" } else { "offline" },
            s.running_copies,
            s.pending_tasks,
            if s.full { " · FULL" } else { "" },
            if s.free == 1 {
                "1 free slot".to_string()
            } else {
                format!("{} free slots", s.free)
            }
        );
    }
    if list.entries.is_empty() {
        println!("  No created tasks in the waiting list.");
    } else {
        for e in &list.entries {
            match e.status.as_str() {
                "ready" => println!(
                    "  #{} {}  ready on {}  {}  {}  account {} · {}",
                    e.position,
                    e.task_id,
                    e.pc_name.as_deref().unwrap_or("-"),
                    e.project,
                    e.action,
                    e.account,
                    e.reason
                ),
                _ => println!(
                    "  #{} {}  waits #{}  {}  {}  account {} · {}",
                    e.position,
                    e.task_id,
                    e.waiting_position.unwrap_or(e.position),
                    e.project,
                    e.action,
                    e.account,
                    e.reason
                ),
            }
            for n in e.next_actions.iter().take(3) {
                println!("      next: {}", n);
            }
        }
    }
    println!("  {}", list.note);
}

fn cmd_task_list(args: &[String]) -> i32 {
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let store = tasks::load_store();
    if json_out {
        println!(
            "{}",
            serde_json::json!({"ok": true, "count": store.tasks.len(), "tasks": store.tasks})
        );
        return 0;
    }
    if store.tasks.is_empty() {
        println!("No tasks yet. Create one with: fbx task create <project> --account <account> --action build");
        return 0;
    }
    for t in store.tasks.iter().rev() {
        let where_txt = match &t.suggested_pc {
            Some(pc) => format!("where {}", t.suggested_pc_name.as_deref().unwrap_or(pc)),
            None => "where no PC matches".to_string(),
        };
        let note = if t.note.is_empty() {
            String::new()
        } else {
            format!("  note: {}", t.note)
        };
        println!(
            "{}  {}  {}  {}  account {}  {}{}",
            t.id, t.state, t.project, t.action, t.account, where_txt, note
        );
    }
    0
}

fn cmd_task_show(args: &[String]) -> i32 {
    let mut id = String::new();
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other if !other.starts_with('-') && id.is_empty() => id = other.to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    if id.is_empty() {
        eprintln!("usage: fbx task show <id> [--json]");
        return 2;
    }
    let store = tasks::load_store();
    let task = match tasks::find_task(&store, &id) {
        Some(t) => t,
        None => {
            eprintln!("no such task: {}", id);
            return 1;
        }
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(task).unwrap_or_default());
    } else {
        print_task(task);
    }
    0
}

fn cmd_task_start(args: &[String]) -> i32 {
    let mut id = String::new();
    let mut confirm = false;
    let mut pc_arg: Option<String> = None;
    let mut job_arg: Option<String> = None;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--confirm-human" => confirm = true,
            "--json" => json_out = true,
            "--pc" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    pc_arg = Some(v.clone());
                } else {
                    eprintln!("--pc needs a PC id or name");
                    return 2;
                }
            }
            "--job" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    job_arg = Some(v.clone());
                } else {
                    eprintln!("--job needs a job id, for example J003");
                    return 2;
                }
            }
            other if other.starts_with("--") => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other if id.is_empty() => id = other.to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if id.is_empty() {
        eprintln!("usage: fbx task start <id> --confirm-human [--pc PC] [--job J003] [--json]");
        return 2;
    }
    if !confirm {
        eprintln!("Starting a task is a human action. Add --confirm-human to record your start.");
        return 2;
    }
    let d = discover::run();
    let st = jobs::load_state(&d.pc.name);
    let now = store::now();
    let cands = where_engine::candidates(&d, Some(&st), now);
    let mut tstore = tasks::load_store();
    let existing = match tasks::find_task(&tstore, &id) {
        Some(t) => t.clone(),
        None => {
            eprintln!("no such task: {}", id);
            return 1;
        }
    };
    let route_opt = router::route_task(&d, Some(&st), &tstore.tasks, &existing).ok();
    let chosen = match &pc_arg {
        Some(key) => match tasks::match_pc(&cands, key) {
            Some(v) => {
                if let Some(rt) = &route_opt {
                    match rt.candidates.iter().find(|c| c.pc.eq_ignore_ascii_case(&v.0)) {
                        Some(r) if r.ok => {}
                        Some(r) => {
                            eprintln!(
                                "PC {} cannot run task {}: {}",
                                key,
                                existing.id,
                                r.missing.join(", ")
                            );
                            return 1;
                        }
                        None => {
                            eprintln!("PC {} is not a candidate for task {}", key, existing.id);
                            return 1;
                        }
                    }
                }
                Some(v)
            }
            None => {
                let known: Vec<String> = cands.iter().map(|c| c.pc.clone()).collect();
                eprintln!("unknown PC: {} (known PCs: {})", key, known.join(", "));
                return 1;
            }
        },
        None => match &route_opt {
            Some(rt) => match &rt.choice {
                Some(pc) => Some((
                    pc.clone(),
                    rt.pc_name
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| pc.clone()),
                )),
                None => {
                    if let Some(w) = &rt.waiting {
                        eprintln!("task {} waits: {}", existing.id, w.reason);
                    } else {
                        eprintln!(
                            "no PC can run task {}: {}",
                            existing.id,
                            rt.missing.join(", ")
                        );
                    }
                    return 1;
                }
            },
            None => None,
        },
    };
    let job = job_arg.map(|j| j.trim().to_string()).filter(|j| !j.is_empty());
    if let Some(j) = &job {
        if !tasks::job_exists(&st, j) {
            eprintln!("no such job: {} (queue a job first with fbx job add)", j);
            return 1;
        }
    }
    let log_link = job
        .as_ref()
        .map(|j| format!("panel Work tab · job {}", j.to_ascii_uppercase()));
    let task = match tasks::start_task(&mut tstore, &id, confirm, chosen, job, log_link, now) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if let Err(e) = tasks::save_store(&tstore) {
        eprintln!("{}", e);
        return 1;
    }
    if json_out {
        println!("{}", serde_json::json!({"ok": true, "task": task}));
        return 0;
    }
    println!(
        "Task {} started by human on {}",
        task.id,
        task.chosen_pc_name.as_deref().unwrap_or("-")
    );
    println!("  Bufferx did not start Freebuff, move files or submit a prompt text.");
    println!(
        "  Do the task by hand in the real Freebuff window on {}.",
        task.chosen_pc_name.as_deref().unwrap_or("that PC")
    );
    if let Some(link) = &task.log_link {
        println!("  log: {}", link);
    }
    0
}

fn cmd_task_cancel(args: &[String]) -> i32 {
    let mut id = String::new();
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other if !other.starts_with('-') && id.is_empty() => id = other.to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    if id.is_empty() {
        eprintln!("usage: fbx task cancel <id> [--json]");
        return 2;
    }
    let mut tstore = tasks::load_store();
    let task = match tasks::cancel_task(&mut tstore, &id, store::now()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if let Err(e) = tasks::save_store(&tstore) {
        eprintln!("{}", e);
        return 1;
    }
    if json_out {
        println!("{}", serde_json::json!({"ok": true, "task": task}));
    } else {
        println!("Task {} cancelled", task.id);
    }
    0
}

fn cmd_hooks(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut check = false;
    let mut confirm = false;
    let mut disable_id: Option<String> = None;
    let mut enable_id: Option<String> = None;
    let mut reason = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--check" => check = true,
            "--confirm" => confirm = true,
            "--disable" => {
                i += 1;
                match args.get(i) {
                    Some(v) => disable_id = Some(v.clone()),
                    None => {
                        eprintln!("--disable needs a hook id");
                        return 2;
                    }
                }
            }
            "--enable" => {
                i += 1;
                match args.get(i) {
                    Some(v) => enable_id = Some(v.clone()),
                    None => {
                        eprintln!("--enable needs a hook id");
                        return 2;
                    }
                }
            }
            "--reason" => {
                i += 1;
                match args.get(i) {
                    Some(v) => reason = v.clone(),
                    None => {
                        eprintln!("--reason needs some text");
                        return 2;
                    }
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let hooks = hooks::registry();
    if let Err(e) = hooks::validate_registry(&hooks) {
        eprintln!("{}", e);
        return 1;
    }
    let mut state = hooks::load();
    let now = store::now();
    if let Some(id) = disable_id {
        if let Err(e) = hooks::disable(&mut state, &id, &reason) {
            eprintln!("{}", e);
            return 1;
        }
        if let Err(e) = hooks::save(&state) {
            eprintln!("{}", e);
            return 1;
        }
        let disabled = hooks::disabled_features(&state);
        if json_out {
            println!(
                "{}",
                serde_json::json!({"ok": true, "disabled": id, "reason": reason.trim(), "disabled_features": disabled})
            );
        } else {
            println!("Hook {} disabled: {}", id, reason.trim());
            println!(
                "Disabled features: {}",
                if disabled.is_empty() { "none".to_string() } else { disabled.join(", ") }
            );
        }
        return 0;
    }
    if let Some(id) = enable_id {
        let was = match hooks::enable(&mut state, &id) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        if let Err(e) = hooks::save(&state) {
            eprintln!("{}", e);
            return 1;
        }
        let disabled = hooks::disabled_features(&state);
        if json_out {
            println!(
                "{}",
                serde_json::json!({"ok": true, "enabled": id, "changed": was, "disabled_features": disabled})
            );
        } else if was {
            println!("Hook {} enabled", id);
        } else {
            println!("Hook {} was not disabled", id);
        }
        return 0;
    }
    let current = hooks::app_fingerprint();
    if confirm {
        if let Err(e) = hooks::confirm_recheck(&mut state, &hooks, &current, now) {
            eprintln!("{}", e);
            return 1;
        }
        if let Err(e) = hooks::save(&state) {
            eprintln!("{}", e);
            return 1;
        }
        if json_out {
            println!(
                "{}",
                serde_json::json!({"ok": true, "app": current, "checked": hooks.len(), "checked_at": state.checked.values().next().cloned().unwrap_or_default()})
            );
        } else {
            println!(
                "Recorded a fresh check for {} hook(s); app version {}",
                hooks.len(),
                if current.version.is_empty() { "unknown" } else { current.version.as_str() }
            );
        }
        return 0;
    }
    if check {
        let outcome = hooks::check_app(&mut state, &hooks, &current, now);
        if outcome.baseline_recorded {
            if let Err(e) = hooks::save(&state) {
                eprintln!("{}", e);
                return 1;
            }
        }
        if json_out {
            println!(
                "{}",
                serde_json::json!({"ok": !outcome.update_detected, "outcome": outcome, "app": current, "disabled_features": hooks::disabled_features(&state)})
            );
        } else {
            println!("{}", outcome.message);
            if outcome.update_detected {
                for h in &hooks {
                    println!("  recheck: {} ({})", h.id, h.source);
                }
            }
        }
        return if outcome.update_detected { 1 } else { 0 };
    }
    let update = hooks::update_detected(&state, &current);
    let views = hooks::views(&state);
    let disabled = hooks::disabled_features(&state);
    if json_out {
        println!(
            "{}",
            serde_json::json!({"ok": true, "app": current, "update_detected": update, "disabled_features": disabled, "hooks": views})
        );
    } else {
        println!("Supported Freebuff hooks ({}):", views.len());
        for v in &views {
            println!("- {} [{} / {}] {}", v.id, v.kind, v.feature, v.name);
            println!("  value: {}", v.value);
            println!("  use: {}", v.use_text);
            println!("  source: {} ({})", v.source, v.basis);
            println!(
                "  checked: {}{}",
                v.checked,
                if v.disabled_reason.is_empty() {
                    String::new()
                } else {
                    format!(" | DISABLED: {}", v.disabled_reason)
                }
            );
        }
        if update {
            println!("Recheck needed: the Freebuff app changed since the last check. Recheck the hooks, then run `fbx hooks --confirm`.");
        } else if state.app_signature.is_empty() && state.app_version.is_empty() {
            println!("No app baseline yet. Run `fbx hooks --check` to record it.");
        } else {
            println!(
                "App matches the last check ({}).",
                if state.app_version.is_empty() { "version unknown" } else { state.app_version.as_str() }
            );
        }
        if !disabled.is_empty() {
            println!("Disabled features: {}", disabled.join(", "));
        }
    }
    0
}

fn cmd_probe(args: &[String]) -> i32 {
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }
    let report = match probe::probe_and_save() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("probe failed: {}", e);
            return 1;
        }
    };
    if json_out {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format probe report: {}", e);
                return 1;
            }
        }
        return 0;
    }
    println!(
        "Probe on {} ({}) [{}]",
        report.hostname,
        audit::format_time(report.probed_at),
        if report.ok { "all installed tools ok" } else { "broken tool found" },
    );
    println!(
        "  login: {} ({} of {} profiles)",
        report.login.state, report.login.signed_in, report.login.total
    );
    if report.gpu.gpu {
        let model = if report.gpu.model.is_empty() { "GPU" } else { &report.gpu.model };
        println!(
            "  gpu  : {} ({:.1} GB, cuda {})",
            model,
            report.gpu.vram_gb,
            if report.gpu.cuda.is_empty() { "-" } else { &report.gpu.cuda }
        );
    } else {
        println!("  gpu  : none ({})", report.gpu.problem);
    }
    for t in &report.tools {
        if t.found {
            if t.ok {
                println!("  {:<11} ok      {}", t.name, t.version);
            } else {
                println!("  {:<11} BROKEN  {}", t.name, t.problem);
            }
        } else {
            println!("  {:<11} missing", t.name);
        }
    }
    println!("  saved: {}", probe::probe_path().display());
    0
}

fn cmd_needs(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut positional: Vec<String> = Vec::new();
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other if other.starts_with("--") => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
    }
    if positional.is_empty() {
        eprintln!(
            "usage: fbx needs <project> [--json]\n       fbx needs <project> add <tool>\n       fbx needs <project> remove <tool>\n       fbx needs <project> set <field> <value>\n       fbx needs <project> clear <field>\n       fbx needs <project> version <tool> <version>\n       fbx needs <project> remove-version <tool>\n       fbx needs <project> action <action> gpu on|off\n       fbx needs <project> action <action> add <tool> | remove <tool>\n       fbx needs <project> action <action> notes <text> | clear"
        );
        return 2;
    }
    let d = discover::run();
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    let p = match find_project(&d.projects, &positional[0]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if positional.len() == 1 {
        return show_needs(p, json_out);
    }
    if !p.exists {
        eprintln!("project folder is missing: {}", p.path);
        return 1;
    }
    let rest = &positional[1..];
    let result = match rest[0].as_str() {
        "add" => {
            if rest.len() != 2 {
                Err("usage: fbx needs <project> add <tool>".to_string())
            } else {
                needs::add_tool(&p.path, &rest[1])
            }
        }
        "remove" => {
            if rest.len() != 2 {
                Err("usage: fbx needs <project> remove <tool>".to_string())
            } else {
                needs::remove_tool(&p.path, &rest[1])
            }
        }
        "set" => {
            if rest.len() < 3 {
                Err("usage: fbx needs <project> set <field> <value>".to_string())
            } else {
                let field = rest[1].as_str();
                let value = rest[2..].join(" ");
                match field {
                    "gpu" => needs::parse_on_off(&value)
                        .and_then(|on| needs::set_gpu(&p.path, on)),
                    "os" => needs::set_os(&p.path, &value),
                    "ram" => value
                        .parse::<f64>()
                        .map_err(|_| format!("ram must be a number (GB), got {}", value))
                        .and_then(|gb| needs::set_min_ram(&p.path, gb)),
                    "disk" => value
                        .parse::<f64>()
                        .map_err(|_| format!("disk must be a number (GB), got {}", value))
                        .and_then(|gb| needs::set_min_disk(&p.path, gb)),
                    "notes" => needs::set_notes(&p.path, &value),
                    other => Err(format!(
                        "unknown needs field: {} (use gpu, os, ram, disk or notes)",
                        other
                    )),
                }
            }
        }
        "clear" => {
            if rest.len() != 2 {
                Err("usage: fbx needs <project> clear <field>".to_string())
            } else {
                needs::clear_field(&p.path, &rest[1])
            }
        }
        "version" => {
            if rest.len() != 3 {
                Err("usage: fbx needs <project> version <tool> <version>".to_string())
            } else {
                needs::set_version(&p.path, &rest[1], &rest[2])
            }
        }
        "remove-version" | "del-version" => {
            if rest.len() != 2 {
                Err("usage: fbx needs <project> remove-version <tool>".to_string())
            } else {
                needs::remove_version(&p.path, &rest[1])
            }
        }
        "action" => {
            let usage = "usage: fbx needs <project> action <action> gpu on|off | add <tool> | remove <tool> | notes <text> | clear";
            if rest.len() < 3 {
                Err(usage.to_string())
            } else {
                let action = rest[1].as_str();
                match rest[2].as_str() {
                    "gpu" if rest.len() >= 4 => needs::parse_on_off(&rest[3..].join(" "))
                        .and_then(|on| needs::set_action_gpu(&p.path, action, on)),
                    "add" if rest.len() >= 4 => {
                        needs::add_action_tool(&p.path, action, &rest[3])
                    }
                    "remove" if rest.len() >= 4 => {
                        needs::remove_action_tool(&p.path, action, &rest[3])
                    }
                    "notes" if rest.len() >= 4 => {
                        needs::set_action_notes(&p.path, action, &rest[3..].join(" "))
                    }
                    "clear" => needs::clear_action(&p.path, action),
                    _ => Err(usage.to_string()),
                }
            }
        }
        other => Err(format!("unknown needs command: {}", other)),
    };
    match result {
        Ok(_) => {
            let fresh = discover::run();
            let updated = match find_project(&fresh.projects, &positional[0]) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            };
            show_needs(updated, json_out)
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_discover(args: &[String]) -> i32 {
    let mut json = false;
    let mut dry = false;
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "--dry-run" | "--no-write" => dry = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
    }

    let d = discover::run();
    if json {
        match serde_json::to_string_pretty(&d) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    } else {
        print_discovery(&d);
    }

    if !dry {
        match discover::save(&d) {
            Ok(p) => {
                if !json {
                    println!("registry: {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("cannot write registry: {}", e);
                return 1;
            }
        }
        match discover::save_accounts(&d) {
            Ok(p) => {
                if !json {
                    println!("accounts: {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("cannot write accounts: {}", e);
                return 1;
            }
        }
    }
    for w in &d.warnings {
        eprintln!("warning: {}", w);
    }
    0
}

fn print_discovery(d: &discover::Discovery) {
    println!(
        "PC        {}  {} {}  {}  {:.1} GB  user {}",
        d.pc.name, d.pc.os, d.pc.arch, d.pc.cpu, d.pc.ram_gb, d.pc.user
    );
    if !d.tools.tools.is_empty() {
        let now = store::now();
        let age = tools::age_secs(&d.tools, now);
        let found = d.tools.tools.iter().filter(|t| t.found).count();
        println!(
            "tools     {} of {} found, scanned {}{}",
            found,
            d.tools.tools.len(),
            tools::age_text(age),
            if tools::is_stale(&d.tools, now) { " (STALE)" } else { "" }
        );
    }
    let running = d.profiles.iter().filter(|p| p.running).count();
    println!("profiles  {} ({} running)", d.profiles.len(), running);
    for p in &d.profiles {
        println!(
            "  {:<14} {:<8} {}",
            p.id,
            if p.running { "running" } else { "stopped" },
            p.account_ids.join(", ")
        );
    }
    println!("accounts  {}", d.accounts.len());
    for a in &d.accounts {
        println!(
            "  {:<36} {:>3} projects  {} profile(s)",
            a.id,
            a.projects,
            a.profiles.len()
        );
    }
    let exclusive = d.projects.iter().filter(|p| p.policy == "exclusive").count();
    let shared = d.projects.iter().filter(|p| p.policy == "shared").count();
    println!(
        "projects  {} ({} exclusive, {} shared)",
        d.projects.len(),
        exclusive,
        shared
    );
    for p in &d.projects {
        let mut note = String::new();
        if !p.exists {
            note.push_str(" [missing]");
        }
        if p.git_remote.is_some() {
            note.push_str(" [git]");
        }
        if p.copies.is_empty() {
            note.push_str(" [not in state]");
        }
        println!(
            "  {:<24} {:<10} {:<36} {}{}",
            truncate(&p.name, 24),
            p.policy,
            p.account_id.as_deref().unwrap_or("-"),
            p.path,
            note
        );
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn cmd_recap(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut md: Option<String> = None;
    let mut html: Option<String> = None;
    let mut note: Option<String> = None;
    let mut tag = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--md" => {
                i += 1;
                match args.get(i) {
                    Some(v) => md = Some(v.clone()),
                    None => {
                        eprintln!("--md needs a file name, or - for stdout");
                        return 2;
                    }
                }
            }
            "--html" => {
                i += 1;
                match args.get(i) {
                    Some(v) => html = Some(v.clone()),
                    None => {
                        eprintln!("--html needs a file name, or - for stdout");
                        return 2;
                    }
                }
            }
            "--note" => {
                i += 1;
                match args.get(i) {
                    Some(v) => note = Some(v.clone()),
                    None => {
                        eprintln!("--note needs text");
                        return 2;
                    }
                }
            }
            "--tag" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    tag = v.clone();
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if let Some(text) = note {
        match recap::add_note(&text, &tag) {
            Ok(n) => {
                if !json_out && md.is_none() && html.is_none() {
                    println!("Note saved: {}", n.text);
                    return 0;
                }
                println!("Note saved.");
            }
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    }
    let r = recap::current();
    if json_out {
        match serde_json::to_string_pretty(&r) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format recap: {}", e);
                return 1;
            }
        }
        return 0;
    }
    if let Some(path) = md {
        let text = recap::to_markdown(&r);
        if path == "-" {
            print!("{}", text);
        } else if let Err(e) = std::fs::write(&path, text) {
            eprintln!("cannot write {}: {}", path, e);
            return 1;
        } else {
            println!("Wrote {}", path);
        }
        return 0;
    }
    if let Some(path) = html {
        let text = recap::to_html(&r);
        if path == "-" {
            print!("{}", text);
        } else if let Err(e) = std::fs::write(&path, text) {
            eprintln!("cannot write {}: {}", path, e);
            return 1;
        } else {
            println!("Wrote {}", path);
        }
        return 0;
    }
    print!("{}", recap::render_text(&r));
    0
}

fn cmd_migrate(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let local_id = files::local_pc_id();
    let st = jobs::load_state(&local_id);
    let now = store::now();
    let pcs_total = st.pcs.len();
    let pcs_online = st.pcs.iter().filter(|p| p.online(now)).count();
    let plan = migrate::plan_cli(pcs_total, pcs_online);
    if json_out {
        match serde_json::to_string_pretty(&plan) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("cannot format plan: {}", e);
                return 1;
            }
        }
        return 0;
    }
    let s = &plan.summary;
    println!("Bufferx: move workflow");
    println!(
        "  accounts    {} found, {} linked to profiles",
        s.accounts_found, s.accounts_linked
    );
    println!(
        "  profiles    {} total, {} signed in",
        s.profiles_total, s.profiles_signed_in
    );
    println!(
        "  projects    {} total ({} exclusive, {} shared, {} missing on disk)",
        s.projects_total, s.projects_exclusive, s.projects_shared, s.projects_missing
    );
    println!(
        "  files       {} mapped in {} folder(s)",
        s.files_mapped, s.filemap_roots
    );
    println!("Steps:");
    for step in &plan.steps {
        println!(
            "  [{}] {} - {}{}",
            if step.done { "x" } else { " " },
            step.title,
            step.detail,
            if step.required { "" } else { " (optional)" }
        );
    }
    println!(
        "Ready to retire old workflow: {}",
        if s.ready { "yes" } else { "no" }
    );
    if s.ready {
        println!("Stop using the old workflow and run your day in Bufferx.");
    } else if let Some(next) = plan.steps.iter().find(|st| st.required && !st.done) {
        println!("Next: {} - {}", next.title, next.detail);
    }
    println!("Open the panel Move workflow tab to create profiles, sign in, and scan files.");
    0
}

fn cmd_bench() -> i32 {
    let t = Instant::now();
    let count = proc::process_count();
    let scan = t.elapsed();

    let t = Instant::now();
    let mem = proc::tree_memory(std::process::id());
    let mem_t = t.elapsed();

    let t = Instant::now();
    let profiles = store::list().map(|l| l.len()).unwrap_or(0);
    let store_t = t.elapsed();

    let t = Instant::now();
    let exe = launch::exe();
    let exe_t = t.elapsed();

    let t = Instant::now();
    let events = metrics::load_events();
    let events_t = t.elapsed();

    let t = Instant::now();
    let r = recap::current();
    let recap_t = t.elapsed();

    let t = Instant::now();
    let d = discover::run();
    let discover_t = t.elapsed();

    let self_size = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);
    let app_size = exe
        .as_ref()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);

    println!("process table : {:>7.2} ms  ({} processes)", ms(scan), count);
    println!(
        "tree memory   : {:>7.2} ms  ({} MB for this process tree)",
        ms(mem_t),
        mem / (1024 * 1024)
    );
    println!("profile list  : {:>7.2} ms  ({} profiles)", ms(store_t), profiles);
    println!(
        "app lookup    : {:>7.2} ms  ({})",
        ms(exe_t),
        if exe.is_ok() { "found" } else { "missing" }
    );
    println!(
        "metrics log   : {:>7.2} ms  ({} events)",
        ms(events_t),
        events.len()
    );
    println!(
        "recap (warm)  : {:>7.2} ms  ({} active days)",
        ms(recap_t),
        r.days.len()
    );
    println!(
        "project scan  : {:>7.2} ms  ({} projects)",
        ms(discover_t),
        d.projects.len()
    );
    println!("fbx binary    : {} KB", self_size / 1024);
    println!("app binary    : {} MB", app_size / (1024 * 1024));
    0
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[derive(Debug, PartialEq)]
enum ServeMode {
    Agent,
    Coordinator,
}

/// Route `fbx serve ...`: `agent` (or `worker`) starts the worker loop;
/// `coordinator` (or `panel`/`server`) and plain `fbx serve` start the panel.
fn serve_mode(args: &[String]) -> Result<(ServeMode, &[String]), String> {
    match args.first().map(|s| s.as_str()) {
        Some("agent") | Some("worker") => Ok((ServeMode::Agent, &args[1..])),
        Some("coordinator") | Some("panel") | Some("server") => Ok((ServeMode::Coordinator, &args[1..])),
        None => Ok((ServeMode::Coordinator, args)),
        Some(s) if s.starts_with('-') => Ok((ServeMode::Coordinator, args)),
        Some(other) => Err(format!(
            "unknown serve mode: {} (use: fbx serve agent ... or fbx serve coordinator ...)",
            other
        )),
    }
}

fn cmd_serve(args: &[String]) -> i32 {
    match serve_mode(args) {
        Ok((ServeMode::Agent, rest)) => cmd_agent(rest),
        Ok((ServeMode::Coordinator, rest)) => cmd_panel(rest),
        Err(e) => {
            eprintln!("{}", e);
            2
        }
    }
}

fn cmd_panel(args: &[String]) -> i32 {
    let mut opts = server::ServeOptions::default();
    let mut lan = false;
    let mut open = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lan" => lan = true,
            "--open" => open = true,
            "--port" | "-p" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<u16>().ok()) {
                    Some(v) => opts.port = v,
                    None => {
                        eprintln!("--port needs a number");
                        return 2;
                    }
                }
            }
            "--bind" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.bind = v.clone();
                }
            }
            "--token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.token = v.clone();
                }
            }
            "--tags" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.tags = fbx::jobs::parse_tags(v);
                }
            }
            "--quiet" => opts.quiet = true,
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if lan {
        opts.bind = "0.0.0.0".into();
    }
    // Every panel mode needs a shared token, including loopback.
    if opts.token.trim().is_empty() {
        match server::load_or_create_lan_token() {
            Ok(t) => opts.token = t,
            Err(e) => {
                eprintln!("cannot prepare the panel token: {}", e);
                return 1;
            }
        }
    }
    if open {
        let host = if opts.bind == "0.0.0.0" || opts.bind == "::" || opts.bind == "localhost" {
            "127.0.0.1".to_string()
        } else {
            opts.bind.clone()
        };
        let port = opts.port;
        let token = opts.token.clone();
        std::thread::spawn(move || {
            for _ in 0..100 {
                if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    let url = panel_browser_url(&host, port, &token);
                    if open_in_browser(&url).is_err() {
                        println!("Open this link in your browser: {}", url);
                    }
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        });
    }
    match server::serve(opts) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

const EASY_PANEL_PORT: u16 = 8788;

/// No-command start: open the panel in LAN mode and show it in the browser.
/// Double-clicking fbx.exe lands here, so no terminal command is needed.
fn easy_panel() -> i32 {
    let port = EASY_PANEL_PORT;
    if panel_is_running(port) {
        let token = saved_panel_token();
        let url = panel_browser_url("127.0.0.1", port, &token);
        println!("Bufferx is already running on this PC.");
        println!("Opening the panel in your browser: {}", url);
        if open_in_browser(&url).is_err() {
            println!("Open this link in your browser: {}", url);
        }
        return 0;
    }
    println!("Starting Bufferx... Your browser will open by itself.");
    let args = vec![
        "--lan".to_string(),
        "--port".to_string(),
        port.to_string(),
        "--open".to_string(),
    ];
    cmd_panel(&args)
}

fn panel_browser_url(host: &str, port: u16, token: &str) -> String {
    let base = format!("http://{}:{}/", host, port);
    if token.trim().is_empty() {
        base
    } else {
        format!("{}?token={}", base, url_encode_token(token.trim()))
    }
}

fn url_encode_token(value: &str) -> String {
    let mut out = String::new();
    for b in value.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn panel_is_running(port: u16) -> bool {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(350)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(700)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(350)));
    if stream
        .write_all(b"GET /hello HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut body = String::new();
    let _ = stream.read_to_string(&mut body);
    body.to_ascii_lowercase().contains("bufferx")
}

fn open_in_browser(url: &str) -> Result<(), String> {
    if std::env::var_os("FBX_NO_OPEN").is_some() {
        return Err("browser opening is off (FBX_NO_OPEN)".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        return std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        return std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    #[allow(unreachable_code)]
    Err("no browser opener on this system".to_string())
}

fn cmd_net(args: &[String]) -> i32 {
    let mut scan = false;
    let mut as_json = false;
    let mut ping = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--scan" => scan = true,
            "--json" => as_json = true,
            "--ping" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ping = v.clone();
                }
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    let (local, devices, scan_ms) = if scan {
        let (l, d, ms) = network::scan_lan();
        (l, d, Some(ms))
    } else {
        let (l, d) = network::passive_snapshot();
        (l, d, None)
    };
    if as_json {
        let v = serde_json::json!({
            "hostname": local.hostname,
            "local_ip": local.local_ip,
            "prefix": local.prefix,
            "subnet": local.subnet,
            "gateway": local.gateway,
            "interface": local.interface,
            "scan_ms": scan_ms,
            "devices": devices,
            "ping": if ping.is_empty() { serde_json::Value::Null } else { serde_json::to_value(network::probe(&ping)).unwrap_or(serde_json::Value::Null) }
        });
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return 0;
    }
    println!("This PC   {}  ({})", local.local_ip, local.hostname);
    println!("Network   {}  gateway {}", local.subnet, if local.gateway.is_empty() { "-" } else { &local.gateway });
    if !local.interface.is_empty() {
        println!("Adapter   {}", local.interface);
    }
    if !ping.is_empty() {
        let r = network::probe(&ping);
        if r.reachable {
            println!(
                "Ping      {}  {} ms{}{}",
                r.ip,
                r.latency_ms.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                r.ttl.map(|v| format!("  TTL {}", v)).unwrap_or_default(),
                if r.hostname.is_empty() { String::new() } else { format!("  ({})", r.hostname) }
            );
        } else {
            println!("Ping      {}  no reply ({})", r.ip, r.error);
        }
    }
    println!();
    if devices.is_empty() {
        println!("No devices seen yet. Run: fbx net --scan");
        return 0;
    }
    println!("{:<16} {:<18} {:<56} {}", "IP", "MAC", "LABEL", "STATE");
    for d in &devices {
        let label = if d.pc_name.is_some() {
            format!("{} ({})", d.pc_name.clone().unwrap_or_default(), d.kind_label)
        } else if d.vendor == "Unknown device" {
            "Unknown device".to_string()
        } else {
            format!("{} · {}", d.vendor, d.kind_label)
        };
        let mut state = d.state.clone();
        if d.is_gateway {
            state.push_str(" · gateway");
        }
        if d.is_local {
            state.push_str(" · this PC");
        }
        println!(
            "{:<16} {:<18} {:<56} {}",
            d.ip,
            if d.mac.is_empty() { "-" } else { &d.mac },
            label,
            state
        );
    }
    println!();
    if scan {
        println!("Scanned in {:.1}s.", scan_ms.unwrap_or(0) as f64 / 1000.0);
    } else {
        println!("Passive view from the neighbor table. Run fbx net --scan to wake ARP and find phones.");
    }
    0
}

fn cmd_agent(args: &[String]) -> i32 {
    let mut opts = agent::AgentOptions {
        coord: std::env::var("FBX_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into()),
        id: files::local_pc_id(),
        name: String::new(),
        token: std::env::var("FBX_TOKEN").unwrap_or_default(),
        join_token: std::env::var("FBX_JOIN_TOKEN").unwrap_or_default(),
        tags: Vec::new(),
        scan: false,
        roots: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--coord" | "-c" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.coord = v.clone();
                }
            }
            "--id" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.id = v.clone();
                }
            }
            "--name" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.name = v.clone();
                }
            }
            "--token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.token = v.clone();
                }
            }
            "--join-token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.join_token = v.clone();
                }
            }
            "--tags" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.tags = fbx::jobs::parse_tags(v);
                }
            }
            "--scan" => opts.scan = true,
            "--root" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.roots.push(v.clone());
                    opts.scan = true;
                }
            }
            other if other.starts_with("--join-token=") => {
                opts.join_token = other["--join-token=".len()..].to_string();
            }
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    match agent::run_agent(opts) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_pair(args: &[String]) -> i32 {
    let mut sub = String::new();
    let mut pc = String::new();
    let mut url = std::env::var("FBX_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
    let mut token = std::env::var("FBX_TOKEN").unwrap_or_default();
    let mut ttl: Option<u64> = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => as_json = true,
            "--url" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    url = v.clone();
                }
            }
            "--token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    token = v.clone();
                }
            }
            "--ttl" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<u64>().ok()) {
                    Some(v) if v > 0 => ttl = Some(v),
                    _ => {
                        eprintln!("--ttl needs a number of seconds");
                        return 2;
                    }
                }
            }
            other if other.starts_with("--url=") => url = other["--url=".len()..].to_string(),
            other if other.starts_with("--token=") => token = other["--token=".len()..].to_string(),
            other if other.starts_with("--ttl=") => {
                match other["--ttl=".len()..].parse::<u64>() {
                    Ok(v) if v > 0 => ttl = Some(v),
                    _ => {
                        eprintln!("--ttl needs a number of seconds");
                        return 2;
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
            other => {
                if sub.is_empty() {
                    sub = other.to_string();
                } else if pc.is_empty() {
                    pc = other.to_string();
                } else {
                    eprintln!("unexpected argument: {}", other);
                    return 2;
                }
            }
        }
        i += 1;
    }
    if sub.is_empty() || sub == "list" || sub == "status" {
        sub = "list".into();
    }
    if token.trim().is_empty() {
        token = saved_panel_token();
    }
    let tok = if token.trim().is_empty() { None } else { Some(token.trim()) };
    let base = url.trim_end_matches('/');
    let resp = match sub.as_str() {
        "list" => server::http_get(&format!("{}/api/pair", base), tok),
        "token" => {
            let body = match ttl {
                Some(v) => serde_json::json!({"ttl_secs": v}),
                None => serde_json::json!({}),
            };
            server::http_post(&format!("{}/api/pair/token", base), &body, tok)
        }
        "revoke" => {
            if pc.trim().is_empty() {
                eprintln!("usage: fbx pair revoke <pc> [--json] [--url URL] [--token T]");
                return 2;
            }
            let body = serde_json::json!({"pc": pc.trim()});
            server::http_post(&format!("{}/api/pair/revoke", base), &body, tok)
        }
        other => {
            eprintln!("unknown pair command: {} (use: list, token, revoke <pc>)", other);
            return 2;
        }
    };
    match resp {
        Ok((200, v)) => {
            if as_json {
                match serde_json::to_string_pretty(&v) {
                    Ok(s) => println!("{}", s),
                    Err(e) => {
                        eprintln!("cannot format pairing: {}", e);
                        return 1;
                    }
                }
                return 0;
            }
            match sub.as_str() {
                "list" => {
                    let paired = v.get("paired").and_then(|x| x.as_array()).cloned().unwrap_or_default();
                    let tokens = v.get("join_tokens_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let revoked = v.get("revoked_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    println!(
                        "Bufferx pairing: {} paired PC(s) · {} open join token(s) · {} revoked",
                        paired.len(), tokens, revoked
                    );
                    for p in paired {
                        let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
                        let name = p.get("name").and_then(|x| x.as_str()).unwrap_or(id);
                        let at = p.get("paired_at").and_then(|x| x.as_u64()).unwrap_or(0);
                        println!("  {} ({})  paired {}", name, id, audit::format_time(at));
                    }
                    if paired_count_is_zero(&v) {
                        println!("  No paired PCs yet. Run `fbx pair token` and start the agent with --join-token.");
                    }
                }
                "token" => {
                    let t = v.get("token").and_then(|x| x.as_str()).unwrap_or("");
                    let cmd = v.get("command").and_then(|x| x.as_str()).unwrap_or("");
                    let mins = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(0) / 60;
                    println!("One-time join token (valid about {} min):", mins.max(1));
                    println!("  {}", t);
                    println!("On the other PC run:");
                    println!("  {}", cmd);
                }
                "revoke" => {
                    let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or("revoked");
                    println!("{}", msg);
                }
                _ => {}
            }
            0
        }
        Ok((s, v)) => {
            let msg = v.get("error").and_then(|x| x.as_str()).unwrap_or("request refused");
            eprintln!("pair request refused (status {}): {}", s, msg);
            1
        }
        Err(e) => {
            eprintln!("cannot reach the panel at {}: {}", base, e);
            1
        }
    }
}

fn paired_count_is_zero(v: &serde_json::Value) -> bool {
    v.get("paired_count").and_then(|x| x.as_u64()).unwrap_or(0) == 0
}

fn cmd_files(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("scan") => {
            let roots: Vec<String> = args[1..].iter().filter(|a| !a.starts_with('-')).cloned().collect();
            match files::scan_local(&roots) {
                Ok(map) => {
                    let bytes: u64 = map.files.iter().map(|f| f.size).sum();
                    println!("pc        {}", map.pc);
                    println!("folders   {}", map.roots.len());
                    println!("files     {} ({:.1} MB)", map.files.len(), bytes as f64 / (1024.0 * 1024.0));
                    for r in &map.roots {
                        println!(
                            "  {:<24} {:>5} files  {:>7.1} MB  {}{}",
                            truncate(&r.project, 24),
                            r.files,
                            r.bytes as f64 / (1024.0 * 1024.0),
                            r.root,
                            if r.truncated { "  [cap reached]" } else { "" }
                        );
                    }
                    println!("map       {}", files::map_path().display());
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        Some("find") => {
            let q = args[1..].join(" ");
            let hits = files::search(40, &q, None, None);
            if hits.is_empty() {
                println!("no files match \"{}\" (run: fbx files scan)", q);
                return 0;
            }
            println!("{:<34} {:<18} {:<14} {:>9}", "FILE", "PROJECT", "PC", "SIZE");
            for h in hits {
                let name = h.rel.rsplit('/').next().unwrap_or(&h.rel);
                println!(
                    "{:<34} {:<18} {:<14} {:>9}",
                    truncate(name, 34),
                    truncate(&h.project, 18),
                    truncate(&h.pc, 14),
                    human_bytes(h.size)
                );
                println!("    {}", h.rel);
            }
            0
        }
        _ => {
            let s = files::summary();
            println!("files     {} on {} PC(s), {:.1} MB, {} folder(s)", s.total_files, s.pcs.len(), s.total_bytes as f64 / (1024.0 * 1024.0), s.roots.len());
            for r in &s.roots {
                println!("  {:<14} {:<24} {:>5} files  {}", r.pc, truncate(&r.project, 24), r.files, r.root);
            }
            if s.roots.is_empty() {
                println!("no file map yet. run: fbx files scan");
            }
            0
        }
    }
}

fn human_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{} B", n)
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn saved_panel_token() -> String {
    let path = store::config_dir().join("panel_token");
    std::fs::read_to_string(path)
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

fn cmd_pcs(args: &[String]) -> i32 {
    let mut as_json = false;
    let mut url = std::env::var("FBX_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
    let mut token = std::env::var("FBX_TOKEN").unwrap_or_default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => as_json = true,
            "--url" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    url = v.clone();
                }
            }
            "--token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    token = v.clone();
                }
            }
            other if other.starts_with("--url=") => url = other["--url=".len()..].to_string(),
            other if other.starts_with("--token=") => token = other["--token=".len()..].to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if token.trim().is_empty() {
        token = saved_panel_token();
    }
    let tok = if token.trim().is_empty() { None } else { Some(token.trim()) };
    let base = url.trim_end_matches('/');
    match server::http_get(&format!("{}/api/pcs", base), tok) {
        Ok((200, v)) => {
            if as_json {
                match serde_json::to_string_pretty(&v) {
                    Ok(s) => println!("{}", s),
                    Err(e) => {
                        eprintln!("cannot format PC list: {}", e);
                        return 1;
                    }
                }
                return 0;
            }
            let now = v.get("now").and_then(|x| x.as_u64()).unwrap_or(0);
            let totals = v.get("totals").cloned().unwrap_or_else(|| serde_json::json!({}));
            println!(
                "Bufferx PCs: {} total · {} online · {} stale · {} offline · {} copies ({})",
                totals.get("pcs").and_then(|x| x.as_u64()).unwrap_or(0),
                totals.get("online").and_then(|x| x.as_u64()).unwrap_or(0),
                totals.get("stale").and_then(|x| x.as_u64()).unwrap_or(0),
                totals.get("offline").and_then(|x| x.as_u64()).unwrap_or(0),
                totals.get("copies").and_then(|x| x.as_u64()).unwrap_or(0),
                human_bytes(totals.get("copies_bytes").and_then(|x| x.as_u64()).unwrap_or(0))
            );
            for p in v.get("pcs").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
                let name = p.get("name").and_then(|x| x.as_str()).unwrap_or(id);
                let state = p.get("state").and_then(|x| x.as_str()).unwrap_or("unknown");
                let state_text = p.get("state_text").and_then(|x| x.as_str()).unwrap_or("");
                let copies = p.get("copies_count").and_then(|x| x.as_u64()).unwrap_or(0);
                let bytes = p.get("copies_bytes").and_then(|x| x.as_u64()).unwrap_or(0);
                let total = p.get("capacity").and_then(|x| x.as_u64()).unwrap_or(0);
                let sync = p
                    .get("last_sync")
                    .and_then(|x| x.as_u64())
                    .map(|t| format!(" · last sync {}", audit::format_time(t)))
                    .unwrap_or_default();
                let ip = p.get("ip").and_then(|x| x.as_str()).unwrap_or("");
                println!(
                    "\n{} ({})  {}  {}  cap {} copies  {} cop{} · {}{}{}",
                    name,
                    id,
                    state,
                    if state_text.is_empty() { "" } else { state_text },
                    total,
                    copies,
                    if copies == 1 { "y" } else { "ies" },
                    human_bytes(bytes),
                    sync,
                    if ip.is_empty() { String::new() } else { format!(" · {}", ip) }
                );
                for c in p.get("copies").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                    let project = c.get("project").and_then(|x| x.as_str()).unwrap_or("?");
                    let role = c.get("role").and_then(|x| x.as_str()).unwrap_or("copy");
                    let path = c.get("path").and_then(|x| x.as_str()).unwrap_or("");
                    let files = c.get("files").and_then(|x| x.as_u64()).unwrap_or(0);
                    let cbytes = c.get("bytes").and_then(|x| x.as_u64()).unwrap_or(0);
                    let git = c.get("git").and_then(|x| x.as_str()).unwrap_or("");
                    let scanned = c.get("scanned").and_then(|x| x.as_u64()).unwrap_or(0);
                    let ago = if now > 0 && scanned > 0 {
                        format!(" · scanned {} ago", fmt_age(now.saturating_sub(scanned)))
                    } else {
                        String::new()
                    };
                    println!(
                        "  {:<8} {:<24} {:>9} {:>5} files  {:<20} {}{}",
                        truncate(role, 8),
                        truncate(project, 24),
                        human_bytes(cbytes),
                        files,
                        truncate(git, 20),
                        truncate(path, 46),
                        ago
                    );
                }
            }
            0
        }
        Ok((s, v)) => {
            let msg = v.get("error").and_then(|x| x.as_str()).unwrap_or("request refused");
            eprintln!("PC list refused ({}): {}", s, msg);
            1
        }
        Err(e) => {
            eprintln!("cannot reach panel at {}: {}\nstart it first: fbx panel", base, e);
            1
        }
    }
}

fn fmt_age(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86400)
    }
}

fn cmd_job(args: &[String]) -> i32 {
    if args.first().map(|s| s.as_str()) != Some("add") {
        eprintln!("usage: fbx job add <command> [--title T] [--target auto|PC] [--require rust,node] [--root DIR] [--send-files] [--url URL] [--token T]");
        return 2;
    }
    let mut command = String::new();
    let mut title = String::new();
    let mut target = "auto".to_string();
    let mut require = String::new();
    let mut root = String::new();
    let mut send_files = false;
    let mut url = std::env::var("FBX_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
    let mut token = std::env::var("FBX_TOKEN").unwrap_or_default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--title" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    title = v.clone();
                }
            }
            "--target" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    target = v.clone();
                }
            }
            "--require" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    require = v.clone();
                }
            }
            "--root" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    root = v.clone();
                }
            }
            "--send-files" => send_files = true,
            "--url" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    url = v.clone();
                }
            }
            "--token" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    token = v.clone();
                }
            }
            other if !other.starts_with('-') && command.is_empty() => command = other.to_string(),
            other => {
                eprintln!("unexpected argument: {}", other);
                return 2;
            }
        }
        i += 1;
    }
    if command.is_empty() {
        eprintln!("job add needs a command, for example: fbx job add \"cargo test\" --title \"Tests\"");
        return 2;
    }
    let req = &require;
    let tags: Vec<String> = fbx::jobs::parse_tags(req);
    let body = serde_json::json!({
        "confirm_human": true,
        "title": title,
        "command": command,
        "target": target,
        "require": tags,
        "root": root,
        "send_files": send_files
    });
    let tok = if token.is_empty() { None } else { Some(token.as_str()) };
    match server::http_post(&format!("{}/api/jobs", url.trim_end_matches('/')), &body, tok) {
        Ok((200, v)) => {
            println!("{}", v.get("message").and_then(|x| x.as_str()).unwrap_or("queued"));
            println!("tip: open {} to watch the queue and see the wait estimate.", url);
            0
        }
        Ok((s, v)) => {
            eprintln!("job refused ({}): {}", s, v.get("error").and_then(|x| x.as_str()).unwrap_or("unknown error"));
            1
        }
        Err(e) => {
            eprintln!("cannot reach panel at {}: {}\nstart it first: fbx panel", url, e);
            1
        }
    }
}

fn cmd_label(args: &[String]) -> i32 {
    if args.len() < 2 {
        eprintln!("usage: fbx label <name> <text>");
        return 2;
    }
    let id = &args[0];
    let mut p = match store::load(id) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    p.label = args[1..].join(" ");
    match store::save(&p) {
        Ok(_) => {
            println!("{} is now called {}", id, p.label);
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn cmd_health() -> i32 {
    println!("Bufferx health check");
    match launch::exe() {
        Ok(p) => println!("  app        ok    {}", p.display()),
        Err(e) => println!("  app        FAIL  {}", e),
    }
    let list = store::list().unwrap_or_default();
    println!("  profiles   {} saved", list.len());
    let mut issues = 0;
    let now = store::now();
    for p in list {
        let rs = store::read_run(&p.id).filter(|r| proc::alive(r.pid));
        let label = if p.label.is_empty() { p.id.clone() } else { p.label.clone() };
        match rs {
            Some(r) => {
                let tag = if r.port.is_some() { "ok   " } else { "WARN " };
                if r.port.is_none() {
                    issues += 1;
                }
                let log = store::log_path(&p.id);
                let age = std::fs::metadata(&log)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| now.saturating_sub(d.as_secs()))
                    .unwrap_or(0);
                println!(
                    "  {:<10} {:<12} {} running  pid {:<7} port {:<6} log age {}s  mem {}",
                    p.id,
                    truncate(&label, 12),
                    tag,
                    r.pid,
                    r.port.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                    age,
                    mb(proc::tree_memory(r.pid))
                );
            }
            None => {
                let state_exists = store::state_file(&p.id).exists();
                println!(
                    "  {:<10} {:<12} idle  stopped  {}",
                    p.id,
                    truncate(&label, 12),
                    if state_exists { "profile used before" } else { "never started" }
                );
            }
        }
    }
    if issues > 0 {
        println!("  {} profile(s) need a look", issues);
        1
    } else {
        println!("  all clear");
        0
    }
}

fn cmd_doctor() -> i32 {
    println!("profiles root : {}", store::root().display());
    match lock::main_state_path() {
        Ok(p) => println!("main state    : {} ({})", p.display(), if p.exists() { "found" } else { "missing" }),
        Err(e) => println!("main state    : unknown ({})", e),
    }
    match launch::exe() {
        Ok(p) => println!("app exe       : {}", p.display()),
        Err(e) => println!("app exe       : MISSING ({})", e),
    }
    println!("max copies    : {}", max_copies());
    let lim = limits::Limits::from_env();
    let mut prev = None;
    let stats = fbx::pcstats::sample_now(&mut prev);
    println!(
        "disk floor    : {:.1} GB (free {:.1} GB of {:.1} GB)",
        lim.disk_floor_gb, stats.disk_free_gb, stats.disk_total_gb
    );
    println!(
        "memory warn   : {:.1} GB (free {:.1} GB of {:.1} GB)",
        lim.mem_warn_gb,
        limits::free_ram_gb(&stats),
        stats.mem_total_gb
    );
    println!("ready timeout : {}s", timeout_secs());
    let profiles = store::list().map(|l| l.len()).unwrap_or(0);
    println!("profiles      : {}", profiles);
    println!("running       : {}", launch::running().len());
    0
}

fn uptime(started: u64) -> String {
    let now = store::now();
    let secs = now.saturating_sub(started);
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

fn mb(bytes: u64) -> String {
    if bytes == 0 {
        "-".into()
    } else {
        format!("{}M", bytes / (1024 * 1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn easy_start_link_encodes_the_token() {
        assert_eq!(panel_browser_url("127.0.0.1", 8788, ""), "http://127.0.0.1:8788/");
        assert_eq!(
            panel_browser_url("127.0.0.1", 8788, "abc 123+/="),
            "http://127.0.0.1:8788/?token=abc%20123%2B%2F%3D"
        );
    }

    #[test]
    fn serve_routes_agent_and_coordinator_modes() {
        let a = args(&["serve", "agent", "--coord", "http://10.0.0.2:8788", "--id", "hub"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Agent);
        assert_eq!(rest, &a[2..]);

        let a = args(&["serve", "worker", "--scan"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Agent);
        assert_eq!(rest, &["--scan".to_string()]);

        let a = args(&["serve", "coordinator", "--lan", "--port", "8788"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Coordinator);
        assert_eq!(rest, &a[2..]);

        let a = args(&["serve", "panel", "--port", "8790"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Coordinator);
        assert_eq!(rest, &a[2..]);

        let a = args(&["serve"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Coordinator);
        assert!(rest.is_empty());

        let a = args(&["serve", "--lan", "--port", "8788"]);
        let (mode, rest) = serve_mode(&a[1..]).unwrap();
        assert_eq!(mode, ServeMode::Coordinator);
        assert_eq!(rest, &a[1..]);

        let a = args(&["serve", "bogus"]);
        let err = serve_mode(&a[1..]).unwrap_err();
        assert!(err.contains("unknown serve mode"));
    }
}
