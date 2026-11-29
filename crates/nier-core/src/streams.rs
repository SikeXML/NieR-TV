//! Instant Default-Addon + Target-Quality stream fetcher & picker.
//! Zero 50MB speed test, zero 12s wait-all delay. All Debrid + normal P2P links stay visible.

use crate::http::{get_text, url_encode};
use crate::models::{Addon, StreamItem};
use crate::settings::TargetQuality;
use crate::stremio::{addon_base_url, addon_supports_resource};
use serde_json::Value;

pub fn fetch_addon_streams(addon: &Addon, media_type: &str, video_id: &str) -> Vec<StreamItem> {
    let base = addon_base_url(&addon.transport_url);
    let url = format!(
        "{base}/stream/{}/{}.json",
        url_encode(media_type),
        url_encode(video_id)
    );
    let Ok(raw) = get_text(&url) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(arr) = v.get("streams").and_then(Value::as_array) else {
        return Vec::new();
    };

    arr.iter()
        .filter_map(|s| parse_stream(&addon.manifest.name, s))
        .collect()
}

pub fn fetch_all_streams(addons: &[Addon], media_type: &str, video_id: &str) -> Vec<StreamItem> {
    let stream_addons: Vec<Addon> = addons
        .iter()
        .filter(|a| addon_supports_resource(a, "stream"))
        .cloned()
        .collect();

    // Fetch all stream addons concurrently so Streams drawer opens fast.
    let mut handles = Vec::with_capacity(stream_addons.len());
    for ad in stream_addons {
        let mt = media_type.to_string();
        let vid = video_id.to_string();
        handles.push(std::thread::spawn(move || fetch_addon_streams(&ad, &mt, &vid)));
    }

    let mut out = Vec::new();
    for h in handles {
        if let Ok(mut list) = h.join() {
            out.append(&mut list);
        }
    }
    out
}

/// Instant Play: if user chose a specific Default Addon, queries ONLY that addon first;
/// if left on "First Available", queries stream addons concurrently and prefers instant Debrid/HTTPS
/// over raw P2P at `target_quality`. Returns None to trigger automatic Streams drawer fallback.
pub fn pick_instant_stream(
    addons: &[Addon],
    default_addon_name: &str,
    target_quality: TargetQuality,
    media_type: &str,
    video_id: &str,
) -> Option<StreamItem> {
    if !default_addon_name.is_empty() {
        let addon = addons.iter().find(|a| {
            addon_supports_resource(a, "stream")
                && a.manifest.name.eq_ignore_ascii_case(default_addon_name)
        })?;
        let streams = fetch_addon_streams(addon, media_type, video_id);
        return choose_best_from_list(&streams, target_quality);
    }

    let streams = fetch_all_streams(addons, media_type, video_id);
    choose_best_from_list(&streams, target_quality)
}

pub fn choose_best_from_list(streams: &[StreamItem], quality: TargetQuality) -> Option<StreamItem> {
    let max_h = quality.max_height();
    let playable: Vec<&StreamItem> = streams
        .iter()
        .filter(|s| s.url.is_some() || s.info_hash.is_some())
        .filter(|s| !is_uncached_debrid(s))
        .collect();
    if playable.is_empty() {
        return None;
    }

    // Prefer instant Debrid/HTTPS streams when available (falls back cleanly to P2P if none)
    let debrid_only: Vec<&StreamItem> = playable.iter().copied().filter(|s| s.is_debrid).collect();
    let pool = if !debrid_only.is_empty() {
        debrid_only
    } else {
        playable
    };

    // Prefer streams <= max_h; if none fit, pick the lowest resolution available.
    let mut fits: Vec<&StreamItem> = pool
        .iter()
        .copied()
        .filter(|s| s.resolution == 0 || s.resolution <= max_h)
        .collect();
    if fits.is_empty() {
        fits = pool;
    }

    fits.sort_by(|a, b| {
        b.resolution
            .cmp(&a.resolution)
            .then_with(|| b.is_debrid.cmp(&a.is_debrid))
            .then_with(|| b.peers.cmp(&a.peers))
    });
    fits.first().map(|s| (*s).clone())
}

