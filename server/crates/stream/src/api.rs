use std::{io::Cursor, sync::Arc};

use rocket::{
    get,
    http::{ContentType, Status},
    post, routes,
    response::{self, Responder, Response},
    Build, Request, Rocket, State,
};
use serde::Serialize;

use crate::{repo, sync, AppState, SyncInfo};

struct ApiBytes {
    status: Status,
    content_type: ContentType,
    cache: String,
    bytes: Vec<u8>,
}

impl<'r> Responder<'r, 'static> for ApiBytes {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        let mut builder = Response::build();
        builder
            .status(self.status)
            .header(self.content_type)
            .raw_header("Cache-Control", self.cache)
            .sized_body(self.bytes.len(), Cursor::new(self.bytes));
        Ok(builder.finalize())
    }
}

pub fn mount(base: &'static str, build: Rocket<Build>) -> Rocket<Build> {
    build.mount(
        base,
        routes![records, raw_record, media, trigger_sync, status],
    )
}

#[get("/records")]
fn records(state: &State<Arc<AppState>>) -> Result<ApiBytes, Status> {
    let records = state
        .records
        .read()
        .map_err(|_| Status::InternalServerError)?
        .clone();
    Ok(json_response(&records, Status::Ok, "no-cache"))
}

#[get("/records/<name>")]
fn raw_record(state: &State<Arc<AppState>>, name: &str) -> Result<ApiBytes, Status> {
    let bytes =
        repo::read_yaml(&state.settings.repo_path, name).map_err(|_| Status::NotFound)?;
    Ok(bytes_response(
        bytes,
        ContentType::parse_flexible("text/yaml; charset=utf-8").unwrap_or(ContentType::Plain),
        Status::Ok,
        "no-cache",
    ))
}

#[get("/media/<name>")]
fn media(state: &State<Arc<AppState>>, name: &str) -> Result<ApiBytes, Status> {
    let bytes =
        repo::read_media(&state.settings.repo_path, name).map_err(|_| Status::NotFound)?;
    Ok(bytes_response(
        bytes,
        media_content_type(name),
        Status::Ok,
        "public, max-age=31536000, immutable",
    ))
}

#[post("/sync")]
async fn trigger_sync(state: &State<Arc<AppState>>) -> ApiBytes {
    let state = state.inner();
    let _guard = match state.sync_lock.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            return json_response(
                &SyncResponse::failure("sync already running"),
                Status::Conflict,
                "no-store",
            )
        }
    };

    match sync::sync(&state.settings).await {
        Ok(result) => {
            let records = repo::load_records(&state.settings.repo_path);
            let count = records.len();
            if let Ok(mut cache) = state.records.write() {
                *cache = records;
            }
            if let Ok(mut last) = state.last_sync.write() {
                *last = Some(SyncInfo {
                    revision: result.revision.clone(),
                    synced_at: chrono::Local::now().to_rfc3339(),
                    records: count,
                });
            }
            log::warn!(
                "stream sync ok: records={}, revision={}",
                count,
                result.revision
            );
            json_response(
                &SyncResponse::success(result.revision, count),
                Status::Ok,
                "no-store",
            )
        }
        Err(error) => {
            log::warn!("stream sync failed: {error:#}");
            json_response(
                &SyncResponse::failure("sync failed"),
                Status::BadGateway,
                "no-store",
            )
        }
    }
}

#[get("/status")]
fn status(state: &State<Arc<AppState>>) -> Result<ApiBytes, Status> {
    let last = state
        .last_sync
        .read()
        .map_err(|_| Status::InternalServerError)?
        .clone();
    Ok(json_response(&last, Status::Ok, "no-store"))
}

#[derive(Serialize)]
struct SyncResponse {
    ok: bool,
    revision: Option<String>,
    records: Option<usize>,
    error: Option<String>,
}

impl SyncResponse {
    fn success(revision: String, records: usize) -> Self {
        Self {
            ok: true,
            revision: Some(revision),
            records: Some(records),
            error: None,
        }
    }

    fn failure(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            revision: None,
            records: None,
            error: Some(error.into()),
        }
    }
}

fn media_content_type(name: &str) -> ContentType {
    let mime = std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| match extension.to_ascii_lowercase().as_str() {
            "avif" => "image/avif",
            "webp" => "image/webp",
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            _ => "application/octet-stream",
        })
        .unwrap_or("application/octet-stream");
    ContentType::parse_flexible(mime).unwrap_or(ContentType::Binary)
}

fn json_response<T: Serialize>(value: &T, status: Status, cache: &str) -> ApiBytes {
    let bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    bytes_response(bytes, ContentType::JSON, status, cache)
}

fn bytes_response(
    bytes: Vec<u8>,
    content_type: ContentType,
    status: Status,
    cache: &str,
) -> ApiBytes {
    ApiBytes {
        status,
        content_type,
        cache: cache.to_string(),
        bytes,
    }
}
