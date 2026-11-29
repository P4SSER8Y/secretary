use chrono::{self, Local, NaiveDate};
use kindle::Context;
use serde::{Deserialize, Serialize};
use once_cell::sync::OnceCell;
use rocket::figment::Figment;
use rocket::form::{Form, FromForm};
use rocket::response::status::NotFound;
use rocket::http::Status;
use rocket::{http::ContentType, Build, Rocket};
use std::collections::HashMap;
use std::io::Cursor;
use std::vec;

static DEVICE_NAME: OnceCell<String> = OnceCell::new();
static DEVICE_ID: OnceCell<String> = OnceCell::new();
static DASHBOARD_PATH: OnceCell<Option<String>> = OnceCell::new();

pub fn build(base: &'static str, build: Rocket<Build>, config: &Figment) -> Rocket<Build> {
    kindle::set_default_style(
        config
            .find_value("kindle.style")
            .ok()
            .and_then(|x| x.to_i128().and_then(|x| Some(x as usize))),
    );
    let mut font_map = HashMap::new();
    let list = config.find_value("kindle.fonts");
    if let Ok(list) = list {
        if let Some(list) = list.as_dict() {
            for item in list {
                let name = item.0;
                if let Some(path) = item.1.as_str() {
                    let path = std::path::Path::new(utils::get_data_path()).join(path);
                    font_map.insert(name.clone(), path.to_str().unwrap().to_string());
                }
            }
        }
    }
    kindle::load_fonts(font_map);

    let device_name = config
        .find_value("kindle.device_name")
        .ok()
        .and_then(|x| x.into_string())
        .unwrap_or_else(|| "kindle".to_string());
    let device_id = device_name.clone();
    let state_topic = format!("secretary/{}/state", device_id);
    let availability_topic = format!("secretary/{}/availability", device_id);
    DEVICE_NAME.set(device_name.clone()).ok();
    DEVICE_ID.set(device_id.clone()).ok();

    let dashboard_path = config
        .find_value("kindle.dashboard_path")
        .ok()
        .and_then(|x| x.into_string())
        .filter(|path| !path.is_empty())
        // 没配时和 upload_image 用同一个默认路径，否则推上来的图 style=3 读不到
        .or_else(|| Some(format!("{}/kindle/dashboard.png", utils::get_data_path())));
    DASHBOARD_PATH.set(dashboard_path).ok();

    mqtt::publish_discovery(&mqtt::HassDeviceConfig {
        name: device_name.to_string(),
        device_id: device_id.clone(),
        state_topic,
        availability_topic: Some(availability_topic),
    });
    mqtt::publish_availability(&device_id, "online");

    build.mount(
        base,
        routes![main, report, get_cfg, set_cfg, upload_image, status, get_mode, set_mode],
    )
}

async fn save_battery(battery: usize) -> Result<(), anyhow::Error> {
    use influxdb2::models::DataPoint;
    tsdb::write(vec![DataPoint::builder("device")
        .tag("name", "kindle")
        .field("power", battery as f64)
        .build()?])
    .await?;
    Ok(())
}

