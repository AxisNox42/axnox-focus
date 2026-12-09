//! 공휴일. 앱에 내장된 국가별 데이터(tools/gen-holidays.mjs 로 생성)를 쓰므로 인터넷이 필요 없다.
//! 갑자기 정해지는 임시공휴일은 사용자가 직접 추가한다.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Raw {
    first: i32,
    last: i32,
    countries: HashMap<String, Vec<(String, String)>>,
}

#[allow(dead_code)]
pub struct Data {
    pub first: i32,
    pub last: i32,
    map: HashMap<String, Vec<(NaiveDate, String)>>,
}

pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        let raw: Raw = serde_json::from_str(include_str!("../data/holidays.json")).expect("holidays.json");
        let map = raw
            .countries
            .into_iter()
            .map(|(c, rows)| {
                let v = rows
                    .into_iter()
                    .filter_map(|(d, n)| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok().map(|d| (d, n)))
                    .collect();
                (c, v)
            })
            .collect();
        Data { first: raw.first, last: raw.last, map }
    })
}

pub fn countries() -> Vec<String> {
    let mut v: Vec<String> = data().map.keys().cloned().collect();
    v.sort();
    v
}

pub fn of_country(code: &str) -> &'static [(NaiveDate, String)] {
    data().map.get(code).map(|v| v.as_slice()).unwrap_or(&[])
}

/// macOS 지역 설정(AppleLocale, 예: ko_KR)에서 나라 코드를 가져온다.
#[cfg(target_os = "macos")]
pub fn system_country() -> String {
    let out = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLocale"]).output();
    let name = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let code = name.split('@').next().unwrap_or("").rsplit(['_', '-']).next().unwrap_or("").to_uppercase();
    if code.len() == 2 && data().map.contains_key(&code) {
        code
    } else {
        "KR".into()
    }
}

/// 윈도우 지역 설정에서 나라 코드를 가져온다 (예: ko-KR → KR).
#[cfg(windows)]
pub fn system_country() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: 버퍼 길이만큼만 쓰고, 반환값은 널 문자를 포함한 길이이다.
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    let name = String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)]);
    let code = name.rsplit('-').next().unwrap_or("").to_uppercase();
    if code.len() == 2 && data().map.contains_key(&code) {
        code
    } else {
        "KR".into()
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct HolidayCfg {
    /// 공휴일을 주말처럼 취급
    pub enabled: bool,
    pub country: String,
    /// 직접 추가한 날짜 (YYYY-MM-DD), 임시공휴일 등
    pub custom: Vec<String>,
}

impl Default for HolidayCfg {
    fn default() -> Self {
        Self { enabled: true, country: system_country(), custom: Vec::new() }
    }
}

impl HolidayCfg {
    /// 시간표 판정에 쓸 날짜 집합. 꺼져 있으면 비어 있다.
    pub fn set(&self) -> HashSet<NaiveDate> {
        if !self.enabled {
            return HashSet::new();
        }
        let mut s: HashSet<NaiveDate> = of_country(&self.country).iter().map(|(d, _)| *d).collect();
        s.extend(self.custom.iter().filter_map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()));
        s
    }

    /// 그날이 공휴일이면 이름.
    pub fn name_on(&self, day: NaiveDate) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if let Some((_, n)) = of_country(&self.country).iter().find(|(d, _)| *d == day) {
            return Some(n.clone());
        }
        self.custom
            .iter()
            .any(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok() == Some(day))
            .then(|| "직접 추가한 공휴일".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn korea_data_is_embedded() {
        let cfg = HolidayCfg { enabled: true, country: "KR".into(), custom: vec!["2026-11-13".into()] };
        let s = cfg.set();
        assert!(s.contains(&d(2026, 2, 16)), "설날 연휴 첫날");
        assert!(s.contains(&d(2026, 8, 17)), "광복절 대체공휴일");
        assert!(s.contains(&d(2025, 1, 27)), "임시공휴일");
        assert!(s.contains(&d(2026, 11, 13)), "직접 추가");
        assert!(!s.contains(&d(2026, 2, 19)));
        assert_eq!(cfg.name_on(d(2026, 3, 2)).as_deref(), Some("3·1절 (대체공휴일)"));
    }

    #[test]
    fn disabled_is_empty() {
        let cfg = HolidayCfg { enabled: false, country: "KR".into(), custom: vec![] };
        assert!(cfg.set().is_empty());
        assert!(cfg.name_on(d(2026, 3, 2)).is_none());
    }

    #[test]
    fn many_countries() {
        assert!(countries().len() > 100);
        assert!(countries().contains(&"US".to_string()));
    }
}
