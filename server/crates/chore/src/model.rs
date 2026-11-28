//! 待办与纪念日的数据模型，以及日期推进/农历换算。

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

pub const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

fn default_true() -> bool {
    true
}

fn default_remind() -> u32 {
    7
}

fn default_unit() -> String {
    "years".to_string()
}

/// `YYYY-MM-DD` → NaiveDate
pub fn parse_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()
}

pub fn fmt_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn weekday_from_u8(w: u8) -> Weekday {
    match w {
        1 => Weekday::Mon,
        2 => Weekday::Tue,
        3 => Weekday::Wed,
        4 => Weekday::Thu,
        5 => Weekday::Fri,
        6 => Weekday::Sat,
        _ => Weekday::Sun,
    }
}

/// 循环规则：
/// - `every_n_days`：每 n 天一次
/// - `first_weekday_after`：n 天之后的第一个周 weekday（1=周一 … 7=周日）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    #[serde(rename = "type")]
    pub kind: String,
    pub n: u32,
    #[serde(default)]
    pub weekday: Option<u8>,
}

impl Rule {
    pub fn text(&self) -> String {
        match self.kind.as_str() {
            "every_n_days" => format!("每 {} 天", self.n),
            "first_weekday_after" => match self.weekday {
                Some(w) if (1..=7).contains(&w) => {
                    format!("{} 天后的第一个{}", self.n, WEEKDAYS[(w - 1) as usize])
                }
                _ => format!("{} 天后的第一个周日", self.n),
            },
            other => other.to_string(),
        }
    }

    /// 从「上一次完成日」推进到「下次到期日」
    pub fn advance(&self, base: NaiveDate) -> NaiveDate {
        let n = self.n.max(1) as i64;
        match self.kind.as_str() {
            "first_weekday_after" => {
                let mut d = base + Duration::days(n);
                if let Some(w) = self.weekday {
                    if (1..=7).contains(&w) {
                        let target = weekday_from_u8(w);
                        let mut guard = 0;
                        while d.weekday() != target && guard < 7 {
                            d += Duration::days(1);
                            guard += 1;
                        }
                    }
                }
                d
            }
            _ => base + Duration::days(n),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub rule: Rule,
    /// 首次到期日（从未完成过时就是它）
    pub anchor: String,
    #[serde(default)]
    pub last_done: Option<String>,
    #[serde(default)]
    pub history: Vec<String>,
}

impl Task {
    pub fn due(&self) -> Option<NaiveDate> {
        match self.last_done.as_deref().and_then(parse_date) {
            Some(last) => Some(self.rule.advance(last)),
            None => parse_date(&self.anchor),
        }
    }
}

/// 纪念日：`calendar` = solar | lunar（农历用 month/day/leap 描述）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Anniversary {
    pub id: String,
    pub title: String,
    pub calendar: String,
    pub month: u8,
    pub day: u8,
    #[serde(default)]
    pub leap: bool,
    /// 起始年份：给了就显示「N 周年」/「N 岁」
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default = "default_remind")]
    pub remind_days: u32,
    /// years = 周年，age = 岁数
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 农历 → 公历。遇到该年没有闰月 / 没有三十 时逐级退让。
fn lunar_to_solar(lunar_year: u16, month: u8, leap: bool, day: u8) -> Option<NaiveDate> {
    use chinese_lunisolar_calendar::LunisolarDate;
    let attempts: [(bool, u8); 4] = [
        (leap, day),
        (leap, day.saturating_sub(1)),
        (false, day),
        (false, day.saturating_sub(1)),
    ];
    for (leap_try, day_try) in attempts {
        if day_try == 0 {
            continue;
        }
        if let Ok(d) = LunisolarDate::from_ymd(lunar_year, month, leap_try, day_try) {
            return Some(d.to_solar_date().to_naive_date());
        }
    }
    None
}

impl Anniversary {
    /// 从 `today`（含）往后最近的一次发生日
    pub fn next_from(&self, today: NaiveDate) -> Option<NaiveDate> {
        if self.calendar == "lunar" {
            let y = today.year();
            let mut best: Option<NaiveDate> = None;
            // 农历年的西历跨度会跨年（腊月落在次年 1 月），所以前后各试一年
            for ly in (y - 1)..=(y + 1) {
                if ly < 0 {
                    continue;
                }
                if let Some(d) = lunar_to_solar(ly as u16, self.month, self.leap, self.day) {
                    if d >= today {
                        best = Some(match best {
                            Some(b) => b.min(d),
                            None => d,
                        });
                    }
                }
            }
            return best;
        }
        // 公历（2-29 在平年退到 2-28）
        for y in today.year()..=(today.year() + 8) {
            let candidate = NaiveDate::from_ymd_opt(y, self.month as u32, self.day as u32).or_else(|| {
                if self.month == 2 && self.day == 29 {
                    NaiveDate::from_ymd_opt(y, 2, 28)
                } else {
                    None
                }
            });
            if let Some(d) = candidate {
                if d >= today {
                    return Some(d);
                }
            }
        }
        None
    }

    pub fn date_text(&self) -> String {
        if self.calendar == "lunar" {
            format!(
                "农历{}{}月{}",
                if self.leap { "闰" } else { "" },
                lunar_month_text(self.month),
                lunar_day_text(self.day)
            )
        } else {
            format!("{}月{}日", self.month, self.day)
        }
    }
}

pub fn lunar_month_text(month: u8) -> &'static str {
    const MONTHS: [&str; 12] = [
        "正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊",
    ];
    MONTHS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("?")
}

pub fn lunar_day_text(day: u8) -> &'static str {
    const DAYS: [&str; 30] = [
        "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一",
        "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十", "廿一", "廿二",
        "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
    ];
    DAYS.get(day.saturating_sub(1) as usize).copied().unwrap_or("?")
}

/// 到期描述：逾期N天 / 今天 / 明天 / 后天 / 周X
pub fn due_text(due: NaiveDate, today: NaiveDate) -> String {
    let days = (due - today).num_days();
    match days {
        d if d < 0 => format!("逾期{}天", -d),
        0 => "今天".to_string(),
        1 => "明天".to_string(),
        2 => "后天".to_string(),
        _ => WEEKDAYS[due.weekday().num_days_from_monday() as usize].to_string(),
    }
}

/// 公历 → 农历文本（"十月二十"，闰月带前缀）
pub fn lunar_text(date: NaiveDate) -> Option<String> {
    use chinese_lunisolar_calendar::LunisolarDate;
    let d = LunisolarDate::from_date(date).ok()?;
    let raw_month = d.to_lunar_month().to_u8_raw();
    let (month, leap) = if raw_month >= 101 {
        (raw_month - 100, true)
    } else {
        (raw_month, false)
    };
    let day = d.to_lunar_day().to_u8();
    Some(format!(
        "{}{}月{}",
        if leap { "闰" } else { "" },
        lunar_month_text(month),
        lunar_day_text(day)
    ))
}