#[get("/?<battery>&<style>&<now>&<charging>&<preview>")]
async fn main(
    battery: Option<usize>,
    style: Option<usize>,
    now: Option<String>,
    charging: Option<u8>,
    preview: Option<u8>,
) -> Result<(ContentType, Vec<u8>), NotFound<()>> {
    info!("{:?}", now);
    let now = match now {
        Some(raw) => {
            let date = NaiveDate::parse_from_str(&raw, "%Y-%m-%d");
            if let Ok(date) = date {
                let naive_datetime = date.and_hms_opt(0, 0, 0).unwrap();
                naive_datetime.and_local_timezone(Local).unwrap()
            } else {
                Local::now()
            }
        }
        None => Local::now(),
    };
    let is_preview = preview.unwrap_or(0) != 0;
    let mut battery = battery;
    if is_preview {
        // 预览请求（/kindle/?preview=1）：只出图，不落任何状态，
        // 免得把「设备已唤醒」的 last_seen 和电量写脏
        if battery.is_none() {
            battery = utils::database::Db::new()
                .get("kindle/battery")
                .unwrap_or(None);
        }
    } else if let Some(battery) = battery {
        let db = utils::database::Db::new();
        tokio::spawn(save_battery(battery));
        let _ = db.set("kindle/battery", &battery);
        if battery < 20 {
            bark::send(bark::Message {
                body: &format!("kindle's battery is low: {}%", battery),
                ..Default::default()
            })
            .await;
        }
    } else {
        let db = utils::database::Db::new();
        battery = db.get("kindle/battery").unwrap_or(None);
    }

    let now_local = Local::now();
    if !is_preview {
        let db = utils::database::Db::new();
        let _ = db.set("kindle/last_seen", &now_local.to_rfc3339());

        // 设备上报充电状态 → 驱动调试模式（每 15 秒刷新、不进入休眠）
        if let Some(charging) = charging {
            apply_charging(charging != 0, battery);
        }
    }

    if let (Some(device_id), Some(_device_name)) = (DEVICE_ID.get(), DEVICE_NAME.get()) {
        if !is_preview {
            mqtt::publish_state(device_id, battery, &now_local.to_rfc3339());
            mqtt::publish_availability(device_id, "online");
        }
    }

    let context = Context {
        battery: battery,
        now: Some(now),
        dashboard_path: DASHBOARD_PATH.get().and_then(|x| x.clone()),
    };
    info!("style={:?}", style);
    info!("now={:?}", context.now);
    info!("battery={:?}", context.battery);

    match kindle::factory(style, &context).await {
        Ok(img) => {
            let mut buffer: Vec<u8> = Vec::new();
            img.write_to(&mut Cursor::new(&mut buffer), image::ImageOutputFormat::Png)
                .expect("failed to encoded image");
            return Ok((ContentType::PNG, buffer));
        }
        Err(e) => {
            error!("{:?}", e);
            return Err(NotFound(()));
        }
    }
}


// ---------- Kindle 配置端点 ----------
//
//   GET  /kindle/cfg                -> JSON
//   GET  /kindle/cfg?format=text    -> key=value（Kindle 端解析这个，省得解析 JSON）
//   POST /kindle/cfg                -> form: sleep=0&interval=600&style=2（只改传了的字段）
//
// 存在 sled 的 kindle/config 键里，和 kindle/battery 同一个库。

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cfg {
    sleep: bool,
    interval: u64,
    style: Option<usize>,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            sleep: true,
            interval: 10800,
            style: None,
        }
    }
}

const CFG_KEY: &str = "kindle/config";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Applied {
    cfg: Cfg,
    at: i64,
}

const APPLIED_KEY: &str = "kindle/applied";

fn load_applied() -> Option<Applied> {
    utils::database::Db::new()
        .get::<Applied>(APPLIED_KEY)
        .ok()
        .flatten()
}

fn save_applied(a: &Applied) {
    let _ = utils::database::Db::new().set(APPLIED_KEY, a);
}

