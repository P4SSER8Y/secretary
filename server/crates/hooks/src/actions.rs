use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

use crate::{config::Action, record::text_preview, template::TemplateContext, AppState, Job};

pub struct Outcome {
    pub ok: bool,
    pub detail: Value,
    pub error: Option<String>,
    pub duration_ms: u64,
}

impl Outcome {
    fn success(detail: Value) -> Self {
        Self {
            ok: true,
            detail,
            error: None,
            duration_ms: 0,
        }
    }

    fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            detail: Value::Object(Default::default()),
            error: Some(message.into()),
            duration_ms: 0,
        }
    }

    fn failure_with_detail(message: impl Into<String>, detail: Value) -> Self {
        Self {
            ok: false,
            detail,
            error: Some(message.into()),
            duration_ms: 0,
        }
    }
}

struct ActionCtx<'a> {
    state: &'a AppState,
    job: &'a Job,
    template: &'a TemplateContext,
}

pub async fn execute(action: &Action, job: &Job, state: &AppState) -> Outcome {
    let started = Instant::now();
    let ctx = ActionCtx {
        state,
        job,
        template: &job.context,
    };
    let mut outcome = match action {
        Action::Exec {
            command,
            args,
            env,
            cwd,
            timeout,
        } => run_exec(&ctx, command, args, env, cwd.as_deref(), *timeout).await,
        Action::Http {
            method,
            url,
            headers,
            query,
            json,
            body,
            forward_body,
            timeout,
        } => {
            run_http(
                &ctx,
                method,
                url,
                headers,
                query,
                json.as_ref(),
                body.as_deref(),
                *forward_body,
                *timeout,
            )
            .await
        }
        Action::File {
            path,
            content,
            append,
        } => run_file(&ctx, path, content.as_deref(), *append).await,
    };
    outcome.duration_ms = started.elapsed().as_millis() as u64;
    outcome
}

