//! `/chore/api/*`：待办 + 纪念日的增删改，以及给 Kindle 出图脚本用的 `/board`。

use chrono::{Datelike, Local, NaiveDate};
use rocket::{
    delete,
    form::{Form, FromForm},
    get,
    http::{ContentType, Status},
    post,
    routes,
    serde::json::Json,
    Build, Rocket,
};
use serde_json::{json, Value};

use crate::model::*;
use crate::store::{self, Store};

/// 出图时总行数上限
const MAX_ITEMS: usize = 6;
/// 纪念日最多占几行（剩下的让给待办）
const MAX_ANNIVERSARY_ITEMS: usize = 2;
/// 待办窗口：逾期 + 今天/明天/后天
const TODO_WINDOW_DAYS: i64 = 2;

pub fn build(base: &'static str, build: Rocket<Build>) -> Rocket<Build> {
    build.mount(
        base,
        routes![
            tasks,
            task_create,
            task_update,
            task_done,
            task_undo,
            task_delete,
            anniversaries,
            anniversary_create,
            anniversary_update,
            anniversary_delete,
            board,
        ],
    )
}

fn err(status: Status, msg: impl Into<String>) -> (Status, String) {
    (status, msg.into())
}

fn task_view(t: &Task, today: NaiveDate) -> Value {
    let due = t.due();
    let days = due.map(|d| (d - today).num_days());
    json!({
        "id": t.id,
        "title": t.title,
        "enabled": t.enabled,
        "rule": {"type": t.rule.kind, "n": t.rule.n, "weekday": t.rule.weekday},
        "rule_text": t.rule.text(),
        "anchor": t.anchor,
        "last_done": t.last_done,
        // 完成历史：最近的在前，前端详情展开用
        "history": t.history.iter().rev().collect::<Vec<_>>(),
        "done_count": t.history.len(),
        "next_due": due.map(fmt_date),
        "days_left": days,
        "overdue": days.map(|d| d < 0).unwrap_or(false),
        "due_text": due.map(|d| due_text(d, today)),
    })
}

fn anniversary_view(a: &Anniversary, today: NaiveDate) -> Value {
    let next = a.next_from(today);
    json!({
        "id": a.id,
        "title": a.title,
        "calendar": a.calendar,
        "month": a.month,
        "day": a.day,
        "leap": a.leap,
        "year": a.year,
        "remind_days": a.remind_days,
        "unit": a.unit,
        "enabled": a.enabled,
        "date_text": a.date_text(),
        "next_date": next.map(fmt_date),
        "days_left": next.map(|d| (d - today).num_days()),
    })
}

// ---------- 待办 ----------

#[get("/tasks")]
fn tasks() -> Json<Value> {
    let today = Local::now().date_naive();
    let store = store::load();
    let mut views: Vec<Value> = store.tasks.iter().map(|t| task_view(t, today)).collect();
    views.sort_by(|a, b| {
        let ka = a["next_due"].as_str().unwrap_or("9999-99-99").to_string();
        let kb = b["next_due"].as_str().unwrap_or("9999-99-99").to_string();
        ka.cmp(&kb)
    });
    Json(json!({"today": fmt_date(today), "tasks": views}))
}

#[derive(FromForm, Debug)]
struct TaskForm {
    title: Option<String>,
    #[field(name = "type")]
    kind: Option<String>,
    n: Option<u32>,
    weekday: Option<u8>,
    anchor: Option<String>,
    /// 「上次完成日」：给了就按它 + 周期 推进下次到期（提前做/延后做都以实际完成日为准）
    #[field(name = "last_done")]
    last_done: Option<String>,
    enabled: Option<bool>,
}