fn load_cfg() -> Cfg {
    utils::database::Db::new()
        .get::<Cfg>(CFG_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn save_cfg(cfg: &Cfg) {
    let _ = utils::database::Db::new().set(CFG_KEY, cfg);
}

fn now_epoch() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}

// ---------- 快刷模式（充电时保持刷新 / 手动限时） ----------
//
//   POST /kindle/mode   mode=fast&minutes=30   手动进快刷（默认 30 分钟）
//   POST /kindle/mode   mode=normal            立刻回普通节奏
//   GET  /kindle/mode                          看当前状态
//
// 快刷期间 /kindle/cfg 返回 interval=15 + sleep=0（设备据此每 15 秒刷一次且不进入休眠）。
// 设备拉图时带 charging=1/0 上报充电状态：
//   - 充电中且未充满 → 一直快刷
//   - 电量到 100     → 记下充满时刻，再撑 FULL_HOLD_SECS 后回普通节奏
//   - 上报 charging=0 → 立即回普通节奏
// 手动模式与充电模式互相独立，任一为真即快刷。

const FAST_INTERVAL: u64 = 30;
const FAST_DEFAULT_MINUTES: i64 = 30;
const FULL_HOLD_SECS: i64 = 30 * 60;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct FastState {
    /// 手动快刷到期时间（epoch 秒，0 = 没在跑）
    #[serde(default)]
    manual_until: i64,
    /// 手动快刷待消费的时长（秒，0 = 没有待开始的）。
    /// 设备睡着时点了「快刷」，窗口不在这里白白流逝 —— 等它下次拉配置才开始计时。
    #[serde(default)]
    manual_window: i64,
    /// 设备最近一次上报的充电状态
    #[serde(default)]
    charging: bool,
    /// 最近一次上报充电的时间
    #[serde(default)]
    charging_at: i64,
    /// 充满时刻（0 = 还没充满）
    #[serde(default)]
    full_at: i64,
}

impl FastState {
    fn active(&self, now: i64) -> bool {
        if self.manual_until > now {
            return true;
        }
        if !self.charging {
            return false;
        }
        if self.full_at > 0 {
            now < self.full_at + FULL_HOLD_SECS
        } else {
            true
        }
    }
}

fn fast_path() -> String {
    format!("{}/kindle/fast.json", utils::get_data_path())
}

// 用文件存（tmp + rename 原子写）而不是 sled：sled 在多实例/并发下会出现
// 「写进去了但下一次读又是旧值」，快刷窗口因此会莫名其妙消失。
fn load_fast() -> FastState {
    std::fs::read_to_string(fast_path())
        .ok()
        .and_then(|s| serde_json::from_str::<FastState>(&s).ok())
        .unwrap_or_default()
}

fn save_fast(state: &FastState) {
    let path = fast_path();
    if let Some(dir) = std::path::Path::new(&path).parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            warn!("kindle: create {:?} failed: {}", dir, e);
            return;
        }
    }
    let body = match serde_json::to_string(state) {
        Ok(b) => b,
        Err(e) => {
            warn!("kindle: serialize fast state failed: {}", e);
            return;
        }
    };
    let tmp = format!("{}.tmp", path);
    if let Err(e) = std::fs::write(&tmp, body) {
        warn!("kindle: write fast state failed: {}", e);
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        warn!("kindle: rename fast state failed: {}", e);
    }
}

/// 设备上报充电状态 → 更新调试模式判定的依据。
/// 充满（100%）记下时刻，再撑 FULL_HOLD_SECS 后回普通节奏；拔线立刻清标记。
fn apply_charging(charging: bool, battery: Option<usize>) {
    let mut state = load_fast();
    let stamp = now_epoch() as i64;
    state.charging = charging;
    state.charging_at = stamp;
    if charging {
        match battery {
            Some(b) if b >= 100 => {
                if state.full_at == 0 {
                    state.full_at = stamp;
                }
            }
            Some(_) => state.full_at = 0,
            None => {}
        }
    } else {
        state.full_at = 0;
    }
    save_fast(&state);
}

/// 设备来拉配置时调用：把「待开始的手动窗口」转成真正的倒计时。
/// 设备睡着时点的快刷不会在这里之前被消耗掉。
fn tick_fast() -> FastState {
    let mut state = load_fast();
    let now = now_epoch() as i64;
    if state.manual_window > 0 && state.manual_until <= now {
        state.manual_until = now + state.manual_window;
        state.manual_window = 0;
        save_fast(&state);
        warn!("kindle fast started, interval {} sleep 0 until {}", FAST_INTERVAL, state.manual_until);
    }
    state
}

/// (是否快刷, 生效 interval, 生效 sleep)
fn effective_cfg(pending: &Cfg, state: &FastState) -> (bool, u64, bool) {
    if state.active(now_epoch() as i64) {
        (true, FAST_INTERVAL, false)
    } else {
        (false, pending.interval, pending.sleep)
    }
}

fn mode_json(state: &FastState) -> String {
    let now = now_epoch() as i64;
    let fast = state.active(now);
    serde_json::json!({
        "debug": fast,
        "fast": fast,
        "interval": if fast { FAST_INTERVAL } else { 0 },
        "sleep": !fast,
        "charging": state.charging,
        "charging_at": state.charging_at,
        "manual_until": state.manual_until,
        "manual_remaining": (state.manual_until - now).max(0),
        "manual_window": state.manual_window,
        "full_at": state.full_at,
        "full_hold_remaining": if state.full_at > 0 {
            (state.full_at + FULL_HOLD_SECS - now).max(0)
        } else {
            0
        },
        "server_time": now,
    })
    .to_string()
}

