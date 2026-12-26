use std::{
    fs::{self, OpenOptions, Permissions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use tokio::{process::Command, time::timeout};

use crate::Settings;

pub struct SyncResult {
    pub revision: String,
}

struct Ssh {
    command: String,
    key_path: PathBuf,
}

pub async fn sync(settings: &Settings) -> Result<SyncResult> {
    let remote = settings
        .remote
        .clone()
        .context("stream remote is not configured")?;
    let ssh = prepare_ssh(settings)?;
    let result = sync_repo(settings, &remote, &ssh.command).await;
    let _ = fs::remove_file(&ssh.key_path);
    result
}

async fn sync_repo(settings: &Settings, remote: &str, ssh_command: &str) -> Result<SyncResult> {
    let repo = settings.repo_path.to_string_lossy().into_owned();
    let safe_directory = format!("safe.directory={}", settings.repo_path.display());

    if !settings.repo_path.exists() {
        if let Some(parent) = settings.repo_path.parent() {
            fs::create_dir_all(parent)?;
        }
        run_git(
            &[
                "clone".to_string(),
                "--branch".to_string(),
                settings.branch.clone(),
                "--single-branch".to_string(),
                remote.to_string(),
                repo.clone(),
            ],
            ssh_command,
            300,
        )
        .await
        .context("git clone failed")?;
    } else {
        run_git(
            &[
                "-c".to_string(),
                safe_directory.clone(),
                "-C".to_string(),
                repo.clone(),
                "fetch".to_string(),
                "--prune".to_string(),
                remote.to_string(),
                settings.branch.clone(),
            ],
            ssh_command,
            180,
        )
        .await
        .context("git fetch failed")?;
        run_git(
            &[
                "-c".to_string(),
                safe_directory.clone(),
                "-C".to_string(),
                repo.clone(),
                "reset".to_string(),
                "--hard".to_string(),
                "FETCH_HEAD".to_string(),
            ],
            ssh_command,
            60,
        )
        .await
        .context("git reset failed")?;
    }

    let revision = run_git(
        &[
            "-c".to_string(),
            safe_directory,
            "-C".to_string(),
            repo,
            "rev-parse".to_string(),
            "--short".to_string(),
            "HEAD".to_string(),
        ],
        ssh_command,
        30,
    )
    .await
    .context("git rev-parse failed")?;

    Ok(SyncResult {
        revision: revision.trim().to_string(),
    })
}

fn prepare_ssh(settings: &Settings) -> Result<Ssh> {
    let key = settings
        .ssh_key
        .as_deref()
        .context("stream ssh_key is not configured")?;
    if key.trim().is_empty() {
        bail!("stream ssh_key is empty");
    }
    if let Some(parent) = settings.known_hosts.parent() {
        fs::create_dir_all(parent)?;
    }

    let key_path = std::env::temp_dir().join(format!(
        "secretary-stream-{}.key",
        std::process::id()
    ));
    write_private_file(&key_path, key)?;

    let command = format!(
        "ssh -i '{}' -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile='{}'",
        key_path.display(),
        settings.known_hosts.display(),
    );
    Ok(Ssh { command, key_path })
}

fn write_private_file(path: &Path, content: &str) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content.as_bytes())?;
    if !content.ends_with('\n') {
        file.write_all(b"\n")?;
    }
    file.sync_all()?;
    fs::set_permissions(path, Permissions::from_mode(0o600))?;
    Ok(())
}

async fn run_git(args: &[String], ssh_command: &str, timeout_secs: u64) -> Result<String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", ssh_command)
        .kill_on_drop(true);

    let output = timeout(Duration::from_secs(timeout_secs), command.output())
        .await
        .map_err(|_| anyhow!("git timed out after {timeout_secs}s"))?
        .context("failed to run git")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("git failed ({}): {}", output.status, stderr.trim());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
