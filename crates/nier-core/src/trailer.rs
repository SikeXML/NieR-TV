//! Lightweight SDR trailer resolver (IMDb GraphQL direct MP4 — never touches Debrid/P2P
//! addons and never triggers HDR/DV TV mode switching). Used for idle 5s hover trailers (70% vol)
//! and Detail's Trailer button.

use crate::cache::DiskCache;
use crate::http::post_json;
use serde_json::{json, Value};

const IMDB_GQL: &str = "https://caching.graphql.imdb.com/";
const CACHE_TTL_SECS: u64 = 12 * 3600;

pub fn resolve_trailer_mp4(cache: &DiskCache, imdb_id: &str) -> Option<String> {
    if !imdb_id.starts_with("tt") {
        return None;
    }
    let key = format!("trailer_mp4_v1:{imdb_id}");
    if let Some(cached) = cache.get_json(&key, CACHE_TTL_SECS) {
        return if cached.is_empty() { None } else { Some(cached) };
    }

    let query = r#"query($id: ID!) {
      title(id: $id) {
        latestTrailer {
          playbackURLs { url videoDefinition videoMimeType }
        }
      }
    }"#;
    let resp = post_json(IMDB_GQL, &json!({ "query": query, "variables": { "id": imdb_id } })).ok()?;
    let urls = resp
        .pointer("/data/title/latestTrailer/playbackURLs")
        .and_then(Value::as_array)?;

    // Prefer 720p/1080p MP4 SDR for fast hover start without HDR mode flicker.
    let mut best: Option<(u8, String)> = None;
    for entry in urls {
        let Some(u) = entry.get("url").and_then(Value::as_str) else { continue };
        let mime = entry.get("videoMimeType").and_then(Value::as_str).unwrap_or("");
        if !mime.contains("mp4") && !u.contains(".mp4") {
            continue;
        }
        let def = entry.get("videoDefinition").and_then(Value::as_str).unwrap_or("");
        let rank = if def.contains("720") {
            3
        } else if def.contains("1080") {
            2
        } else {
            1
        };
        if best.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
            best = Some((rank, u.to_string()));
        }
    }

    let chosen = best.map(|(_, u)| u).unwrap_or_default();
    cache.put_json(&key, &chosen);
    if chosen.is_empty() { None } else { Some(chosen) }
}