fn apply_mode(
    state: &mut FastState,
    mode: Option<&str>,
    minutes: Option<i64>,
) -> Result<(), String> {
    let now = now_epoch() as i64;
    match mode {
        None => Ok(()),
        Some("normal") | Some("off") | Some("slow") => {
            state.manual_until = 0;
            state.manual_window = 0;
            Ok(())
        }
        Some("debug") | Some("fast") => {
            let secs = minutes.unwrap_or(FAST_DEFAULT_MINUTES).clamp(1, 24 * 60) * 60;
            if state.manual_until > now {
                // 设备正在快刷循环里：直接延长
                state.manual_until = now + secs;
                state.manual_window = 0;
            } else {
                // 设备可能还睡着：窗口先挂着，等它下次拉配置才开始倒计时
                state.manual_window = secs;
                state.manual_until = 0;
            }
            Ok(())
        }
        Some(other) => Err(format!("mode 只能是 fast / normal，收到 {:?}", other)),
    }
}

/// `GET /kindle/mode` 查看；带 `?mode=fast&minutes=30` 时顺便切换（方便做成手机书签一键触发）
#[get("/mode?<mode>&<minutes>")]
fn get_mode(mode: Option<String>, minutes: Option<i64>) -> (ContentType, String) {
    let mut state = load_fast();
    if let Err(e) = apply_mode(&mut state, mode.as_deref(), minutes) {
        return (
            ContentType::JSON,
            serde_json::json!({"ok": false, "error": e}).to_string(),
        );
    }
    if mode.is_some() {
        save_fast(&state);
        warn!("kindle mode via GET: {:?}", state);
    }
    (ContentType::JSON, mode_json(&state))
}

#[derive(FromForm)]
struct ModeForm {
    mode: Option<String>,
    minutes: Option<i64>,
}

#[post("/mode", data = "<form>")]
fn set_mode(form: Form<ModeForm>) -> (ContentType, String) {
    let form = form.into_inner();
    let mut state = load_fast();
    if let Err(e) = apply_mode(&mut state, form.mode.as_deref(), form.minutes) {
        return (
            ContentType::JSON,
            serde_json::json!({"ok": false, "error": e}).to_string(),
        );
    }
    save_fast(&state);
    warn!("kindle mode: {:?}", state);
    (ContentType::JSON, mode_json(&state))
}

fn cfg_json(pending: &Cfg, applied: Option<&Applied>, state: &FastState) -> String {
    let (fast, interval, sleep) = effective_cfg(pending, state);
    let mut v = serde_json::json!({
        "sleep": sleep,
        "interval": interval,
        "style": pending.style,
        "next_refresh_in": if sleep { interval } else { 0 },
        "debug": fast,
        "fast": fast,
        "server_time": now_epoch(),
    });
    match applied {
        Some(a) => {
            v["applied"] = serde_json::json!({
                "sleep": a.cfg.sleep,
                "interval": a.cfg.interval,
                "style": a.cfg.style,
                "at": a.at,
            });
            v["pending"] = serde_json::json!(a.cfg.sleep != sleep
                || a.cfg.interval != interval
                || a.cfg.style != pending.style);
        }
        None => {
            v["applied"] = serde_json::Value::Null;
            v["pending"] = serde_json::json!(true);
        }
    }
    v.to_string()
}

