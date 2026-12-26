use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

pub const DEFAULT_LOG_PATH: &str = "hooks/requests.jsonl";
pub const DEFAULT_PREVIEW_BYTES: usize = 4096;
pub const DEFAULT_CONCURRENCY: usize = 4;
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

fn default_log_path() -> String {
    DEFAULT_LOG_PATH.to_string()
}

fn default_allow() -> Vec<String> {
    vec!["*".to_string()]
}

fn default_method() -> String {
    "POST".to_string()
}

fn default_true() -> bool {
    true
}

/// `[hooks]` config:
///
/// ```toml
/// [hooks]
/// log = "hooks/requests.jsonl"
/// preview_bytes = 4096
/// max_concurrency = 4
/// max_body_bytes = 67108864
/// timeout = 60
///
/// [hooks.tokens]
/// phone = { token = "long-random-token", allow = ["*"] }
///
/// [hooks.routes.download]
/// actions = [
///   { type = "exec", command = "/bin/sh", args = ["-c", "echo hi"] },
/// ]
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "log")]
    pub log_path: String,
    pub preview_bytes: usize,
    pub max_concurrency: usize,
    /// Default timeout in seconds for `exec` / `http` actions. `0` disables it.
    pub timeout: u64,
    pub max_body_bytes: u64,
    pub tokens: HashMap<String, TokenConfig>,
    pub routes: HashMap<String, RouteConfig>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            log_path: default_log_path(),
            preview_bytes: DEFAULT_PREVIEW_BYTES,
            max_concurrency: DEFAULT_CONCURRENCY,
            timeout: DEFAULT_TIMEOUT_SECS,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            tokens: HashMap::new(),
            routes: HashMap::new(),
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        if self.log_path.trim().is_empty() {
            self.log_path = default_log_path();
        }
        if self.max_concurrency == 0 {
            self.max_concurrency = DEFAULT_CONCURRENCY;
        }
        if self.max_body_bytes == 0 {
            self.max_body_bytes = DEFAULT_MAX_BODY_BYTES;
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TokenConfig {
    pub token: String,
    #[serde(default = "default_allow")]
    pub allow: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RouteConfig {
    pub description: Option<String>,
    pub actions: Vec<Action>,
    /// Continue with the remaining actions when one action fails.
    pub continue_on_error: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Run a command. The raw request body is sent to stdin.
    ///
    /// `command` is used as-is; only `args`, `env` values and `cwd` support
    /// `{{ ... }}` templates. Keeping the program name static means request
    /// data cannot choose which binary is executed.
    Exec {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: HashMap<String, String>,
        #[serde(default)]
        cwd: Option<String>,
        /// `None` uses `hooks.timeout`; `Some(0)` disables the timeout.
        #[serde(default)]
        timeout: Option<u64>,
    },
    /// Send an HTTP request to another service.
    Http {
        #[serde(default = "default_method")]
        method: String,
        url: String,
        #[serde(default)]
        headers: HashMap<String, String>,
        #[serde(default)]
        query: HashMap<String, String>,
        /// A JSON value whose string leaves may contain `{{ ... }}` templates.
        /// The rendered value is serialized as JSON.
        #[serde(default)]
        json: Option<Value>,
        /// A body rendered as a string template. Mutually exclusive with `json`.
        #[serde(default)]
        body: Option<String>,
        /// When neither `json` nor `body` is set, forward the raw request body.
        #[serde(default = "default_true")]
        forward_body: bool,
        /// `None` uses `hooks.timeout`; `Some(0)` disables the timeout.
        #[serde(default)]
        timeout: Option<u64>,
    },
    /// Write bytes to a file below the server's data directory.
    File {
        /// Path relative to the data directory. Absolute paths and `..` are
        /// rejected. Supports templates.
        path: String,
        /// Template rendered to bytes. When omitted the raw request body is used.
        #[serde(default)]
        content: Option<String>,
        #[serde(default)]
        append: bool,
    },
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Action::Exec { .. } => "exec",
            Action::Http { .. } => "http",
            Action::File { .. } => "file",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use figment::{
        providers::{Format, Toml},
        Figment,
    };

    #[test]
    fn parses_documented_config_shape() {
        let figment = Figment::from(
            Toml::string(
                r#"
[default.hooks]
log = "hooks/requests.jsonl"

[default.hooks.tokens]
phone = { token = "abc", allow = ["*"] }

[default.hooks.routes.motrix]
description = "test"

[[default.hooks.routes.motrix.actions]]
type = "http"
method = "POST"
url = "http://example.test"

[default.hooks.routes.motrix.actions.json]
jsonrpc = "2.0"
params = [["{{body.magnet}}"]]
"#,
            )
            .nested(),
        )
        .select("release");

        let settings: Settings = figment.extract_inner("hooks").unwrap();
        assert_eq!(settings.log_path, "hooks/requests.jsonl");
        // Omitted scalars use the crate defaults.
        assert_eq!(settings.max_concurrency, DEFAULT_CONCURRENCY);
        assert_eq!(settings.preview_bytes, DEFAULT_PREVIEW_BYTES);
        assert_eq!(settings.tokens["phone"].token, "abc");

        let route = &settings.routes["motrix"];
        assert_eq!(route.actions.len(), 1);
        match &route.actions[0] {
            Action::Http { json, .. } => {
                let body = json.as_ref().expect("json body");
                assert_eq!(body["params"][0][0], "{{body.magnet}}");
            }
            other => panic!("unexpected action: {:?}", other.kind()),
        }
    }
}
