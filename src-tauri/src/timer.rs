//! 시간표 판정. 자정 넘김과 겹치는/이어지는 구간 병합을 처리한다.
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// 주말로 취급할 공휴일 날짜들.
pub type Holidays = HashSet<NaiveDate>;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// 0 = 월 … 6 = 일 (시작 시각이 속한 요일 기준)
    pub days: Vec<u8>,
    /// 하루 0시부터의 분 (0..1440)
    pub start: u16,
    pub end: u16,
    pub enabled: bool,
    /// 묶음 이름. 비어 있으면 묶음 없음. 같은 이름끼리 한 번에 켜고 끈다.
    #[serde(default)]
    pub group: String,
}

pub type Span = (NaiveDateTime, NaiveDateTime);

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub blocking: bool,
    pub started_at: Option<NaiveDateTime>,
    pub ends_at: Option<NaiveDateTime>,
    pub next_start: Option<NaiveDateTime>,
}

fn at(date: NaiveDate, minutes: u16) -> NaiveDateTime {
    let m = minutes.min(1439) as u32;
    date.and_time(NaiveTime::from_hms_opt(m / 60, m % 60, 0).unwrap())
}

/// now 기준 어제부터 7일 뒤까지의 모든 차단 구간.
pub fn spans(schedules: &[Schedule], now: NaiveDateTime, holidays: &Holidays) -> Vec<Span> {
    let mut out = Vec::new();
    for s in schedules.iter().filter(|s| s.enabled) {
        let dur = (s.end.min(1439) + 1440 - s.start.min(1439)) % 1440;
        if dur == 0 {
            continue;
        }
        for off in -1..=7 {
            let date = now.date() + Duration::days(off);
            let wd = date.weekday().num_days_from_monday() as u8;
            // 평일에 낀 공휴일은 주말로 본다: 평일용 시간대는 건너뛰고 토/일이 들어 있는 시간대를 적용.
            let applies = if wd < 5 && holidays.contains(&date) {
                s.days.contains(&5) || s.days.contains(&6)
            } else {
                s.days.contains(&wd)
            };
            if applies {
                let st = at(date, s.start);
                out.push((st, st + Duration::minutes(dur as i64)));
            }
        }
    }
    out
}

