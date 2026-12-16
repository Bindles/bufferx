//! fbx core: profiles, launch, process checks, locks and discovery.
//! The CLI and the panel both use this library.

pub mod agent;
pub mod archive_transfer;
pub mod audit;
pub mod clipboard;
pub mod copies;
pub mod delta_transfer;
pub mod direct_transfer;
pub mod discover;
pub mod files;
pub mod git_transfer;
pub mod hub_snapshot;
pub mod jobs;
pub mod launch;
pub mod limits;
pub mod live_copy;
pub mod lock;
pub mod metrics;
pub mod migrate;
pub mod needs;
pub mod network;
pub mod packaging;
pub mod pairing;
pub mod pc_registry;
pub mod pcstats;
pub mod policy;
pub mod probe;
pub mod proc;
pub mod recap;
pub mod server;
pub mod store;
pub mod tools;
pub mod transfer_plan;
pub mod transfer_speed;
pub mod transfers;
pub mod where_engine;
