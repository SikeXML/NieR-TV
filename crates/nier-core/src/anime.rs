//! Bottom Home row: "Anime Airing Now" from AniList, mapped to IMDb/Kitsu IDs via arm.haglund.dev,
//! including exact local-timezone episode drop weekday, cached 6 hours on disk.

use crate::cache::DiskCache;
use crate::http::post_json;
use crate::models::MediaItem;
use serde_json::{json, Value};
use std::collections::HashMap;

const ANILIST_URL: &str = "https://graphql.anilist.co";
const ARM_URL: &str = "https://arm.haglund.dev/api/v2/ids";
const CACHE_KEY: &str = "anime_airing_now_v1";
const CACHE_TTL_SECS: u64 = 6 * 3600;

/// Converts a Unix timestamp (UTC) to the device's local weekday name ("Mondays" / short "Mon").
pub fn local_weekday_from_epoch(epoch_secs: i64) -> (&'static str, &'static str) {
    if epoch_secs <= 0 {
        return ("", "");
    }
    #[cfg(unix)]
    let wday: i32 = unsafe {
        let t = epoch_secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&t, &mut tm).is_null() {
            tm.tm_wday as i32
        } else {
            ((epoch_secs.div_euclid(86_400) + 4).rem_euclid(7)) as i32
        }
    };
    #[cfg(windows)]
    let wday: i32 = {
        #[repr(C)]
        struct WinTm {
            tm_sec: i32,
            tm_min: i32,
            tm_hour: i32,
            tm_mday: i32,
            tm_mon: i32,
            tm_year: i32,
            tm_wday: i32,
            tm_yday: i32,
            tm_isdst: i32,
        }
        extern "C" {
            fn _localtime64_s(tm: *mut WinTm, time: *const i64) -> i32;
        }
        unsafe {
            let mut tm: WinTm = std::mem::zeroed();
            if _localtime64_s(&mut tm, &epoch_secs) == 0 {
                tm.tm_wday
            } else {
                ((epoch_secs.div_euclid(86_400) + 4).rem_euclid(7)) as i32
            }
        }
    };
    #[cfg(not(any(unix, windows)))]
    let wday: i32 = ((epoch_secs.div_euclid(86_400) + 4).rem_euclid(7)) as i32;

    match wday {
        0 => ("Sundays", "Sun"),
        1 => ("Mondays", "Mon"),
        2 => ("Tuesdays", "Tue"),
        3 => ("Wednesdays", "Wed"),
        4 => ("Thursdays", "Thu"),
        5 => ("Fridays", "Fri"),
        6 => ("Saturdays", "Sat"),
        _ => ("", ""),
    }
}

pub fn load_cached_airing(cache: &DiskCache) -> Option<Vec<MediaItem>> {
    let raw = cache.get_json_stale(CACHE_KEY)?;
    serde_json::from_str(&raw).ok()
}

pub fn fetch_airing_now(cache: &DiskCache) -> Result<Vec<MediaItem>, String> {
    if let Some(raw) = cache.get_json(CACHE_KEY, CACHE_TTL_SECS) {
        if let Ok(items) = serde_json::from_str::<Vec<MediaItem>>(&raw) {
            if !items.is_empty() {
                return Ok(items);
            }
        }
    }

    let query = r#"query {
      Page(page: 1, perPage: 24) {
        media(type: ANIME, status: RELEASING, sort: POPULARITY_DESC, isAdult: false) {
          id
          title { english romaji }
          coverImage { large }
          bannerImage
          description(asHtml: false)
          averageScore
          seasonYear
          duration
          nextAiringEpisode { airingAt episode }
        }
      }
    }"#;

    let resp = post_json(ANILIST_URL, &json!({ "query": query }))?;
    let media = resp
        .pointer("/data/Page/media")
        .and_then(Value::as_array)
        .ok_or_else(|| "AniList empty response".to_string())?;

    // Bulk resolve AniList -> IMDb / Kitsu IDs via arm.haglund.dev
    let mut id_map: HashMap<i64, String> = HashMap::new();
    let arm_req: Vec<Value> = media
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_i64))
        .map(|id| json!({ "source": "anilist", "id": id }))
        .collect();
    if !arm_req.is_empty() {
        if let Ok(arm_resp) = post_json(ARM_URL, &Value::Array(arm_req)) {
            if let Some(arr) = arm_resp.as_array() {
                for entry in arr {
                    let Some(aid) = entry.get("anilist").and_then(Value::as_i64) else {
                        continue;
                    };
                    if let Some(imdb) = entry.get("imdb").and_then(Value::as_str) {
                        if imdb.starts_with("tt") {
                            id_map.insert(aid, imdb.to_string());
                            continue;
                        }
                    }
                    if let Some(kitsu) = entry.get("kitsu").and_then(Value::as_i64) {
                        id_map.insert(aid, format!("kitsu:{kitsu}"));
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    for m in media {
        let Some(aid) = m.get("id").and_then(Value::as_i64) else {
            continue;
        };
        let Some(stremio_id) = id_map.get(&aid).cloned() else {
            continue;
        };
        let name = m
            .pointer("/title/english")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| m.pointer("/title/romaji").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let poster = m
            .pointer("/coverImage/large")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let background = m
            .get("bannerImage")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let description = strip_html(m.get("description").and_then(Value::as_str).unwrap_or(""));
        let imdb_rating = m
            .get("averageScore")
            .and_then(Value::as_f64)
            .map(|s| format!("{:.1}", s / 10.0))
            .unwrap_or_default();
        let year = m
            .get("seasonYear")
            .and_then(Value::as_i64)
            .map(|y| y.to_string())
            .unwrap_or_default();
        let runtime = m
            .get("duration")
            .and_then(Value::as_i64)
            .map(|d| format!("{d}m"))
            .unwrap_or_default();
        let airing_at = m
            .pointer("/nextAiringEpisode/airingAt")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let (day_long, _) = local_weekday_from_epoch(airing_at);

        out.push(MediaItem {
            id: stremio_id,
            media_type: "series".into(),
            name,
            poster,
            background,
            logo: String::new(),
            description,
            imdb_rating,
            year,
            runtime,
            drop_day: day_long.to_string(),
            ongoing: true,
        });
    }

    if !out.is_empty() {
        if let Ok(json_str) = serde_json::to_string(&out) {
            cache.put_json(CACHE_KEY, &json_str);
        }
    }
    Ok(out)
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            '\n' | '\r' => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_strip_and_weekday() {
        assert_eq!(strip_html("<i>Hello</i><br>World"), "HelloWorld");
        let (long, short) = local_weekday_from_epoch(1_764_585_600); // valid epoch
        assert!(!long.is_empty() && !short.is_empty());
    }
}
