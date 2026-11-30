//! Intro / Recap / Credits skip segments (IntroDB + TheIntroDB v2 + AniSkip via ARM v2).
//! Queries all applicable providers in parallel, merges per segment kind, never poisons cache on
//! empty/failed responses, and supports both IMDb (`tt*`) and Kitsu (`kitsu:*`) IDs.

use crate::cache::DiskCache;
use crate::http::{get_text, url_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::thread;

const INTRODB_URL: &str = "https://api.introdb.app/segments";
const THEINTRODB_V2_URL: &str = "https://api.theintrodb.org/v2/media";
const ARM_IDS_URL: &str = "https://arm.haglund.dev/api/v2/ids";
const ARM_IMDB_URL: &str = "https://arm.haglund.dev/api/v2/imdb";
const ANISKIP_URL: &str = "https://api.aniskip.com/v2/skip-times";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipKind {
    Recap,
    Intro,
    Credits,
}

impl SkipKind {
    pub fn label(self) -> &'static str {
        match self {
            SkipKind::Recap => "Skip Recap",
            SkipKind::Intro => "Skip Intro",
            SkipKind::Credits => "Skip Credits",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkipSegment {
    pub kind: SkipKind,
    pub label: String,
    pub start_s: f64,
    /// `None` means the segment extends to the end of the episode (common for credits).
    #[serde(default)]
    pub end_s: Option<f64>,
}

impl SkipSegment {
    pub fn is_active_at(&self, pos_s: f64, duration_s: f64) -> bool {
        if pos_s < self.start_s {
            return false;
        }
        match self.end_s {
            Some(end) => pos_s < end - 2.0,
            None => duration_s <= 0.0 || pos_s < duration_s - 3.0,
        }
    }

    pub fn is_passed_at(&self, pos_s: f64, duration_s: f64) -> bool {
        match self.end_s {
            Some(end) => pos_s >= end - 1.0,
            None => duration_s > 0.0 && pos_s >= duration_s - 1.5,
        }
    }
}

/// Extract canonical `(media_id, season, episode)` from a Stremio `video_id` such as
/// `"tt0903747:1:2"` or `"kitsu:7442:3"`, falling back to the caller-supplied values.
pub fn parse_video_coords(
    video_id: &str,
    fallback_media_id: &str,
    fallback_season: i32,
    fallback_episode: i32,
) -> (String, i32, i32) {
    let vid = video_id.trim();
    if let Some(rest) = vid.strip_prefix("kitsu:") {
        let mut parts = rest.split(':');
        if let Some(id_num) = parts.next().filter(|s| !s.is_empty()) {
            let ep = parts
                .next()
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(fallback_episode);
            let season = if ep > 0 { fallback_season.max(1) } else { fallback_season };
            return (format!("kitsu:{id_num}"), season, ep);
        }
    } else if vid.starts_with("tt") {
        let parts: Vec<&str> = vid.split(':').collect();
        if parts.len() >= 3 {
            let s = parts[1].parse::<i32>().unwrap_or(fallback_season);
            let e = parts[2].parse::<i32>().unwrap_or(fallback_episode);
            return (parts[0].to_string(), s, e);
        } else if !parts[0].is_empty() {
            return (parts[0].to_string(), fallback_season, fallback_episode);
        }
    }
    (fallback_media_id.to_string(), fallback_season, fallback_episode)
}

pub fn fetch_skip_segments(
    cache: &DiskCache,
    media_id: &str,
    season: i32,
    episode: i32,
) -> Vec<SkipSegment> {
    let mid = media_id.trim();
    if mid.is_empty() || (!mid.starts_with("tt") && !mid.starts_with("kitsu:")) {
        return Vec::new();
    }

    let key = format!("skip_v2:{mid}:{season}:{episode}");
    if let Some(raw) = cache.get_json(&key, 7 * 86_400) {
        if let Ok(segs) = serde_json::from_str::<Vec<SkipSegment>>(&raw) {
            if !segs.is_empty() {
                return segs;
            }
        }
    }

    let out = if let Some(kitsu_num) = mid.strip_prefix("kitsu:") {
        if episode <= 0 {
            Vec::new()
        } else {
            fetch_kitsu_skips(kitsu_num, episode)
        }
    } else if season > 0 && episode > 0 {
        fetch_imdb_episode_skips(mid, season, episode)
    } else {
        // Movie credits/outro (when present in TheIntroDB v2)
        fetch_theintrodb_v2(mid, 0, 0)
    };

    // Never poison the 7-day disk cache with empty results (handles transient timeouts & new submissions).
    if !out.is_empty() {
        if let Ok(s) = serde_json::to_string(&out) {
            cache.put_json(&key, &s);
        }
    }
    out
}

fn fetch_kitsu_skips(kitsu_num: &str, episode: i32) -> Vec<SkipSegment> {
    let url = format!("{ARM_IDS_URL}?source=kitsu&id={}", url_encode(kitsu_num));
    let (mal_id, imdb_id, mapped_season) = match get_text(&url)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        Some(v) => {
            let mal = v.get("myanimelist").and_then(Value::as_i64);
            let imdb = v
                .get("imdb")
                .and_then(Value::as_str)
                .filter(|s| s.starts_with("tt"))
                .map(String::from);
            let season = v
                .get("thetvdb-season")
                .or_else(|| v.get("themoviedb-season"))
                .and_then(Value::as_i64)
                .map(|n| n as i32)
                .filter(|&n| n > 0)
                .unwrap_or(1);
            (mal, imdb, season)
        }
        None => (None, None, 1),
    };

    let h_aniskip = mal_id.map(|mal| thread::spawn(move || fetch_aniskip(mal, episode)));
    let h_introdb = imdb_id.clone().map(|im| {
        thread::spawn(move || fetch_introdb(&im, mapped_season, episode))
    });
    let h_tidb = imdb_id.map(|im| {
        thread::spawn(move || fetch_theintrodb_v2(&im, mapped_season, episode))
    });

    let ani = h_aniskip.and_then(|h| h.join().ok()).unwrap_or_default();
    let idb = h_introdb.and_then(|h| h.join().ok()).unwrap_or_default();
    let tidb = h_tidb.and_then(|h| h.join().ok()).unwrap_or_default();

    merge_segments(&[ani, idb, tidb])
}

fn fetch_imdb_episode_skips(imdb_id: &str, season: i32, episode: i32) -> Vec<SkipSegment> {
    let im1 = imdb_id.to_string();
    let im2 = imdb_id.to_string();
    let im3 = imdb_id.to_string();

    let h_idb = thread::spawn(move || fetch_introdb(&im1, season, episode));
    let h_tidb = thread::spawn(move || fetch_theintrodb_v2(&im2, season, episode));
    let h_ani = thread::spawn(move || {
        resolve_imdb_mal(&im3, season)
            .map(|mal| fetch_aniskip(mal, episode))
            .unwrap_or_default()
    });

    let idb = h_idb.join().unwrap_or_default();
    let tidb = h_tidb.join().unwrap_or_default();
    let ani = h_ani.join().unwrap_or_default();

    merge_segments(&[idb, tidb, ani])
}

fn merge_segments(sources: &[Vec<SkipSegment>]) -> Vec<SkipSegment> {
    let mut recap: Option<SkipSegment> = None;
    let mut intro: Option<SkipSegment> = None;
    let mut credits: Option<SkipSegment> = None;

    for src in sources {
        for seg in src {
            let slot = match seg.kind {
                SkipKind::Recap => &mut recap,
                SkipKind::Intro => &mut intro,
                SkipKind::Credits => &mut credits,
            };
            match slot {
                None => *slot = Some(seg.clone()),
                // Prefer an explicit end timestamp if an earlier source only had `end_s: None`.
                Some(existing)
                    if existing.end_s.is_none()
                        && seg.end_s.is_some()
                        && (existing.start_s - seg.start_s).abs() <= 20.0 =>
                {
                    *slot = Some(seg.clone());
                }
                _ => {}
            }
        }
    }

    let mut out = Vec::new();
    for seg in [recap, intro, credits].into_iter().flatten() {
        out.push(seg);
    }
    out.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    out
}

fn fetch_introdb(imdb_id: &str, season: i32, episode: i32) -> Vec<SkipSegment> {
    let url = format!(
        "{INTRODB_URL}?imdb_id={}&season={season}&episode={episode}",
        url_encode(imdb_id)
    );
    let Ok(raw) = get_text(&url) else {
        return Vec::new();
    };
    parse_introdb_json(&raw)
}

fn parse_introdb_json(raw: &str) -> Vec<SkipSegment> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (field, kind) in [
        ("recap", SkipKind::Recap),
        ("intro", SkipKind::Intro),
        ("outro", SkipKind::Credits),
    ] {
        let Some(obj) = v.get(field).filter(|x| x.is_object()) else {
            continue;
        };
        let start_opt = obj
            .get("start_sec")
            .and_then(Value::as_f64)
            .or_else(|| obj.get("start_ms").and_then(Value::as_f64).map(|ms| ms / 1000.0));
        let end_opt = obj
            .get("end_sec")
            .and_then(Value::as_f64)
            .or_else(|| obj.get("end_ms").and_then(Value::as_f64).map(|ms| ms / 1000.0));

        let start_s = start_opt.unwrap_or(0.0).max(0.0);
        if let Some(end_s) = end_opt {
            if end_s > start_s + 3.0 {
                out.push(SkipSegment {
                    kind,
                    label: kind.label().into(),
                    start_s,
                    end_s: Some(end_s),
                });
            }
        } else if kind == SkipKind::Credits && start_opt.is_some() && start_s >= 30.0 {
            out.push(SkipSegment {
                kind,
                label: kind.label().into(),
                start_s,
                end_s: None,
            });
        }
    }
    out
}

fn fetch_theintrodb_v2(imdb_id: &str, season: i32, episode: i32) -> Vec<SkipSegment> {
    let url = if season > 0 && episode > 0 {
        format!(
            "{THEINTRODB_V2_URL}?imdb_id={}&season={season}&episode={episode}",
            url_encode(imdb_id)
        )
    } else {
        format!("{THEINTRODB_V2_URL}?imdb_id={}", url_encode(imdb_id))
    };
    let Ok(raw) = get_text(&url) else {
        return Vec::new();
    };
    parse_theintrodb_v2_json(&raw)
}

fn parse_theintrodb_v2_json(raw: &str) -> Vec<SkipSegment> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (field, kind) in [
        ("recap", SkipKind::Recap),
        ("intro", SkipKind::Intro),
        ("credits", SkipKind::Credits),
    ] {
        let Some(arr) = v.get(field).and_then(Value::as_array) else {
            continue;
        };
        for obj in arr {
            let start_opt = obj
                .get("start_ms")
                .and_then(Value::as_f64)
                .map(|ms| ms / 1000.0);
            let end_opt = obj
                .get("end_ms")
                .and_then(Value::as_f64)
                .map(|ms| ms / 1000.0);
            // TheIntroDB v2 uses `start_ms: null` to mean "from 0:00" and `end_ms: null` for "to end".
            let start_s = start_opt.unwrap_or(0.0).max(0.0);
            if let Some(end_s) = end_opt {
                if end_s > start_s + 3.0 {
                    out.push(SkipSegment {
                        kind,
                        label: kind.label().into(),
                        start_s,
                        end_s: Some(end_s),
                    });
                    break;
                }
            } else if kind == SkipKind::Credits && start_opt.is_some() && start_s >= 30.0 {
                out.push(SkipSegment {
                    kind,
                    label: kind.label().into(),
                    start_s,
                    end_s: None,
                });
                break;
            }
        }
    }
    out
}

