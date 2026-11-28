//! 存储：`<data_path>/chore/data.json`，读改写都加进程内锁，写入走 tmp+rename。

use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::model::{Anniversary, Task};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub anniversaries: Vec<Anniversary>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn dir() -> PathBuf {
    PathBuf::from(utils::get_data_path()).join("chore")
}

pub fn path() -> PathBuf {
    dir().join("data.json")
}

pub fn init() -> Result<()> {
    fs::create_dir_all(dir())?;
    if !path().exists() {
        save(&Store::default())?;
    }
    Ok(())
}

pub fn load() -> Store {
    match fs::read_to_string(path()) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_else(|e| {
            log::error!("chore data.json parse failed: {e}");
            Store::default()
        }),
        Err(_) => Store::default(),
    }
}

pub fn save(store: &Store) -> Result<()> {
    fs::create_dir_all(dir())?;
    let tmp = dir().join("data.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(store)?)?;
    fs::rename(&tmp, path())?;
    Ok(())
}

/// 读 → 改 → 写，全程持锁
pub fn mutate<T>(f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load();
    let out = f(&mut store)?;
    save(&store)?;
    Ok(out)
}

pub fn new_id() -> String {
    use rand::Rng;
    let n: u32 = rand::thread_rng().gen();
    format!("{n:08x}")
}
