//! 막아낸 기록. 이벤트 목록만 저장하고 집계는 읽을 때 계산한다.
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const KEEP_DAYS: i64 = 90;

#[derive(Serialize, Deserialize, Clone)]
pub struct Event {
    pub ts: i64,
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Stats {
    pub events: Vec<Event>,
}

fn date_of(ts: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&Local).date_naive())
}

impl Stats {
    pub fn record(&mut self, id: &str, name: &str) {
        let now = Local::now();
        self.events.push(Event { ts: now.timestamp(), id: id.into(), name: name.into() });
        let cutoff = (now - Duration::days(KEEP_DAYS)).timestamp();
        self.events.retain(|e| e.ts >= cutoff);
    }

    pub fn count_on(&self, day: NaiveDate) -> u32 {
        self.events.iter().filter(|e| date_of(e.ts) == Some(day)).count() as u32
    }

    /// 월~일 순서의 이번 주 횟수.
    pub fn week(&self, today: NaiveDate) -> [u32; 7] {
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let mut out = [0u32; 7];
        for e in &self.events {
            if let Some(d) = date_of(e.ts) {
                let off = (d - monday).num_days();
                if (0..7).contains(&off) {
                    out[off as usize] += 1;
                }
            }
        }
        out
    }

    pub fn totals_by_id(&self) -> HashMap<String, u32> {
        let mut m = HashMap::new();
        for e in &self.events {
            *m.entry(e.id.clone()).or_insert(0) += 1;
        }
        m
    }

    /// 최근 7일 프로그램별 횟수, 많은 순.
    pub fn top_week(&self, n: usize) -> Vec<(String, u32)> {
        let cutoff = (Local::now() - Duration::days(7)).timestamp();
        let mut m: HashMap<&str, u32> = HashMap::new();
        for e in self.events.iter().filter(|e| e.ts >= cutoff) {
            *m.entry(e.name.as_str()).or_insert(0) += 1;
        }
        let mut v: Vec<_> = m.into_iter().map(|(k, c)| (k.to_string(), c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }

    pub fn recent(&self, n: usize) -> Vec<&Event> {
        self.events.iter().rev().take(n).collect()
    }
}