fn apply_task_form(task: &mut Task, form: &TaskForm) -> anyhow::Result<()> {
    if let Some(title) = &form.title {
        let title = title.trim();
        if !title.is_empty() {
            task.title = title.to_string();
        }
    }
    if let Some(kind) = &form.kind {
        if !kind.is_empty() {
            task.rule.kind = match kind.as_str() {
                "first_weekday_after" => "first_weekday_after".to_string(),
                _ => "every_n_days".to_string(),
            };
        }
    }
    if let Some(n) = form.n {
        task.rule.n = n.clamp(1, 3650);
    }
    if let Some(weekday) = form.weekday {
        task.rule.weekday = if (1..=7).contains(&weekday) {
            Some(weekday)
        } else {
            None
        };
    }
    if let Some(anchor) = &form.anchor {
        if !anchor.trim().is_empty() {
            let d = parse_date(anchor)
                .ok_or_else(|| anyhow::anyhow!("anchor 不是合法日期: {}", anchor))?;
            task.anchor = fmt_date(d);
        }
    }
    if let Some(last_done) = &form.last_done {
        let raw = last_done.trim();
        if raw.is_empty() {
            // 清空 = 当作从没完成过，回到 anchor 起算
            task.last_done = None;
        } else {
            let d = parse_date(raw)
                .ok_or_else(|| anyhow::anyhow!("上次完成日不是合法日期: {}", raw))?;
            task.last_done = Some(fmt_date(d));
        }
    }
    if let Some(enabled) = form.enabled {
        task.enabled = enabled;
    }
    Ok(())
}

#[post("/tasks", data = "<form>")]
fn task_create(form: Form<TaskForm>) -> Result<Json<Value>, (Status, String)> {
    let form = form.into_inner();
    let title = form.title.as_deref().unwrap_or("").trim().to_string();
    if title.is_empty() {
        return Err(err(Status::BadRequest, "title 不能为空"));
    }
    let today = Local::now().date_naive();
    let mut task = Task {
        id: store::new_id(),
        title,
        enabled: true,
        rule: Rule {
            kind: "every_n_days".to_string(),
            n: 1,
            weekday: None,
        },
        anchor: fmt_date(today),
        last_done: None,
        history: Vec::new(),
    };
    apply_task_form(&mut task, &form).map_err(|e| err(Status::BadRequest, e.to_string()))?;
    let view = task_view(&task, today);
    store::mutate(|s| {
        s.tasks.push(task);
        Ok(())
    })
    .map_err(|e| err(Status::InternalServerError, e.to_string()))?;
    Ok(Json(json!({"ok": true, "task": view})))
}

#[post("/tasks/<id>", data = "<form>")]
fn task_update(id: &str, form: Form<TaskForm>) -> Result<Json<Value>, (Status, String)> {
    let form = form.into_inner();
    let today = Local::now().date_naive();
    let updated = store::mutate(|s| {
        let task = s
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| anyhow::anyhow!("task not found: {}", id))?;
        apply_task_form(task, &form)?;
        Ok(task.clone())
    })
    .map_err(|e| err(Status::BadRequest, e.to_string()))?;
    Ok(Json(json!({"ok": true, "task": task_view(&updated, today)})))
}

#[post("/tasks/<id>/done?<date>")]
fn task_done(id: &str, date: Option<String>) -> Result<Json<Value>, (Status, String)> {
    let today = Local::now().date_naive();
    let done = date.as_deref().and_then(parse_date).unwrap_or(today);
    let updated = store::mutate(|s| {
        let task = s
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| anyhow::anyhow!("task not found: {}", id))?;
        task.history.push(fmt_date(done));
        if task.history.len() > 100 {
            task.history.remove(0);
        }
        task.last_done = Some(fmt_date(done));
        Ok(task.clone())
    })
    .map_err(|e| err(Status::NotFound, e.to_string()))?;
    Ok(Json(json!({"ok": true, "task": task_view(&updated, today)})))
}

#[post("/tasks/<id>/undo")]
fn task_undo(id: &str) -> Result<Json<Value>, (Status, String)> {
    let today = Local::now().date_naive();
    let updated = store::mutate(|s| {
        let task = s
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| anyhow::anyhow!("task not found: {}", id))?;
        task.history.pop();
        task.last_done = task.history.last().cloned();
        Ok(task.clone())
    })
    .map_err(|e| err(Status::NotFound, e.to_string()))?;
    Ok(Json(json!({"ok": true, "task": task_view(&updated, today)})))
}