fn resolve_imdb_mal(imdb_id: &str, season: i32) -> Option<i64> {
    let url = format!("{ARM_IMDB_URL}?id={}", url_encode(imdb_id));
    let raw = get_text(&url).ok()?;
    let arr = serde_json::from_str::<Value>(&raw).ok()?.as_array()?.clone();
    let season_i64 = season as i64;
    // Exact season match first (TV entries preferred over OVAs/specials)
    for entry in &arr {
        let media = entry.get("media").and_then(Value::as_str).unwrap_or("");
        let tvdb_s = entry.get("thetvdb-season").and_then(Value::as_i64);
        let tmdb_s = entry.get("themoviedb-season").and_then(Value::as_i64);
        if (tvdb_s == Some(season_i64) || tmdb_s == Some(season_i64))
            && matches!(media, "TV" | "ONA" | "")
        {
            if let Some(mal) = entry.get("myanimelist").and_then(Value::as_i64) {
                return Some(mal);
            }
        }
    }
    // Fallback for season 1: first TV entry with a MAL ID
    if season == 1 {
        for entry in &arr {
            let media = entry.get("media").and_then(Value::as_str).unwrap_or("");
            if matches!(media, "TV" | "ONA" | "") {
                if let Some(mal) = entry.get("myanimelist").and_then(Value::as_i64) {
                    return Some(mal);
                }
            }
        }
    }
    None
}

