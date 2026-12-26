mod actions;
mod api;
mod config;
mod record;
mod template;
mod worker;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use figment::Figment;
use rocket::{Build, Rocket};
use tokio::sync::mpsc;

use config::{RouteConfig, Settings, TokenConfig};
use record::RecordLog;
use template::TemplateContext;

pub struct AppState {
    pub settings: Settings,
    pub tokens: HashMap<String, TokenConfig>,
    pub routes: HashMap<String, Arc<RouteConfig>>,
    pub log: Arc<RecordLog>,
    pub tx: mpsc::UnboundedSender<Job>,
    pub http: reqwest::Client,
    pub data_dir: PathBuf,
}

pub struct Job {
    pub request_id: String,
    pub hook_id: String,
    pub raw_body: Arc<Vec<u8>>,
    pub context: TemplateContext,
    pub route: Arc<RouteConfig>,
    pub method: String,
    pub content_type: String,
    pub remote_ip: String,
}

pub async fn build(
    base: &'static str,
    build: Rocket<Build>,
    config: &Figment,
) -> Result<Rocket<Build>> {
    let mut settings: Settings = if config.find_value("hooks").is_ok() {
        config
            .extract_inner("hooks")
            .map_err(|err| anyhow::anyhow!("invalid `hooks` config: {err}"))?
    } else {
        Settings::default()
    };
    settings.normalize();

    let data_dir = PathBuf::from(utils::get_data_path());
    let log_path = {
        let configured = PathBuf::from(&settings.log_path);
        if configured.is_absolute() {
            configured
        } else {
            data_dir.join(configured)
        }
    };

    let mut routes = HashMap::new();
    for (id, route) in &settings.routes {
        if id.is_empty() || id.contains('/') {
            log::error!("hooks: invalid route id {:?}; skipped", id);
            continue;
        }
        if route.actions.is_empty() {
            log::warn!("hooks: route {:?} has no actions", id);
        }
        routes.insert(id.clone(), Arc::new(route.clone()));
    }
    for (name, token) in &settings.tokens {
        if token.token.is_empty() {
            log::warn!(
                "hooks: token {:?} has an empty value; it can never match",
                name
            );
        }
        if token.allow.is_empty() {
            log::warn!("hooks: token {:?} has an empty allow list", name);
        }
    }
    if settings.tokens.is_empty() {
        log::warn!("hooks: no tokens configured; every request will be rejected");
    }
    if routes.is_empty() {
        log::warn!("hooks: no routes configured");
    }

    let log = RecordLog::open(log_path.clone(), settings.preview_bytes)
        .await
        .with_context(|| format!("failed to open hooks log {}", log_path.display()))?;
    let http = reqwest::Client::builder()
        .user_agent(format!("secretary-hooks/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .context("failed to build HTTP client")?;
    let tokens = settings.tokens.clone();
    let (tx, rx) = mpsc::unbounded_channel();
    let state = Arc::new(AppState {
        settings,
        tokens,
        routes,
        log,
        tx,
        http,
        data_dir,
    });

    worker::spawn(state.clone(), rx);
    log::info!(
        "hooks: {} route(s), {} token(s), log {}",
        state.routes.len(),
        state.tokens.len(),
        state.log.path().display()
    );

    let build = api::mount(base, build);
    Ok(build.manage(state))
}