#[delete("/tasks/<id>")]
fn task_delete(id: &str) -> Result<Json<Value>, (Status, String)> {
    store::mutate(|s| {
        let before = s.tasks.len();
        s.tasks.retain(|t| t.id != id);
        if s.tasks.len() == before {
            return Err(anyhow::anyhow!("task not found: {}", id));
        }
        Ok(())
    })
    .map_err(|e| err(Status::NotFound, e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

// ---------- 纪念日 ----------

#[get("/anniversaries")]
fn anniversaries() -> Json<Value> {
    let today = Local::now().date_naive();
    let store = store::load();
    let mut views: Vec<Value> = store
        .anniversaries
        .iter()
        .map(|a| anniversary_view(a, today))
        .collect();
    views.sort_by(|a, b| {
        let ka = a["next_date"].as_str().unwrap_or("9999-99-99").to_string();
        let kb = b["next_date"].as_str().unwrap_or("9999-99-99").to_string();
        ka.cmp(&kb)
    });
    Json(json!({"today": fmt_date(today), "anniversaries": views}))
}

#[derive(FromForm, Debug)]
struct AnniversaryForm {
    title: Option<String>,
    calendar: Option<String>,
    month: Option<u8>,
    day: Option<u8>,
    leap: Option<bool>,
    year: Option<i32>,
    remind_days: Option<u32>,
    unit: Option<String>,
    enabled: Option<bool>,
}

fn apply_anniversary_form(a: &mut Anniversary, form: &AnniversaryForm) -> anyhow::Result<()> {
    if let Some(title) = &form.title {
        let title = title.trim();
        if !title.is_empty() {
            a.title = title.to_string();
        }
    }
    if let Some(calendar) = &form.calendar {
        if !calendar.is_empty() {
            a.calendar = if calendar == "lunar" {
                "lunar".to_string()
            } else {
                "solar".to_string()
            };
        }
    }
    if let Some(month) = form.month {
        if !(1..=12).contains(&month) {
            return Err(anyhow::anyhow!("month 必须在 1-12"));
        }
        a.month = month;
    }
    if let Some(day) = form.day {
        if !(1..=30).contains(&day) {
            return Err(anyhow::anyhow!("day 必须在 1-30"));
        }
        a.day = day;
    }
    if let Some(leap) = form.leap {
        a.leap = leap;
    }
    if let Some(year) = form.year {
        a.year = if year > 0 { Some(year) } else { None };
    }
    if let Some(remind) = form.remind_days {
        a.remind_days = remind.clamp(0, 60);
    }
    if let Some(unit) = &form.unit {
        if !unit.is_empty() {
            a.unit = if unit == "age" {
                "age".to_string()
            } else {
                "years".to_string()
            };
        }
    }
    if let Some(enabled) = form.enabled {
        a.enabled = enabled;
    }
    Ok(())
}

#[post("/anniversaries", data = "<form>")]
fn anniversary_create(form: Form<AnniversaryForm>) -> Result<Json<Value>, (Status, String)> {
    let form = form.into_inner();
    let title = form.title.as_deref().unwrap_or("").trim().to_string();
    if title.is_empty() {
        return Err(err(Status::BadRequest, "title 不能为空"));
    }
    let today = Local::now().date_naive();
    let mut a = Anniversary {
        id: store::new_id(),
        title,
        calendar: "solar".to_string(),
        month: today.month() as u8,
        day: today.day() as u8,
        leap: false,
        year: None,
        remind_days: 7,
        unit: "years".to_string(),
        enabled: true,
    };
    apply_anniversary_form(&mut a, &form).map_err(|e| err(Status::BadRequest, e.to_string()))?;
    let view = anniversary_view(&a, today);
    store::mutate(|s| {
        s.anniversaries.push(a);
        Ok(())
    })
    .map_err(|e| err(Status::InternalServerError, e.to_string()))?;
    Ok(Json(json!({"ok": true, "anniversary": view})))
}

#[post("/anniversaries/<id>", data = "<form>")]
fn anniversary_update(
    id: &str,
    form: Form<AnniversaryForm>,
) -> Result<Json<Value>, (Status, String)> {
    let form = form.into_inner();
    let today = Local::now().date_naive();
    let updated = store::mutate(|s| {
        let a = s
            .anniversaries
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or_else(|| anyhow::anyhow!("anniversary not found: {}", id))?;
        apply_anniversary_form(a, &form)?;
        Ok(a.clone())
    })
    .map_err(|e| err(Status::BadRequest, e.to_string()))?;
    Ok(Json(json!({"ok": true, "anniversary": anniversary_view(&updated, today)})))
}

#[delete("/anniversaries/<id>")]
fn anniversary_delete(id: &str) -> Result<Json<Value>, (Status, String)> {
    store::mutate(|s| {
        let before = s.anniversaries.len();
        s.anniversaries.retain(|a| a.id != id);
        if s.anniversaries.len() == before {
            return Err(anyhow::anyhow!("anniversary not found: {}", id));
        }
        Ok(())
    })
    .map_err(|e| err(Status::NotFound, e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

// ---------- 出图用的看板 ----------

fn board_items(store: &Store, today: NaiveDate) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();

    // 纪念日：remind_days 之内的，最多占 MAX_ANNIVERSARY_ITEMS 行
    let mut ann: Vec<(i64, &Anniversary, NaiveDate)> = store
        .anniversaries
        .iter()
        .filter(|a| a.enabled)
        .filter_map(|a| a.next_from(today).map(|d| ((d - today).num_days(), a, d)))
        .filter(|(days, a, _)| *days >= 0 && *days <= a.remind_days as i64)
        .collect();
    ann.sort_by_key(|(days, _, _)| *days);
    for (days, a, d) in ann.into_iter().take(MAX_ANNIVERSARY_ITEMS) {
        let note = if days == 0 {
            "今天".to_string()
        } else {
            match a.year {
                Some(year) => {
                    let n = d.year() - year;
                    if n > 0 {
                        if a.unit == "age" {
                            format!("{n}岁")
                        } else {
                            format!("{n}周年")
                        }
                    } else {
                        format!("{days}天后")
                    }
                }
                None => format!("{days}天后"),
            }
        };
        items.push(json!({
            "kind": "anniversary",
            "title": a.title,
            "note": note,
            "strong": true,
        }));
    }

    // 待办：逾期 + 今天/明天/后天
    let mut todos: Vec<(i64, &Task, NaiveDate)> = store
        .tasks
        .iter()
        .filter(|t| t.enabled)
        .filter_map(|t| t.due().map(|d| ((d - today).num_days(), t, d)))
        .filter(|(days, _, _)| *days <= TODO_WINDOW_DAYS)
        .collect();
    todos.sort_by_key(|(days, _, _)| *days);
    for (days, t, d) in todos {
        if items.len() >= MAX_ITEMS {
            break;
        }
        items.push(json!({
            "kind": "todo",
            "title": t.title,
            "note": due_text(d, today),
            "strong": days <= 0,
        }));
    }

    // 还没满列：拿最近的几条未来待办补位，灰字 + 注明还有多少天，
    // 免得右边一栏空着半截（只有 window 内的待办时会出现）
    if items.len() < MAX_ITEMS {
        let mut later: Vec<(i64, &Task, NaiveDate)> = store
            .tasks
            .iter()
            .filter(|t| t.enabled)
            .filter_map(|t| t.due().map(|d| ((d - today).num_days(), t, d)))
            .filter(|(days, _, _)| *days > TODO_WINDOW_DAYS)
            .collect();
        later.sort_by_key(|(days, _, _)| *days);
        for (days, t, _) in later {
            if items.len() >= MAX_ITEMS {
                break;
            }
            items.push(json!({
                "kind": "todo",
                "title": t.title,
                "note": format!("{days}天"),
                "strong": false,
                "later": true,
            }));
        }
    }

    items
}

#[get("/board?<format>")]
fn board(format: Option<String>) -> (ContentType, String) {
    let today = Local::now().date_naive();
    let store = store::load();
    let items = board_items(&store, today);
    if format.as_deref() == Some("text") {
        let mut out = String::new();
        for item in &items {
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                item["kind"].as_str().unwrap_or(""),
                item["title"].as_str().unwrap_or(""),
                item["note"].as_str().unwrap_or("")
            ));
        }
        (ContentType::Plain, out)
    } else {
        (
            ContentType::JSON,
            json!({
                "today": fmt_date(today),
                "lunar_today": lunar_text(today),
                "items": items,
            })
            .to_string(),
        )
    }
}
