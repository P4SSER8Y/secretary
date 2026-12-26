use std::sync::Arc;

use chrono::{Local, SecondsFormat};
use rocket::{
    data::{ByteUnit, Data},
    delete, get,
    http::Status,
    patch, post, put,
    request::{FromRequest, Outcome},
    routes,
    serde::json::Json,
    Build, Request, Rocket, State,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::{record::text_preview, template::TemplateContext, AppState, Job};

type ApiResponse = (Status, Json<Value>);

/// Request metadata collected before the body is read. The handler can then
/// authenticate/route the request without consuming the data stream.
struct HookRequest {
    method: String,
    path: String,
    content_type: String,
    remote_ip: String,
    query: Map<String, Value>,
    headers: Map<String, Value>,
    token: Option<String>,
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for HookRequest {
    type Error = std::convert::Infallible;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        Outcome::Success(Self {
            method: req.method().as_str().to_string(),
            path: req.uri().path().as_str().to_string(),
            content_type: req
                .headers()
                .get_one("content-type")
                .unwrap_or("")
                .to_string(),
            remote_ip: req.client_ip().map(|ip| ip.to_string()).unwrap_or_default(),
            query: query_map(req),
            headers: headers_map(req),
            token: extract_token(req).map(str::to_string),
        })
    }
}

pub fn mount(base: &'static str, build: Rocket<Build>) -> Rocket<Build> {
    build.mount(
        base,
        routes![get_hook, post_hook, put_hook, patch_hook, delete_hook],
    )
}

#[get("/<id>")]
async fn get_hook(state: &State<Arc<AppState>>, id: &str, hook: HookRequest) -> ApiResponse {
    handle_hook(state.inner().as_ref(), id, hook, None).await
}

#[post("/<id>", data = "<data>")]
async fn post_hook(
    state: &State<Arc<AppState>>,
    id: &str,
    hook: HookRequest,
    data: Data<'_>,
) -> ApiResponse {
    handle_hook(state.inner().as_ref(), id, hook, Some(data)).await
}

#[put("/<id>", data = "<data>")]
async fn put_hook(
    state: &State<Arc<AppState>>,
    id: &str,
    hook: HookRequest,
    data: Data<'_>,
) -> ApiResponse {
    handle_hook(state.inner().as_ref(), id, hook, Some(data)).await
}

#[patch("/<id>", data = "<data>")]
async fn patch_hook(
    state: &State<Arc<AppState>>,
    id: &str,
    hook: HookRequest,
    data: Data<'_>,
) -> ApiResponse {
    handle_hook(state.inner().as_ref(), id, hook, Some(data)).await
}

#[delete("/<id>", data = "<data>")]
async fn delete_hook(
    state: &State<Arc<AppState>>,
    id: &str,
    hook: HookRequest,
    data: Data<'_>,
) -> ApiResponse {
    handle_hook(state.inner().as_ref(), id, hook, Some(data)).await
}

fn error(status: Status, message: impl Into<String>) -> ApiResponse {
    (
        status,
        Json(json!({ "ok": false, "error": message.into() })),
    )
}

fn extract_token<'a>(req: &'a Request<'_>) -> Option<&'a str> {
    if let Some(value) = req.headers().get_one("authorization") {
        if let Some(token) = parse_bearer(value) {
            return Some(token);
        }
    }
    req.headers()
        .get_one("x-hook-token")
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

fn parse_bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn authenticate(state: &AppState, presented: &str, hook_id: &str) -> Option<(String, bool)> {
    for (name, config) in &state.tokens {
        if constant_time_eq(config.token.as_bytes(), presented.as_bytes()) {
            let allowed = config
                .allow
                .iter()
                .any(|allowed| allowed == "*" || allowed == hook_id);
            return Some((name.clone(), allowed));
        }
    }
    None
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn handle_hook(
    state: &AppState,
    id: &str,
    hook: HookRequest,
    data: Option<Data<'_>>,
) -> ApiResponse {
    let Some(presented) = hook.token.as_deref() else {
        log::warn!(
            "hooks: missing token for {:?} from {:?}",
            id,
            hook.remote_ip
        );
        return error(Status::Unauthorized, "missing or invalid token");
    };
    let Some((token_name, allowed)) = authenticate(state, presented, id) else {
        log::warn!(
            "hooks: invalid token for {:?} from {:?}",
            id,
            hook.remote_ip
        );
        return error(Status::Unauthorized, "missing or invalid token");
    };
    let Some(route) = state.routes.get(id).cloned() else {
        return error(Status::NotFound, "unknown hook");
    };
    if !allowed {
        log::warn!(
            "hooks: token {:?} is not allowed to call {:?} from {:?}",
            token_name,
            id,
            hook.remote_ip
        );
        return error(Status::Forbidden, "token is not allowed to call this hook");
    }

    let raw = match data {
        Some(data) => {
            let capped = match data
                .open(ByteUnit::Byte(state.settings.max_body_bytes))
                .into_bytes()
                .await
            {
                Ok(capped) => capped,
                Err(err) => {
                    log::warn!("hooks: failed to read request body for {:?}: {}", id, err);
                    return error(Status::BadRequest, "failed to read request body");
                }
            };
            if !capped.is_complete() {
                return error(Status::PayloadTooLarge, "request body is too large");
            }
            capped.into_inner()
        }
        None => Vec::new(),
    };

    let HookRequest {
        method,
        path,
        content_type,
        remote_ip,
        query,
        headers,
        token: _,
    } = hook;
    let received_at = Local::now().to_rfc3339_opts(SecondsFormat::Millis, false);
    let request_id = Uuid::new_v4().to_string();

    let body = match parse_body(&content_type, &raw) {
        Ok(body) => body,
        Err(err) => {
            log::warn!("hooks: invalid body for {:?}: {}", id, err);
            return error(Status::BadRequest, err);
        }
    };
    let context = json!({
        "hook": { "id": id },
        "request": {
            "id": &request_id,
            "method": &method,
            "path": &path,
            "content_type": &content_type,
            "remote_ip": &remote_ip,
            "received_at": &received_at,
        },
        "query": query,
        "headers": headers,
        "body": body,
    });
    let context = TemplateContext::new(context);

    let (body_preview, body_truncated) = text_preview(&raw, state.settings.preview_bytes);
    let record = json!({
        "ts": &received_at,
        "event": "received",
        "request_id": &request_id,
        "hook": id,
        "token": &token_name,
        "method": &method,
        "path": &path,
        "remote_ip": &remote_ip,
        "content_type": &content_type,
        "body_bytes": raw.len(),
        "body_preview": body_preview,
        "body_truncated": body_truncated,
        "query": &context.root()["query"],
    });
    if let Err(err) = state.log.write(&record).await {
        log::error!("hooks: failed to write request log: {}", err);
        return error(Status::InternalServerError, "failed to record request");
    }

    let job = Job {
        request_id: request_id.clone(),
        hook_id: id.to_string(),
        raw_body: Arc::new(raw),
        context,
        route,
        method,
        content_type,
        remote_ip,
    };
    if let Err(err) = state.tx.send(job) {
        log::error!("hooks: failed to dispatch {:?}: {}", id, err);
        return error(Status::InternalServerError, "hooks worker is unavailable");
    }

    (
        Status::Accepted,
        Json(json!({
            "ok": true,
            "request_id": request_id,
            "hook": id,
        })),
    )
}

fn parse_body(content_type: &str, raw: &[u8]) -> Result<Value, String> {
    if raw.is_empty() {
        return Ok(Value::Null);
    }
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type == "application/json" || media_type.ends_with("+json") {
        return serde_json::from_slice(raw).map_err(|err| format!("invalid JSON body: {err}"));
    }
    if media_type == "application/x-www-form-urlencoded" {
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(raw) {
            insert_value(
                &mut map,
                key.into_owned(),
                Value::String(value.into_owned()),
            );
        }
        return Ok(Value::Object(map));
    }
    match std::str::from_utf8(raw) {
        Ok(text) => Ok(Value::String(text.to_string())),
        Err(_) => Ok(Value::Null),
    }
}

fn query_map(req: &Request<'_>) -> Map<String, Value> {
    let mut map = Map::new();
    if let Some(query) = req.uri().query() {
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            insert_value(
                &mut map,
                key.into_owned(),
                Value::String(value.into_owned()),
            );
        }
    }
    map
}

fn headers_map(req: &Request<'_>) -> Map<String, Value> {
    let mut map = Map::new();
    for header in req.headers().iter() {
        let name = header.name.as_str().to_ascii_lowercase();
        // Never expose credentials to templates by accident.
        if matches!(
            name.as_str(),
            "authorization" | "proxy-authorization" | "x-hook-token"
        ) {
            continue;
        }
        let value = header.value.as_ref().to_string();
        match map.get_mut(&name) {
            Some(Value::String(existing)) => {
                existing.push_str(", ");
                existing.push_str(&value);
            }
            _ => {
                map.insert(name, Value::String(value));
            }
        }
    }
    map
}

fn insert_value(map: &mut Map<String, Value>, key: String, value: Value) {
    match map.get_mut(&key) {
        Some(Value::Array(items)) => items.push(value),
        Some(existing) => {
            let old = std::mem::replace(existing, Value::Null);
            *existing = Value::Array(vec![old, value]);
        }
        None => {
            map.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_and_form_bodies() {
        assert_eq!(
            parse_body("application/json; charset=utf-8", br#"{"a":1}"#).unwrap(),
            json!({ "a": 1 })
        );
        assert_eq!(
            parse_body("application/x-www-form-urlencoded", b"a=1&a=2&b=x").unwrap(),
            json!({ "a": ["1", "2"], "b": "x" })
        );
        assert_eq!(parse_body("text/plain", b"hello").unwrap(), json!("hello"));
        assert_eq!(parse_body("text/plain", b"").unwrap(), Value::Null);
        assert!(parse_body("application/json", b"nope").is_err());
    }

    #[test]
    fn bearer_parsing_is_case_insensitive() {
        assert_eq!(parse_bearer("Bearer abc"), Some("abc"));
        assert_eq!(parse_bearer("bearer   abc  "), Some("abc"));
        assert_eq!(parse_bearer("Basic abc"), None);
        assert_eq!(parse_bearer("Bearer "), None);
    }

    #[test]
    fn compares_tokens_without_early_exit() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
