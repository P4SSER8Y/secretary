use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::{
    fs::{File, OpenOptions},
    io::AsyncWriteExt,
    sync::Mutex,
};

/// Append-only JSONL request/action log.
pub struct RecordLog {
    path: PathBuf,
    file: Mutex<File>,
    pub preview_bytes: usize,
}

impl RecordLog {
    pub async fn open(path: PathBuf, preview_bytes: usize) -> Result<Arc<Self>> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("create log directory {}", parent.display()))?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .await
            .with_context(|| format!("open log file {}", path.display()))?;
        Ok(Arc::new(Self {
            path,
            file: Mutex::new(file),
            preview_bytes,
        }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn write(&self, record: &Value) -> Result<()> {
        let mut line = serde_json::to_string(record).context("serialize log record")?;
        line.push('\n');
        let mut file = self.file.lock().await;
        file.write_all(line.as_bytes())
            .await
            .context("write log record")?;
        file.flush().await.context("flush log record")?;
        Ok(())
    }
}

/// Truncate a byte buffer for logging, replacing invalid UTF-8.
pub fn text_preview(bytes: &[u8], max: usize) -> (String, bool) {
    let truncated = bytes.len() > max;
    let take = bytes.len().min(max);
    (
        String::from_utf8_lossy(&bytes[..take]).into_owned(),
        truncated,
    )
}