async fn run_exec(
    ctx: &ActionCtx<'_>,
    command: &str,
    args: &[String],
    env: &HashMap<String, String>,
    cwd: Option<&str>,
    timeout_override: Option<u64>,
) -> Outcome {
    let rendered_args = match args
        .iter()
        .map(|arg| ctx.template.render_str(arg))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(args) => args,
        Err(err) => return Outcome::failure(err),
    };
    let mut rendered_env = HashMap::new();
    for (key, value) in env {
        match ctx.template.render_str(value) {
            Ok(value) => {
                rendered_env.insert(key.clone(), value);
            }
            Err(err) => return Outcome::failure(err),
        }
    }

    let mut command = Command::new(command);
    command
        .args(&rendered_args)
        .envs(&rendered_env)
        .env("HOOK_ID", &ctx.job.hook_id)
        .env("HOOK_REQUEST_ID", &ctx.job.request_id)
        .env("HOOK_METHOD", &ctx.job.method)
        .env("HOOK_CONTENT_TYPE", &ctx.job.content_type)
        .env("HOOK_REMOTE_IP", &ctx.job.remote_ip)
        .env("HOOK_BODY_BYTES", ctx.job.raw_body.len().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(cwd) = cwd {
        let cwd = Path::new(cwd);
        if cwd.is_absolute() {
            command.current_dir(cwd);
        } else {
            command.current_dir(ctx.state.data_dir.join(cwd));
        }
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return Outcome::failure(format!("failed to spawn command: {err}")),
    };

    if let Some(mut stdin) = child.stdin.take() {
        let body = ctx.job.raw_body.clone();
        tokio::spawn(async move {
            // A command may exit without reading stdin; EPIPE is fine here.
            let _ = stdin.write_all(&body).await;
        });
    }

    let wait = child.wait_with_output();
    let timeout_secs = timeout_override.unwrap_or(ctx.state.settings.timeout);
    let output = if timeout_secs == 0 {
        wait.await
    } else {
        match timeout(Duration::from_secs(timeout_secs), wait).await {
            Ok(result) => result,
            Err(_) => {
                return Outcome::failure(format!("exec timed out after {timeout_secs}s"));
            }
        }
    };
    let output = match output {
        Ok(output) => output,
        Err(err) => return Outcome::failure(format!("failed to wait for command: {err}")),
    };

    let (stdout, stdout_truncated) = text_preview(&output.stdout, ctx.state.settings.preview_bytes);
    let (stderr, stderr_truncated) = text_preview(&output.stderr, ctx.state.settings.preview_bytes);
    let exit_code = output.status.code();
    let detail = json!({
        "exit_code": exit_code,
        "stdout": stdout,
        "stdout_truncated": stdout_truncated,
        "stderr": stderr,
        "stderr_truncated": stderr_truncated,
    });
    if output.status.success() {
        Outcome::success(detail)
    } else {
        let message = match exit_code {
            Some(code) => format!("command exited with code {code}"),
            None => "command terminated by signal".to_string(),
        };
        Outcome::failure_with_detail(message, detail)
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_http(
    ctx: &ActionCtx<'_>,
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    query: &HashMap<String, String>,
    json_body: Option<&Value>,
    body: Option<&str>,
    forward_body: bool,
    timeout_override: Option<u64>,
) -> Outcome {
    use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};

    if json_body.is_some() && body.is_some() {
        return Outcome::failure("http action cannot set both `json` and `body`");
    }

    let method = match reqwest::Method::from_bytes(method.trim().to_ascii_uppercase().as_bytes()) {
        Ok(method) => method,
        Err(err) => return Outcome::failure(format!("invalid HTTP method: {err}")),
    };
    let url = match ctx.template.render_str(url) {
        Ok(url) => url,
        Err(err) => return Outcome::failure(err),
    };
    if url.is_empty() {
        return Outcome::failure("http action url is empty");
    }

    let mut rendered_headers = HeaderMap::new();
    for (name, value) in headers {
        let value = match ctx.template.render_str(value) {
            Ok(value) => value,
            Err(err) => return Outcome::failure(err),
        };
        let name = match HeaderName::from_bytes(name.as_bytes()) {
            Ok(name) => name,
            Err(err) => return Outcome::failure(format!("invalid header name {name:?}: {err}")),
        };
        let value = match HeaderValue::from_str(&value) {
            Ok(value) => value,
            Err(err) => return Outcome::failure(format!("invalid header value for {name}: {err}")),
        };
        rendered_headers.insert(name, value);
    }

    let mut pairs = Vec::with_capacity(query.len());
    for (key, value) in query {
        let value = match ctx.template.render_str(value) {
            Ok(value) => value,
            Err(err) => return Outcome::failure(err),
        };
        pairs.push((key.clone(), value));
    }

    let (body_bytes, is_json) = if let Some(json_body) = json_body {
        let rendered = match ctx.template.render_json(json_body) {
            Ok(rendered) => rendered,
            Err(err) => return Outcome::failure(err),
        };
        let bytes = match serde_json::to_vec(&rendered) {
            Ok(bytes) => bytes,
            Err(err) => return Outcome::failure(format!("failed to serialize JSON body: {err}")),
        };
        (Some(bytes), true)
    } else if let Some(body) = body {
        let rendered = match ctx.template.render_str(body) {
            Ok(rendered) => rendered,
            Err(err) => return Outcome::failure(err),
        };
        (Some(rendered.into_bytes()), false)
    } else if forward_body && !ctx.job.raw_body.is_empty() {
        (Some(ctx.job.raw_body.as_ref().clone()), false)
    } else {
        (None, false)
    };

    if body_bytes.is_some() && !rendered_headers.contains_key(CONTENT_TYPE) {
        if is_json {
            rendered_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        } else if !ctx.job.content_type.is_empty() {
            if let Ok(value) = HeaderValue::from_str(&ctx.job.content_type) {
                rendered_headers.insert(CONTENT_TYPE, value);
            }
        }
    }

    let mut request = ctx.state.http.request(method, &url);
    if !rendered_headers.is_empty() {
        request = request.headers(rendered_headers);
    }
    if !pairs.is_empty() {
        request = request.query(&pairs);
    }
    if let Some(body_bytes) = body_bytes {
        request = request.body(body_bytes);
    }

    let timeout_secs = timeout_override.unwrap_or(ctx.state.settings.timeout);
    let response = if timeout_secs == 0 {
        request.send().await
    } else {
        match timeout(Duration::from_secs(timeout_secs), request.send()).await {
            Ok(response) => response,
            Err(_) => {
                return Outcome::failure(format!("http request timed out after {timeout_secs}s"));
            }
        }
    };
    let mut response = match response {
        Ok(response) => response,
        Err(err) => return Outcome::failure(format!("http request failed: {err}")),
    };

    let status = response.status();
    let mut response_body = Vec::new();
    let mut response_truncated = false;
    let preview_limit = ctx.state.settings.preview_bytes;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = preview_limit.saturating_sub(response_body.len());
                if chunk.len() > remaining {
                    response_body.extend_from_slice(&chunk[..remaining]);
                    response_truncated = true;
                    break;
                }
                response_body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(err) => {
                return Outcome::failure_with_detail(
                    format!("failed to read target response: {err}"),
                    json!({
                        "status": status.as_u16(),
                        "response_body": String::from_utf8_lossy(&response_body),
                        "response_body_truncated": response_truncated,
                    }),
                );
            }
        }
    }

    let detail = json!({
        "status": status.as_u16(),
        "response_body": String::from_utf8_lossy(&response_body),
        "response_body_truncated": response_truncated,
    });
    if status.is_success() {
        Outcome::success(detail)
    } else {
        Outcome::failure_with_detail(format!("target returned HTTP {}", status.as_u16()), detail)
    }
}

