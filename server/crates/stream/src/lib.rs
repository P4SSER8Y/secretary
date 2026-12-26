mod api;
mod repo;
mod sync;

use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use figment::Figment;
use rocket::{Build, Rocket};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Default)]
struct StreamConfig {
    repo_path: Option<String>,
    remote: Option<String>,
    branch: Option<String>,
    ssh_key: Option<String>,
    known_hosts: Option<String>,
}

pub struct Settings {
    pub repo_path: PathBuf,
    pub remote: Option<String>,
    pub branch: String,
    pub ssh_key: Option<String>,
    pub known_hosts: PathBuf,
}

impl Settings {
    fn from_config(config: &Figment) -> Self {
        let cfg: StreamConfig = config.extract_inner("stream").unwrap_or_default();
        let data = PathBuf::from(utils::get_data_path());

        let repo = cfg
            .repo_path
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("stream").join("blackbox"));
        let repo_path = if repo.is_absolute() {
            repo
        } else {
            data.join(repo)
        };

        let known_hosts = cfg
            .known_hosts
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map(|path| {
                if path.is_absolute() {
                    path
                } else {
                    data.join(path)
                }
            })
            .unwrap_or_else(|| data.join("stream").join("known_hosts"));

        let branch = cfg
            .branch
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "root".to_string());

        let remote = cfg
            .remote
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let ssh_key = cfg.ssh_key.filter(|value| !value.trim().is_empty());

        Self {
            repo_path,
            remote,
            branch,
            ssh_key,
            known_hosts,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct SyncInfo {
    pub revision: String,
    pub synced_at: String,
    pub records: usize,
}

pub struct AppState {
    pub settings: Settings,
    pub records: RwLock<Vec<Value>>,
    pub last_sync: RwLock<Option<SyncInfo>>,
    pub sync_lock: tokio::sync::Mutex<()>,
}

impl AppState {
    fn new(config: &Figment) -> Arc<Self> {
        let settings = Settings::from_config(config);
        let records = repo::load_records(&settings.repo_path);
        log::info!(
            "stream repo: {:?}, branch: {}, records: {}",
            settings.repo_path,
            settings.branch,
            records.len()
        );
        if settings.remote.is_none() {
            log::warn!("stream remote is not configured; sync will fail");
        }
        if settings.ssh_key.is_none() {
            log::warn!("stream ssh_key is not configured; sync will fail");
        }
        Arc::new(Self {
            settings,
            records: RwLock::new(records),
            last_sync: RwLock::new(None),
            sync_lock: tokio::sync::Mutex::new(()),
        })
    }
}

pub fn build(
    base: &'static str,
    build: Rocket<Build>,
    config: &Figment,
) -> Result<Rocket<Build>, anyhow::Error> {
    let state = AppState::new(config);
    Ok(api::mount(base, build).manage(state))
}