fn cfg_text(pending: &Cfg, applied: Option<&Applied>, state: &FastState) -> String {
    let (fast, interval, sleep) = effective_cfg(pending, state);
    let (a_sleep, a_interval, a_style, a_at, pending_flag) = match applied {
        Some(a) => (
            if a.cfg.sleep { 1 } else { 0 },
            a.cfg.interval,
            a.cfg.style.map(|s| s.to_string()).unwrap_or_default(),
            a.at,
            if a.cfg.sleep != sleep
                || a.cfg.interval != interval
                || a.cfg.style != pending.style
            {
                1
            } else {
                0
            },
        ),
        None => (0, 0, String::new(), 0, 1),
    };
    format!(
        "sleep={}\ninterval={}\nstyle={}\nnext_refresh_in={}\nserver_time={}\napplied_sleep={}\napplied_interval={}\napplied_style={}\napplied_at={}\npending={}\ndebug={}\nfast={}\n",
        if sleep { 1 } else { 0 },
        interval,
        pending.style.map(|s| s.to_string()).unwrap_or_default(),
        if sleep { interval } else { 0 },
        now_epoch(),
        a_sleep,
        a_interval,
        a_style,
        a_at,
        pending_flag,
        if fast { 1 } else { 0 },
        if fast { 1 } else { 0 },
    )
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = |x: u8| -> Option<u8> {
                    match x {
                        b'0'..=b'9' => Some(x - b'0'),
                        b'a'..=b'f' => Some(x - b'a' + 10),
                        b'A'..=b'F' => Some(x - b'A' + 10),
                        _ => None,
                    }
                };
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                out.push(b[i]);
            }
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// 只认 sleep / interval / style 三个字段，非法值忽略
fn apply_form(cfg: &mut Cfg, body: &str) {
    for pair in body.split('&') {
        let mut it = pair.splitn(2, '=');
        let k = it.next().unwrap_or("").trim();
        let v = url_decode(it.next().unwrap_or("").trim());
        match k {
            "sleep" => cfg.sleep = !(v == "0" || v == "false" || v.is_empty()),
            "interval" => {
                if let Ok(n) = v.parse::<u64>() {
                    cfg.interval = n.min(30 * 24 * 3600);
                }
            }
            "style" => {
                if v.is_empty() {
                    cfg.style = None;
                } else if let Ok(n) = v.parse::<usize>() {
                    cfg.style = Some(n);
                }
            }
            _ => {}
        }
    }
}

/// 设备每轮循环的第 1 步：只上报状态（电量 / 是否充电），不拉图、不改配置。
///
/// 顺序很要紧：必须在 /kindle/cfg 之前调用，服务端先知道「在充电」，
/// 紧接着那次 cfg 才会给出 sleep=0，设备才不会白睡一轮。
#[get("/report?<battery>&<charging>")]
fn report(battery: Option<usize>, charging: Option<u8>) -> (ContentType, String) {
    let now_local = Local::now();
    let db = utils::database::Db::new();
    let _ = db.set("kindle/last_seen", &now_local.to_rfc3339());
    if let Some(b) = battery {
        let _ = db.set("kindle/battery", &b);
    }
    if let Some(c) = charging {
        apply_charging(c != 0, battery);
    }
    let state = tick_fast();
    let pending = load_cfg();
    let (debug, interval, sleep) = effective_cfg(&pending, &state);
    let body = serde_json::json!({
        "ok": true,
        "debug": debug,
        "charging": state.charging,
        "battery": battery,
        "interval": interval,
        "sleep": sleep,
        "style": pending.style,
        "server_time": now_epoch(),
    });
    (ContentType::JSON, body.to_string())
}

#[get("/cfg?<format>&<applied_sleep>&<applied_interval>&<applied_style>&<peek>")]
fn get_cfg(
    format: Option<String>,
    applied_sleep: Option<String>,
    applied_interval: Option<String>,
    applied_style: Option<String>,
    peek: Option<u8>,
) -> (ContentType, String) {
    let pending = load_cfg();

    // 设备把「当前已生效的配置」带上来，记下来供 /kindle/cfg 展示
    if applied_sleep.is_some() || applied_interval.is_some() || applied_style.is_some() {
        let cfg = Cfg {
            sleep: applied_sleep
                .as_deref()
                .map(|v| v != "0" && v != "false" && !v.is_empty())
                .unwrap_or(true),
            interval: applied_interval
                .as_deref()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0),
            style: applied_style.and_then(|v| {
                if v.is_empty() {
                    None
                } else {
                    v.parse::<usize>().ok()
                }
            }),
        };
        save_applied(&Applied { cfg, at: now_epoch() as i64 });
    }

    let applied = load_applied();
    // 只有设备来拉配置才消费「待开始的快刷窗口」；控制台/脚本查询要带 peek=1，
    // 否则轮询一下就把窗口白白点着了
    let fast = if peek.unwrap_or(0) != 0 {
        load_fast()
    } else {
        tick_fast()
    };
    match format.as_deref() {
        Some("text") => (ContentType::Plain, cfg_text(&pending, applied.as_ref(), &fast)),
        _ => (ContentType::JSON, cfg_json(&pending, applied.as_ref(), &fast)),
    }
}

