use std::sync::Arc;

use chrono::{Local, SecondsFormat};
use serde_json::json;
use tokio::sync::{mpsc, Semaphore};

use crate::{actions, AppState, Job};

pub fn spawn(state: Arc<AppState>, mut rx: mpsc::UnboundedReceiver<Job>) {
    tokio::spawn(async move {
        let limit = state.settings.max_concurrency.max(1);
        let permits = Arc::new(Semaphore::new(limit));
        while let Some(job) = rx.recv().await {
            let permit = match permits.clone().acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => break,
            };
            let state = state.clone();
            tokio::spawn(async move {
                execute_job(state, job).await;
                drop(permit);
            });
        }
    });
}

async fn execute_job(state: Arc<AppState>, job: Job) {
    let total = job.route.actions.len();
    let mut failed = 0usize;

    for (index, action) in job.route.actions.iter().enumerate() {
        let outcome = actions::execute(action, &job, &state).await;
        let record = json!({
            "ts": Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
            "event": "action",
            "request_id": &job.request_id,
            "hook": &job.hook_id,
            "index": index,
            "type": action.kind(),
            "ok": outcome.ok,
            "duration_ms": outcome.duration_ms,
            "detail": &outcome.detail,
            "error": &outcome.error,
        });
        if let Err(err) = state.log.write(&record).await {
            log::error!("hooks: failed to write action log: {}", err);
        }
        if !outcome.ok {
            failed += 1;
            if !job.route.continue_on_error {
                let record = json!({
                    "ts": Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
                    "event": "failed",
                    "request_id": &job.request_id,
                    "hook": &job.hook_id,
                    "action_index": index,
                    "error": &outcome.error,
                });
                if let Err(err) = state.log.write(&record).await {
                    log::error!("hooks: failed to write failure log: {}", err);
                }
                return;
            }
        }
    }

    let record = json!({
        "ts": Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
        "event": "completed",
        "request_id": &job.request_id,
        "hook": &job.hook_id,
        "actions": total,
        "failed_actions": failed,
        "ok": failed == 0,
    });
    if let Err(err) = state.log.write(&record).await {
        log::error!("hooks: failed to write completion log: {}", err);
    }
}