fn fetch_aniskip(mal_id: i64, episode: i32) -> Vec<SkipSegment> {
    if mal_id <= 0 || episode <= 0 {
        return Vec::new();
    }
    let url = format!(
        "{ANISKIP_URL}/{mal_id}/{episode}?types[]=op&types[]=ed&types[]=recap&types[]=mixed-op&types[]=mixed-ed&episodeLength=0"
    );
    let Ok(raw) = get_text(&url) else {
        return Vec::new();
    };
    parse_aniskip_json(&raw)
}

fn parse_aniskip_json(raw: &str) -> Vec<SkipSegment> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    if !v.get("found").and_then(Value::as_bool).unwrap_or(false) {
        return Vec::new();
    }
    let Some(results) = v.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut recap: Option<SkipSegment> = None;
    let mut op: Option<SkipSegment> = None;
    let mut mixed_op: Option<SkipSegment> = None;
    let mut ed: Option<SkipSegment> = None;
    let mut mixed_ed: Option<SkipSegment> = None;

    for r in results {
        let stype = r.get("skipType").and_then(Value::as_str).unwrap_or("");
        let start = r
            .pointer("/interval/startTime")
            .and_then(Value::as_f64)
            .unwrap_or(-1.0);
        let end = r
            .pointer("/interval/endTime")
            .and_then(Value::as_f64)
            .unwrap_or(-1.0);
        if start < 0.0 || end <= start + 3.0 {
            continue;
        }
        let make = |kind: SkipKind| SkipSegment {
            kind,
            label: kind.label().into(),
            start_s: start,
            end_s: Some(end),
        };
        match stype {
            "recap" => {
                recap.get_or_insert_with(|| make(SkipKind::Recap));
            }
            "op" => {
                op.get_or_insert_with(|| make(SkipKind::Intro));
            }
            "mixed-op" => {
                mixed_op.get_or_insert_with(|| make(SkipKind::Intro));
            }
            "ed" => {
                ed.get_or_insert_with(|| make(SkipKind::Credits));
            }
            "mixed-ed" => {
                mixed_ed.get_or_insert_with(|| make(SkipKind::Credits));
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for seg in [recap, op.or(mixed_op), ed.or(mixed_ed)].into_iter().flatten() {
        out.push(seg);
    }
    out.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_video_coords_for_imdb_kitsu_and_movies() {
        assert_eq!(
            parse_video_coords("tt0903747:1:2", "", 0, 0),
            ("tt0903747".into(), 1, 2)
        );
        assert_eq!(
            parse_video_coords("kitsu:7442:3", "", 0, 0),
            ("kitsu:7442".into(), 1, 3)
        );
        assert_eq!(
            parse_video_coords("tt1160419", "tt1160419", 0, 0),
            ("tt1160419".into(), 0, 0)
        );
    }

    #[test]
    fn merges_introdb_and_theintrodb_with_null_bounds() {
        let idb = parse_introdb_json(
            r#"{"intro":null,"recap":null,"outro":{"start_sec":3431,"end_sec":3500}}"#,
        );
        let tidb = parse_theintrodb_v2_json(
            r#"{"intro":[{"start_ms":228632,"end_ms":246528}],"credits":[{"start_ms":3432873,"end_ms":null}]}"#,
        );
        let merged = merge_segments(&[idb, tidb]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].kind, SkipKind::Intro);
        assert!((merged[0].start_s - 228.632).abs() < 0.01);
        assert_eq!(merged[1].kind, SkipKind::Credits);
        assert_eq!(merged[1].end_s, Some(3500.0));

        // Null start_ms on intro starts at 0.0s, null end_ms on credits stays None (to end)
        let dexter = parse_theintrodb_v2_json(
            r#"{"intro":[{"start_ms":null,"end_ms":21586}],"credits":[{"start_ms":3088000,"end_ms":null}]}"#,
        );
        assert_eq!(dexter.len(), 2);
        assert_eq!(dexter[0].start_s, 0.0);
        assert_eq!(dexter[0].end_s, Some(21.586));
        assert_eq!(dexter[1].end_s, None);
        assert!(dexter[1].is_active_at(3090.0, 3190.0));
        assert!(!dexter[1].is_active_at(3189.0, 3190.0));
    }

    #[test]
    fn parses_aniskip_and_prefers_op_over_mixed_op() {
        let raw = r#"{
            "found": true,
            "results": [
                {"interval":{"startTime":75.0,"endTime":135.0},"skipType":"mixed-op"},
                {"interval":{"startTime":47.365,"endTime":137.365},"skipType":"op"},
                {"interval":{"startTime":1342.795,"endTime":1430.616},"skipType":"ed"}
            ]
        }"#;
        let segs = parse_aniskip_json(raw);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].kind, SkipKind::Intro);
        assert!((segs[0].start_s - 47.365).abs() < 0.01);
        assert_eq!(segs[1].kind, SkipKind::Credits);
    }

    #[test]
    #[ignore]
    fn live_skip_matrix() {
        let dir = std::env::temp_dir().join(format!("nier_skip_live_{}", std::process::id()));
        let cache = DiskCache::new(&dir);
        let cases = [
            ("tt0903747", 1, 1, "Breaking Bad S1E1"),
            ("tt0944947", 1, 1, "Game of Thrones S1E1"),
            ("tt0773262", 1, 1, "Dexter S1E1"),
            ("tt11280740", 1, 2, "Severance S1E2"),
            ("tt2560140", 1, 1, "Attack on Titan S1E1"),
            ("kitsu:7442", 1, 1, "Kitsu AoT Ep1"),
        ];
        for (id, s, e, label) in cases {
            let t0 = std::time::Instant::now();
            let segs = fetch_skip_segments(&cache, id, s, e);
            eprintln!(
                "LIVE {label} ({id} S{s:02}E{e:02}) -> {} seg(s) in {:.2}s: {:?}",
                segs.len(),
                t0.elapsed().as_secs_f32(),
                segs
            );
            assert!(
                segs.iter().any(|sg| sg.kind == SkipKind::Intro),
                "Expected Intro skip for {label}"
            );
            assert!(
                segs.iter().any(|sg| sg.kind == SkipKind::Credits),
                "Expected Credits skip for {label}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