fn is_uncached_debrid(s: &StreamItem) -> bool {
    let combined = format!("{} {}", s.title, s.description).to_ascii_lowercase();
    combined.contains("download to debrid")
        || combined.contains("[tb download]")
        || combined.contains("[rd download]")
        || combined.contains("⏳")
}

fn parse_stream(addon_name: &str, s: &Value) -> Option<StreamItem> {
    let url = s
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(String::from);
    let info_hash = s
        .get("infoHash")
        .and_then(Value::as_str)
        .filter(|h| h.len() >= 32)
        .map(|h| h.to_ascii_lowercase());
    if url.is_none() && info_hash.is_none() {
        return None;
    }
    let file_idx = s
        .get("fileIdx")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let name = s.get("name").and_then(Value::as_str).unwrap_or("");
    let desc = s
        .get("description")
        .or_else(|| s.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let full = format!("{name} {desc}");
    let resolution = detect_resolution(&full);
    let peers = detect_peers(&full);
    let size_label = detect_size(&full);
    let is_debrid = url.is_some();

    let title_line = desc
        .lines()
        .next()
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(if !name.is_empty() { name } else { addon_name })
        .trim()
        .to_string();

    Some(StreamItem {
        addon_name: addon_name.to_string(),
        title: title_line,
        description: desc.replace('\n', " · "),
        url,
        info_hash,
        file_idx,
        is_debrid,
        resolution,
        peers,
        size_label,
    })
}

pub fn detect_resolution(s: &str) -> u16 {
    let low = s.to_ascii_lowercase();
    if low.contains("2160p") || low.contains(" 4k") || low.starts_with("4k") || low.contains("uhd") {
        2160
    } else if low.contains("1080p") || low.contains("1080i") || low.contains("fhd") {
        1080
    } else if low.contains("720p") {
        720
    } else if low.contains("480p") {
        480
    } else {
        0
    }
}

fn detect_peers(s: &str) -> u32 {
    for marker in ["👤", "peers:", "seeders:"] {
        if let Some(pos) = s.find(marker) {
            let after = s[pos + marker.len()..].trim_start();
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>() {
                return n;
            }
        }
    }
    0
}

fn detect_size(s: &str) -> String {
    for tok in s.split_whitespace() {
        let up = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.').to_ascii_uppercase();
        if (up.ends_with("GB") || up.ends_with("MB")) && up.len() >= 3 && up.as_bytes()[0].is_ascii_digit() {
            return up;
        }
    }
    // Handle "1.4 GB" (space between number and unit)
    let words: Vec<&str> = s.split_whitespace().collect();
    for w in words.windows(2) {
        let u = w[1].trim_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_uppercase();
        if (u == "GB" || u == "MB")
            && w[0].chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return format!("{} {u}", w[0]);
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_target_quality_without_speed_test() {
        let list = vec![
            StreamItem {
                addon_name: "Torrentio TB".into(),
                title: "4K Remux".into(),
                description: "4K 60 GB".into(),
                url: Some("https://cdn.example/4k.mkv".into()),
                info_hash: None,
                file_idx: None,
                is_debrid: true,
                resolution: 2160,
                peers: 0,
                size_label: "60 GB".into(),
            },
            StreamItem {
                addon_name: "Torrentio TB".into(),
                title: "1080p BluRay".into(),
                description: "1080p 3.2 GB".into(),
                url: Some("https://cdn.example/1080.mkv".into()),
                info_hash: None,
                file_idx: None,
                is_debrid: true,
                resolution: 1080,
                peers: 0,
                size_label: "3.2 GB".into(),
            },
        ];
        assert_eq!(choose_best_from_list(&list, TargetQuality::Highest).unwrap().resolution, 2160);
        assert_eq!(choose_best_from_list(&list, TargetQuality::P1080).unwrap().resolution, 1080);
    }
}