#[post("/cfg", data = "<body>")]
fn set_cfg(body: String) -> (ContentType, String) {
    let mut cfg = load_cfg();
    apply_form(&mut cfg, &body);
    save_cfg(&cfg);
    info!("kindle config updated: {:?}", cfg);
    (ContentType::JSON, cfg_json(&cfg, load_applied().as_ref(), &load_fast()))
}

// ---------- 设备状态（给外部出图脚本读电量/上次唤醒） ----------
//
//   GET /kindle/status -> {"battery":88,"last_seen":"...","applied":{...},"pending":{...}}
//
// 这些值都是设备自己上报后存在 sled 里的，外部脚本拿不到 sled，所以从这里读。

#[get("/status")]
fn status() -> (ContentType, String) {
    let db = utils::database::Db::new();
    let battery = db.get::<usize>("kindle/battery").ok().flatten();
    let last_seen = db.get::<String>("kindle/last_seen").ok().flatten();
    let applied = db.get::<Applied>("kindle/applied").ok().flatten();
    let pending = load_cfg();
    let body = serde_json::json!({
        "battery": battery,
        "last_seen": last_seen,
        "applied": applied,
        "pending": {
            "sleep": pending.sleep,
            "interval": pending.interval,
            "style": pending.style,
        },
        "server_time": now_epoch(),
    });
    (ContentType::JSON, body.to_string())
}


// ---------- 上传图片直接显示 ----------
//
//   POST /kindle/image   multipart/form-data，字段名 file
//
// 自动按 600x800 居中裁剪、转 16 级灰度、存到 dashboard_path，并返回处理后的 PNG。

#[derive(FromForm)]
struct KindleUpload<'r> {
    file: &'r [u8],
}

const TARGET_W: u32 = 600;
const TARGET_H: u32 = 800;

fn process_image(bytes: &[u8]) -> Result<image::GrayImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("decode failed: {e}"))?;
    let gray = img.to_luma8();
    let (w, h) = (gray.width() as f64, gray.height() as f64);
    if w < 1.0 || h < 1.0 {
        return Err("empty image".to_string());
    }

    // 等比放大到刚好盖住 600x800，再多出来的部分居中裁掉
    let scale = f64::max(TARGET_W as f64 / w, TARGET_H as f64 / h);
    let nw = ((w * scale).round() as u32).max(TARGET_W);
    let nh = ((h * scale).round() as u32).max(TARGET_H);
    let resized = image::imageops::resize(&gray, nw, nh, image::imageops::FilterType::Lanczos3);
    let x = (nw - TARGET_W) / 2;
    let y = (nh - TARGET_H) / 2;
    let mut out = image::imageops::crop_imm(&resized, x, y, TARGET_W, TARGET_H).to_image();

    // 16 级灰度：0,17,34,...,255
    for p in out.pixels_mut() {
        let v = (p.0[0] as f32 / 17.0).round() * 17.0;
        p.0[0] = v.min(255.0) as u8;
    }
    Ok(out)
}

fn dashboard_file() -> String {
    DASHBOARD_PATH
        .get()
        .cloned()
        .flatten()
        .unwrap_or_else(|| format!("{}/kindle/dashboard.png", utils::get_data_path()))
}

#[post("/image", data = "<data>", format = "multipart/form-data")]
fn upload_image(data: Form<KindleUpload<'_>>) -> Result<(ContentType, Vec<u8>), (Status, String)> {
    if data.file.is_empty() {
        return Err((Status::BadRequest, "empty file".to_string()));
    }
    let processed = process_image(data.file).map_err(|e| (Status::BadRequest, e))?;

    let path = dashboard_file();
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    processed
        .save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| (Status::InternalServerError, format!("save failed: {e}")))?;
    info!("kindle image saved to {} ({}x{})", path, processed.width(), processed.height());

    let mut buffer: Vec<u8> = Vec::new();
    processed
        .write_to(&mut Cursor::new(&mut buffer), image::ImageOutputFormat::Png)
        .map_err(|e| (Status::InternalServerError, format!("encode failed: {e}")))?;
    Ok((ContentType::PNG, buffer))
}
