//! Move-workflow planning: read what Freebuff already has on this PC and show
//! how to move accounts and projects into Bufferx without copying secrets.
//!
//! This module only reads discovery and file-map summaries. It never writes
//! files and never reads passwords or login tokens.

use crate::discover;
use crate::files;
use crate::store;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Serialize, Clone, Debug)]
pub struct MigrateAccount {
    /// Full Freebuff account id (UUID).
    pub id: String,
    /// First 8 chars of the id for display.
    pub short: String,
    pub projects: usize,
    pub exclusive: usize,
    /// Project names for this account, sorted and unique.
    pub project_names: Vec<String>,
    /// Profile ids whose Freebuff state reports this account id.
    pub linked_profiles: Vec<String>,
    /// Unsigned profiles whose note says Move workflow created them for this account.
    pub pending_profiles: Vec<String>,
    /// Suggested new profile id: acct1, acct2, ... unused by existing profiles.
    pub suggested_id: String,
    /// Suggested label: Account 1, Account 2, ...
    pub suggested_label: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct MigrateProject {
    pub name: String,
    pub path: String,
    /// Empty string when the project has no account id.
    pub account_id: String,
    /// exclusive, shared, unknown, ...
    pub policy: String,
    pub exists: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct MigrateProfile {
    pub id: String,
    pub label: String,
    /// True when the profile's Freebuff state shows at least one account id.
    pub signed_in: bool,
    pub running: bool,
    pub account_ids: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct MigrateStep {
    /// profiles | signin | files | pair
    pub id: String,
    pub title: String,
    pub detail: String,
    pub done: bool,
    pub required: bool,
    /// accounts | files | network | ""
    pub action: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct MigrateSummary {
    pub accounts_found: usize,
    /// Discovered accounts linked to at least one signed-in profile.
    pub accounts_linked: usize,
    pub profiles_total: usize,
    pub profiles_signed_in: usize,
    pub projects_total: usize,
    pub projects_exclusive: usize,
    pub projects_shared: usize,
    pub projects_missing: usize,
    pub files_mapped: u64,
    pub filemap_roots: usize,
    /// Distinct existing project folders found on disk and present in the file map.
    pub projects_on_disk: usize,
    pub projects_mapped: usize,
    /// Mapped project folders that hit the file-map cap and may have missing files.
    pub projects_truncated: usize,
    pub pcs_total: usize,
    pub pcs_online: usize,
    pub lan_enabled: bool,
    /// True when every required step (profiles, signin, files) is done.
    pub ready: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct MigratePlan {
    pub generated: u64,
    pub accounts: Vec<MigrateAccount>,
    pub projects: Vec<MigrateProject>,
    pub profiles: Vec<MigrateProfile>,
    pub steps: Vec<MigrateStep>,
    pub summary: MigrateSummary,
    pub warnings: Vec<String>,
}

/// Pure planner over an existing discovery snapshot and file-map summary.
/// Tests call this with small synthetic values; `plan()` feeds it live data.
pub fn plan_from(
    discovery: &discover::Discovery,
    files: &files::MapSummary,
    existing_profiles: &[(String, String)],
    pcs_total: usize,
    pcs_online: usize,
    lan_enabled: bool,
) -> MigratePlan {
    // Collect every profile id we must not suggest again.
    let mut used_ids: BTreeSet<String> = existing_profiles
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    for p in &discovery.profiles {
        used_ids.insert(p.id.clone());
    }
    let profile_signed_in = |pid: &str| {
        discovery
            .profiles
            .iter()
            .any(|p| p.id == pid && !p.account_ids.is_empty())
    };

    // Accounts: largest project count first, then by short id.
    let mut accounts_src = discovery.accounts.clone();
    accounts_src.sort_by(|a, b| {
        b.projects
            .cmp(&a.projects)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut next_num: usize = 1;
    let mut accounts: Vec<MigrateAccount> = Vec::with_capacity(accounts_src.len());
    for a in &accounts_src {
        let mut names: Vec<String> = discovery
            .projects
            .iter()
            .filter(|p| p.account_id.as_deref() == Some(a.id.as_str()))
            .map(|p| p.name.clone())
            .filter(|n| !n.trim().is_empty())
            .collect();
        names.sort();
        names.dedup();

        let linked_profiles: Vec<String> = discovery
            .profiles
            .iter()
            .filter(|p| p.account_ids.iter().any(|id| id == &a.id))
            .map(|p| p.id.clone())
            .collect();
        let short: String = a.id.chars().take(8).collect();
        // A profile created from this account row carries a note with the
        // account short id. Until it is signed in, it still belongs to this
        // account, so the tab must not offer a second Create form for it.
        let pending_profiles: Vec<String> = existing_profiles
            .iter()
            .filter(|(pid, note)| {
                !profile_signed_in(pid.as_str())
                    && note_account_short(note)
                        .map(|s| s.eq_ignore_ascii_case(&short))
                        .unwrap_or(false)
            })
            .map(|(pid, _)| pid.clone())
            .collect();

        // Pick the smallest unused acctN; reserve it so two accounts never
        // receive the same suggestion.
        let mut n = next_num;
        let suggested_id = loop {
            let cand = format!("acct{}", n);
            if !used_ids.contains(&cand) {
                used_ids.insert(cand.clone());
                next_num = n + 1;
                break cand;
            }
            n += 1;
        };
        let suggested_label = format!("Account {}", n);

        accounts.push(MigrateAccount {
            id: a.id.clone(),
            short,
            projects: a.projects,
            exclusive: a.exclusive,
            project_names: names,
            linked_profiles,
            pending_profiles,
            suggested_id,
            suggested_label,
        });
    }

    let projects: Vec<MigrateProject> = discovery
        .projects
        .iter()
        .map(|p| MigrateProject {
            name: p.name.clone(),
            path: p.path.clone(),
            account_id: p.account_id.clone().unwrap_or_default(),
            policy: p.policy.clone(),
            exists: p.exists,
        })
        .collect();

    let profiles: Vec<MigrateProfile> = discovery
        .profiles
        .iter()
        .map(|p| MigrateProfile {
            id: p.id.clone(),
            label: p.label.clone(),
            signed_in: !p.account_ids.is_empty(),
            running: p.running,
            account_ids: p.account_ids.clone(),
        })
        .collect();

    let accounts_found = discovery.accounts.len();
    let accounts_linked = accounts
        .iter()
        .filter(|a| !a.linked_profiles.is_empty())
        .count();
    let accounts_covered = accounts
        .iter()
        .filter(|a| !a.linked_profiles.is_empty() || !a.pending_profiles.is_empty())
        .count();
    let profiles_total = profiles.len();
    let profiles_signed_in = profiles.iter().filter(|p| p.signed_in).count();
    let projects_total = projects.len();
    let projects_exclusive = projects.iter().filter(|p| p.policy == "exclusive").count();
    let projects_shared = projects.iter().filter(|p| p.policy == "shared").count();
    let projects_missing = projects.iter().filter(|p| !p.exists).count();
    let files_mapped = files.total_files;
    let filemap_roots = files.roots.len();
    let (projects_mapped, projects_on_disk, projects_truncated) = mapped_projects(discovery, files);

    let need = accounts_found.max(1);
    let profiles_done = if accounts_found == 0 {
        profiles_total >= 1
    } else {
        accounts_covered >= accounts_found
    };
    let signin_done = profiles_total >= need
        && profiles_signed_in >= need
        && (accounts_found == 0 || accounts_linked >= accounts_found);
    let files_done = if projects_on_disk == 0 {
        files_mapped > 0
    } else {
        projects_mapped >= projects_on_disk
    };
    let pair_done = pcs_total > 1 && pcs_online > 1;
    let ready = profiles_done && signin_done && files_done;

    let profiles_detail = if accounts_found == 0 {
        format!(
            "no Freebuff accounts found · {} profile(s) created",
            profiles_total
        )
    } else {
        let waiting = accounts_covered.saturating_sub(accounts_linked);
        if waiting > 0 {
            format!(
                "{} of {} accounts have a profile · {} waiting for sign-in",
                accounts_covered, accounts_found, waiting
            )
        } else {
            format!(
                "{} of {} accounts have a profile",
                accounts_covered, accounts_found
            )
        }
    };
    let signin_detail = if accounts_found == 0 {
        format!("{} of {} profiles signed in", profiles_signed_in, need)
    } else {
        format!(
            "{} of {} profiles signed in · {} of {} accounts linked",
            profiles_signed_in, need, accounts_linked, accounts_found
        )
    };
    let files_detail = if projects_on_disk == 0 {
        format!("{} file(s) in {} folder(s) mapped", files_mapped, filemap_roots)
    } else if projects_truncated > 0 {
        format!(
            "{} of {} project folders in the file map · {} file(s) · cap reached, {} folder(s) cut off",
            projects_mapped, projects_on_disk, files_mapped, projects_truncated
        )
    } else {
        format!(
            "{} of {} project folders in the file map · {} file(s)",
            projects_mapped, projects_on_disk, files_mapped
        )
    };
    let pair_detail = if pair_done {
        format!("{} of {} PCs online", pcs_online, pcs_total)
    } else if !lan_enabled {
        "LAN mode is off; restart with fbx panel --lan to pair another PC.".to_string()
    } else {
        "Open Network and press Pair a PC to add the 3060 or another PC.".to_string()
    };

    let steps = vec![
        MigrateStep {
            id: "profiles".into(),
            title: "Create a Bufferx profile for each account".into(),
            detail: profiles_detail,
            done: profiles_done,
            required: true,
            action: "accounts".into(),
        },
        MigrateStep {
            id: "signin".into(),
            title: "Sign in once in each profile".into(),
            detail: signin_detail,
            done: signin_done,
            required: true,
            action: "accounts".into(),
        },
        MigrateStep {
            id: "files".into(),
            title: "Map project files".into(),
            detail: files_detail,
            done: files_done,
            required: true,
            action: "files".into(),
        },
        MigrateStep {
            id: "pair".into(),
            title: "Pair another PC (optional)".into(),
            detail: pair_detail,
            done: pair_done,
            required: false,
            action: "network".into(),
        },
    ];

    let summary = MigrateSummary {
        accounts_found,
        accounts_linked,
        profiles_total,
        profiles_signed_in,
        projects_total,
        projects_exclusive,
        projects_shared,
        projects_missing,
        files_mapped,
        filemap_roots,
        projects_on_disk,
        projects_mapped,
        projects_truncated,
        pcs_total,
        pcs_online,
        lan_enabled,
        ready,
    };

    let mut warnings = discovery.warnings.clone();
    if projects_truncated > 0 {
        warnings.push(format!(
            "File map cap reached: {} project folder(s) are listed but cut off by the 10,000-file limit, so Files search may miss files in them.",
            projects_truncated
        ));
    }

    MigratePlan {
        generated: store::now(),
        accounts,
        projects,
        profiles,
        steps,
        summary,
        warnings,
    }
}

/// Live plan for the current PC. Reads discovery and the file-map summary;
/// never writes files and never reads passwords or login tokens.
fn path_key(p: &str) -> String {
    let s = p.replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

fn note_account_short(note: &str) -> Option<String> {
    let rest = note.trim().strip_prefix("Move workflow: Freebuff account ")?;
    let short = rest.split_whitespace().next().unwrap_or("");
    if short.is_empty() {
        None
    } else {
        Some(short.to_string())
    }
}

/// How many distinct existing project folders are present in the file map,
/// how many distinct folders exist, and how many matched folders are marked
/// truncated by the file-map cap. One unrelated mapped folder must not make
/// the file step pass before the project scan runs.
fn mapped_projects(
    discovery: &discover::Discovery,
    files: &files::MapSummary,
) -> (usize, usize, usize) {
    let existing: BTreeSet<String> = discovery
        .projects
        .iter()
        .filter(|p| p.exists)
        .map(|p| path_key(&p.path))
        .collect();
    let mut mapped = 0;
    let mut truncated = 0;
    for key in &existing {
        let matches: Vec<&files::RootInfo> = files
            .roots
            .iter()
            .filter(|r| r.exists && path_key(&r.root) == *key)
            .collect();
        if !matches.is_empty() {
            mapped += 1;
            if matches.iter().any(|r| r.truncated) {
                truncated += 1;
            }
        }
    }
    (mapped, existing.len(), truncated)
}

pub fn plan(pcs_total: usize, pcs_online: usize, lan_enabled: bool) -> MigratePlan {
    let discovery = discover::run();
    let file_summary = files::summary();
    let existing_profiles: Vec<(String, String)> = store::list()
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.id, p.note))
        .collect();
    plan_from(
        &discovery,
        &file_summary,
        &existing_profiles,
        pcs_total,
        pcs_online,
        lan_enabled,
    )
}

/// CLI plan: pair hint follows the saved panel link host, since the CLI does
/// not talk to the running panel. A LAN panel link makes the hint current.
fn saved_panel_is_lan() -> bool {
    let Ok(text) = std::fs::read_to_string(store::config_dir().join("panel-link.txt")) else {
        return false;
    };
    let url = text.trim();
    let authority = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    !host.is_empty() && host != "127.0.0.1" && host != "localhost" && host != "::1"
}

pub fn plan_cli(pcs_total: usize, pcs_online: usize) -> MigratePlan {
    plan(pcs_total, pcs_online, saved_panel_is_lan())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::{AccountInfo, Discovery, Pc, ProfileInfo, ProjectInfo};

    fn pc() -> Pc {
        Pc {
            name: "TESTPC".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            cpu: "test".into(),
            ram_gb: 16.0,
            user: "tester".into(),
        }
    }

    fn project(name: &str, account_id: Option<&str>, policy: &str, exists: bool) -> ProjectInfo {
        ProjectInfo {
            path: format!("C:/work/{}", name),
            name: name.into(),
            id: None,
            account_id: account_id.map(|s| s.to_string()),
            api_host: None,
            policy: policy.into(),
            policy_file: false,
            policy_error: String::new(),
            allowed_accounts: Vec::new(),
            exists,
            git_remote: None,
            copies: Vec::new(),
            home_pc: "TEST".into(),
            needs: Default::default(),
        }
    }

    fn profile(id: &str, account_ids: &[&str], running: bool) -> ProfileInfo {
        ProfileInfo {
            id: id.into(),
            label: id.to_uppercase(),
            running,
            pid: None,
            port: None,
            account_ids: account_ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn discovery(
        accounts: Vec<AccountInfo>,
        projects: Vec<ProjectInfo>,
        profiles: Vec<ProfileInfo>,
    ) -> Discovery {
        Discovery {
            version: 1,
            generated: 0,
            pc: pc(),
            tools: Default::default(),
            profiles,
            accounts,
            projects,
            warnings: Vec::new(),
        }
    }

    fn filemap(files: u64, roots: usize) -> files::MapSummary {
        let mut root_list = Vec::new();
        for _ in 0..roots {
            root_list.push(files::RootInfo {
                pc: "pc".into(),
                project: "iron".into(),
                root: "C:/work/iron".into(),
                files,
                bytes: 0,
                scanned: 1,
                truncated: false,
                exists: true,
                ..Default::default()
            });
        }
        files::MapSummary {
            generated: 0,
            maps: if roots > 0 { 1 } else { 0 },
            pcs: Vec::new(),
            roots: root_list,
            total_files: files,
            total_bytes: 0,
            truncated_roots: 0,
            extensions: Vec::new(),
        }
    }

    fn account(id: &str, projects: usize, exclusive: usize) -> AccountInfo {
        AccountInfo {
            id: id.into(),
            profiles: Vec::new(),
            projects,
            exclusive,
        }
    }

    fn existing(ids: &[&str]) -> Vec<(String, String)> {
        ids.iter().map(|s| (s.to_string(), String::new())).collect()
    }

    #[test]
    fn links_accounts_to_signed_in_profiles_and_summarizes() {
        let d = discovery(
            vec![
                account("bbbb1111-0000-0000-0000-000000000001", 1, 1),
                account("aaaa2222-0000-0000-0000-000000000002", 2, 1),
            ],
            vec![
                project("iron", Some("aaaa2222-0000-0000-0000-000000000002"), "exclusive", true),
                project("Bufferx", None, "shared", true),
                project("gone", Some("bbbb1111-0000-0000-0000-000000000001"), "exclusive", false),
            ],
            vec![
                profile("alpha", &["bbbb1111-0000-0000-0000-000000000001"], true),
                profile("beta", &[], false),
            ],
        );
        let plan = plan_from(&d, &filemap(12, 2), &existing(&["alpha", "beta"]), 1, 1, true);

        // Largest project count sorts first.
        assert_eq!(plan.accounts[0].short, "aaaa2222");
        assert_eq!(plan.accounts[1].short, "bbbb1111");
        assert_eq!(plan.accounts[0].project_names, vec!["iron".to_string()]);
        assert_eq!(plan.accounts[1].project_names, vec!["gone".to_string()]);
        assert_eq!(plan.accounts[1].linked_profiles, vec!["alpha".to_string()]);
        assert!(plan.accounts[0].linked_profiles.is_empty());
        assert!(plan.accounts[0].pending_profiles.is_empty());

        let s = &plan.summary;
        assert_eq!(s.accounts_found, 2);
        assert_eq!(s.accounts_linked, 1);
        assert_eq!(s.profiles_total, 2);
        assert_eq!(s.profiles_signed_in, 1);
        assert_eq!(s.projects_total, 3);
        assert_eq!(s.projects_exclusive, 2);
        assert_eq!(s.projects_shared, 1);
        assert_eq!(s.projects_missing, 1);
        assert_eq!(s.files_mapped, 12);
        assert_eq!(s.filemap_roots, 2);
        assert_eq!(s.projects_on_disk, 2);
        assert_eq!(s.projects_mapped, 1);
        assert_eq!(s.projects_truncated, 0);
        assert!(!s.ready);
    }

    #[test]
    fn suggested_ids_skip_existing_profiles() {
        let d = discovery(
            vec![
                account("11111111-0000-0000-0000-000000000001", 3, 3),
                account("22222222-0000-0000-0000-000000000002", 2, 2),
                account("33333333-0000-0000-0000-000000000003", 1, 1),
            ],
            Vec::new(),
            Vec::new(),
        );
        let plan = plan_from(&d, &filemap(0, 0), &existing(&["acct1", "acct3"]), 1, 1, false);
        let ids: Vec<&str> = plan.accounts.iter().map(|a| a.suggested_id.as_str()).collect();
        let labels: Vec<&str> = plan.accounts.iter().map(|a| a.suggested_label.as_str()).collect();
        assert_eq!(ids, vec!["acct2", "acct4", "acct5"]);
        assert_eq!(labels, vec!["Account 2", "Account 4", "Account 5"]);
    }

    #[test]
    fn required_steps_turn_ready_when_profiles_signin_and_files_done() {
        let mut d = discovery(
            vec![account("abcd1234-0000-0000-0000-000000000001", 1, 1)],
            vec![project("iron", Some("abcd1234-0000-0000-0000-000000000001"), "exclusive", true)],
            vec![profile("acct1", &[], false)],
        );

        let note = vec![(
            "acct1".to_string(),
            "Move workflow: Freebuff account abcd1234".to_string(),
        )];
        let first = plan_from(&d, &filemap(0, 0), &note, 1, 1, true);
        assert!(!first.summary.ready);
        let by_id = |plan: &MigratePlan, id: &str| -> bool {
            plan.steps.iter().find(|s| s.id == id).map(|s| s.done).unwrap_or(false)
        };
        assert!(by_id(&first, "profiles"));
        assert!(!by_id(&first, "signin"));
        assert!(!by_id(&first, "files"));
        assert!(!first.summary.ready);
        assert!(!first.steps.iter().find(|s| s.id == "pair").unwrap().required);

        // Sign in the profile and map files: all required steps pass.
        d.profiles[0] = profile("acct1", &["abcd1234-0000-0000-0000-000000000001"], true);
        let second = plan_from(&d, &filemap(5, 1), &note, 2, 2, true);
        assert!(second.summary.ready);
        assert_eq!(second.summary.accounts_linked, 1);
        assert_eq!(by_id(&second, "signin"), true);
        assert_eq!(by_id(&second, "files"), true);
        assert_eq!(by_id(&second, "pair"), true);

        // A second PC offline keeps ready true (pair is optional).
        let third = plan_from(&d, &filemap(5, 1), &note, 2, 1, true);
        assert!(third.summary.ready);
        assert!(!by_id(&third, "pair"));

        // Signing in with a different account does not cover the discovered account.
        let wrong = discovery(
            vec![account("abcd1234-0000-0000-0000-000000000001", 1, 1)],
            vec![project("iron", Some("abcd1234-0000-0000-0000-000000000001"), "exclusive", true)],
            vec![profile("acct1", &["ffff9999-0000-0000-0000-000000000009"], true)],
        );
        let wrong_plan = plan_from(&wrong, &filemap(5, 1), &note, 1, 1, true);
        assert!(!wrong_plan.summary.ready);
        assert_eq!(wrong_plan.summary.accounts_linked, 0);
        assert!(wrong_plan.accounts[0].pending_profiles.is_empty());
        assert!(!by_id(&wrong_plan, "profiles"));
        assert!(!by_id(&wrong_plan, "signin"));
    }

    #[test]
    fn created_profile_covers_account_and_truncated_map_is_flagged() {
        let acct = "abcd1234-0000-0000-0000-000000000001";
        let d = discovery(
            vec![account(acct, 1, 1)],
            vec![project("iron", Some(acct), "exclusive", true)],
            vec![profile("alpha", &[], false), profile("acct1", &[], false)],
        );
        let profiles = vec![
            ("alpha".to_string(), String::new()),
            (
                "acct1".to_string(),
                "Move workflow: Freebuff account abcd1234".to_string(),
            ),
        ];
        let mut fm = filemap(10000, 1);
        fm.roots[0].truncated = true;
        fm.truncated_roots = 1;
        let by_id = |plan: &MigratePlan, id: &str| -> bool {
            plan.steps.iter().find(|s| s.id == id).map(|s| s.done).unwrap_or(false)
        };

        let plan = plan_from(&d, &fm, &profiles, 1, 1, true);
        assert_eq!(plan.accounts[0].pending_profiles, vec!["acct1".to_string()]);
        // acct1 is reserved, so a suggestion never reuses it.
        assert_eq!(plan.accounts[0].suggested_id, "acct2");
        assert!(by_id(&plan, "profiles"));
        assert!(!by_id(&plan, "signin"));
        assert!(by_id(&plan, "files"));
        assert!(!plan.summary.ready);
        assert_eq!(plan.summary.projects_on_disk, 1);
        assert_eq!(plan.summary.projects_mapped, 1);
        assert_eq!(plan.summary.projects_truncated, 1);
        let fs = plan.steps.iter().find(|s| s.id == "files").unwrap();
        assert!(fs.detail.contains("cap reached"));
        assert!(plan.warnings.iter().any(|w| w.contains("10,000")));

        // An unrelated unsigned profile (alpha) does not cover an account.
        let alpha_only = plan_from(&d, &filemap(5, 1), &existing(&["alpha"]), 1, 1, true);
        assert!(!by_id(&alpha_only, "profiles"));
        assert!(!alpha_only.summary.ready);
    }
}