pub fn status(schedules: &[Schedule], now: NaiveDateTime, holidays: &Holidays) -> Status {
    let spans = spans(schedules, now, holidays);
    let active: Vec<&Span> = spans.iter().filter(|(s, e)| *s <= now && now < *e).collect();
    if active.is_empty() {
        return Status {
            next_start: spans.iter().map(|s| s.0).filter(|s| *s > now).min(),
            ..Default::default()
        };
    }
    let mut start = active.iter().map(|s| s.0).min().unwrap();
    let mut end = active.iter().map(|s| s.1).max().unwrap();
    // 맞닿거나 겹치는 구간은 하나의 차단으로 합친다.
    loop {
        let mut changed = false;
        for (s, e) in &spans {
            if *s <= end && *e > end {
                end = *e;
                changed = true;
            }
            if *e >= start && *s < start {
                start = *s;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Status {
        blocking: true,
        started_at: Some(start),
        ends_at: Some(end),
        next_start: spans.iter().map(|s| s.0).filter(|s| *s > end).min(),
    }
}

/// 오늘 하루 중 차단 예정인 총 분.
pub fn blocked_minutes_today(schedules: &[Schedule], now: NaiveDateTime, holidays: &Holidays) -> u32 {
    let day0 = now.date().and_hms_opt(0, 0, 0).unwrap();
    let day1 = day0 + Duration::days(1);
    let mut bits = [false; 1440];
    for (s, e) in spans(schedules, now, holidays) {
        let (s, e) = (s.max(day0), e.min(day1));
        if s >= e {
            continue;
        }
        for m in (s - day0).num_minutes()..(e - day0).num_minutes() {
            bits[m as usize] = true;
        }
    }
    bits.iter().filter(|b| **b).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(days: &[u8], start: u16, end: u16) -> Schedule {
        Schedule { id: "t".into(), name: "t".into(), days: days.to_vec(), start, end, enabled: true, group: String::new() }
    }
    fn dt(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }

    fn none() -> Holidays {
        Holidays::new()
    }

    #[test]
    fn weekday_holiday_acts_like_weekend() {
        let weekday = [sc(&[0, 1, 2, 3, 4], 9 * 60, 12 * 60)];
        let weekend = [sc(&[5, 6], 10 * 60, 13 * 60)];
        let hol: Holidays = [NaiveDate::from_ymd_opt(2026, 11, 3).unwrap()].into(); // 화요일이 공휴일
        let at = dt(2026, 11, 3, 10, 30);
        assert!(status(&weekday, at, &none()).blocking);
        assert!(!status(&weekday, at, &hol).blocking, "평일 시간대는 공휴일에 쉰다");
        assert!(!status(&weekend, at, &none()).blocking);
        assert!(status(&weekend, at, &hol).blocking, "주말 시간대가 공휴일에 적용된다");
        // 공휴일이 아닌 다른 평일은 그대로
        assert!(status(&weekday, dt(2026, 11, 4, 10, 30), &hol).blocking);
    }

    // 2026-11-02 는 월요일
    #[test]
    fn same_day_window() {
        let s = [sc(&[0], 19 * 60, 23 * 60)];
        assert!(status(&s, dt(2026, 11, 2, 20, 0), &none()).blocking);
        assert!(!status(&s, dt(2026, 11, 2, 23, 0), &none()).blocking);
        assert!(!status(&s, dt(2026, 11, 3, 20, 0), &none()).blocking);
        assert_eq!(status(&s, dt(2026, 11, 2, 12, 0), &none()).next_start, Some(dt(2026, 11, 2, 19, 0)));
    }

    #[test]
    fn crosses_midnight() {
        let s = [sc(&[0], 22 * 60, 2 * 60)]; // 월요일 22:00 ~ 화요일 02:00
        assert!(status(&s, dt(2026, 11, 2, 23, 30), &none()).blocking);
        let st = status(&s, dt(2026, 11, 3, 1, 0), &none());
        assert!(st.blocking);
        assert_eq!(st.ends_at, Some(dt(2026, 11, 3, 2, 0)));
        assert_eq!(st.started_at, Some(dt(2026, 11, 2, 22, 0)));
        assert!(!status(&s, dt(2026, 11, 3, 2, 0), &none()).blocking);
        assert!(!status(&s, dt(2026, 11, 3, 23, 0), &none()).blocking); // 화요일은 꺼짐
    }

    #[test]
    fn adjacent_spans_merge() {
        let s = [sc(&[0], 19 * 60, 21 * 60), sc(&[0], 21 * 60, 23 * 60)];
        let st = status(&s, dt(2026, 11, 2, 20, 0), &none());
        assert_eq!(st.ends_at, Some(dt(2026, 11, 2, 23, 0)));
        assert_eq!(st.started_at, Some(dt(2026, 11, 2, 19, 0)));
    }

    #[test]
    fn disabled_and_empty() {
        let mut a = sc(&[0], 0, 600);
        a.enabled = false;
        assert!(!status(&[a], dt(2026, 11, 2, 5, 0), &none()).blocking);
        assert!(!status(&[sc(&[0], 600, 600)], dt(2026, 11, 2, 10, 0), &none()).blocking);
    }

    #[test]
    fn minutes_today() {
        let s = [sc(&[0], 19 * 60, 23 * 60), sc(&[6], 22 * 60, 2 * 60)];
        // 월요일: 19~23 = 240분 + 일요일 22시에 시작해 월요일 02:00 까지 = 120분
        assert_eq!(blocked_minutes_today(&s, dt(2026, 11, 2, 12, 0), &none()), 360);
    }
}
