use std::{
    fs,
    io::{Error, ErrorKind},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::Value;

const RECORDS_DIR: &str = "stream";
const MEDIA_DIR: &str = "media";

pub fn records_dir(repo: &Path) -> PathBuf {
    repo.join(RECORDS_DIR)
}

pub fn media_dir(repo: &Path) -> PathBuf {
    repo.join(MEDIA_DIR)
}

fn is_yaml(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            extension.eq_ignore_ascii_case("yml") || extension.eq_ignore_ascii_case("yaml")
        })
        .unwrap_or(false)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && Path::new(name).components().count() == 1
}

pub fn valid_yaml_name(name: &str) -> bool {
    safe_name(name) && is_yaml(name)
}

pub fn valid_media_name(name: &str) -> bool {
    if !safe_name(name) {
        return false;
    }
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "avif" | "webp" | "jpg" | "jpeg" | "png" | "gif"
            )
        })
        .unwrap_or(false)
}

pub fn load_records(repo: &Path) -> Vec<Value> {
    let dir = records_dir(repo);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => {
            log::warn!("stream: cannot read {:?}: {error}", dir);
            return Vec::new();
        }
    };

    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().map(|kind| kind.is_file()).unwrap_or(false))
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(is_yaml)
                .unwrap_or(false)
        })
        .collect();
    files.sort_by(|left, right| left.file_name().cmp(&right.file_name()));

    let mut records = Vec::new();
    for file in files {
        let raw = match fs::read_to_string(&file) {
            Ok(raw) => raw,
            Err(error) => {
                log::warn!("stream: cannot read {:?}: {error}", file);
                continue;
            }
        };

        for document in serde_yaml::Deserializer::from_str(&raw) {
            match Value::deserialize(document) {
                Ok(Value::Null) => {}
                Ok(record) => records.push(record),
                Err(error) => {
                    log::warn!("stream: cannot parse {:?}: {error}", file);
                    break;
                }
            }
        }
    }
    records
}

pub fn read_yaml(repo: &Path, name: &str) -> Result<Vec<u8>, Error> {
    if !valid_yaml_name(name) {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid yaml name"));
    }
    fs::read(records_dir(repo).join(name))
}

pub fn read_media(repo: &Path, name: &str) -> Result<Vec<u8>, Error> {
    if !valid_media_name(name) {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid media name"));
    }
    fs::read(media_dir(repo).join(name))
}