async fn run_file(ctx: &ActionCtx<'_>, path: &str, content: Option<&str>, append: bool) -> Outcome {
    let relative = match ctx.template.render_str(path) {
        Ok(relative) => relative,
        Err(err) => return Outcome::failure(err),
    };
    let full_path = match resolve_under_data(&ctx.state.data_dir, &relative) {
        Ok(path) => path,
        Err(err) => return Outcome::failure(err),
    };
    let bytes = if let Some(content) = content {
        match ctx.template.render_str(content) {
            Ok(content) => content.into_bytes(),
            Err(err) => return Outcome::failure(err),
        }
    } else {
        ctx.job.raw_body.as_ref().clone()
    };

    if let Some(parent) = full_path.parent() {
        if let Err(err) = tokio::fs::create_dir_all(parent).await {
            return Outcome::failure(format!(
                "failed to create directory {}: {err}",
                parent.display()
            ));
        }
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.create(true).write(true);
    if append {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let mut file = match options.open(&full_path).await {
        Ok(file) => file,
        Err(err) => {
            return Outcome::failure(format!("failed to open {}: {err}", full_path.display()));
        }
    };
    if let Err(err) = file.write_all(&bytes).await {
        return Outcome::failure(format!("failed to write {}: {err}", full_path.display()));
    }
    if let Err(err) = file.flush().await {
        return Outcome::failure(format!("failed to flush {}: {err}", full_path.display()));
    }

    Outcome::success(json!({
        "path": relative,
        "bytes": bytes.len(),
        "append": append,
    }))
}

fn resolve_under_data(data_dir: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.trim().is_empty() {
        return Err("file path is empty".to_string());
    }
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err("file path must be relative to the data directory".to_string());
    }
    for component in path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("file path must stay inside the data directory".to_string());
            }
        }
    }
    Ok(data_dir.join(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escaping_data_dir() {
        let data = Path::new("/data");
        assert!(resolve_under_data(data, "/etc/passwd").is_err());
        assert!(resolve_under_data(data, "../secret").is_err());
        assert!(resolve_under_data(data, "uploads/../x").is_err());
        assert_eq!(
            resolve_under_data(data, "uploads/photo.jpg").unwrap(),
            PathBuf::from("/data/uploads/photo.jpg")
        );
    }
}
