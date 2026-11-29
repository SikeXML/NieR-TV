//! Lightweight SDR trailer resolver (IMDb GraphQL direct MP4 — never touches Debrid/P2P
//! addons and never triggers HDR/DV TV mode switching). Used for idle Hover Poster trailers
//! (70% vol) and Detail's Trailer button.

use crate::cache::DiskCache;
use crate::http::post_json_with_headers;
use serde_json::{json, Value};

const IMDB_GQL: &str = "https://caching.graphql.imdb.com/";
/// Signed IMDb video URLs expire after several hours; keep cache fresh at 1 hour and never cache misses.
const CACHE_TTL_SECS: u64 = 3600;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

fn pick_best_mp4(urls: &[Value]) -> Option<String> {
    // Prefer 720p/1080p MP4 SDR for fast hover start without HDR mode flicker.
    let mut best: Option<(u8, String)> = None;
    for entry in urls {
        let Some(u) = entry.get("url").and_then(Value::as_str) else { continue };
        let mime = entry
            .get("videoMimeType")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !mime.contains("mp4") && !u.contains(".mp4") {
            continue;
        }
        let def = entry
            .get("videoDefinition")
            .and_then(Value::as_str)
            .unwrap_or("");
        let rank = if def.contains("720") {
            4
        } else if def.contains("1080") {
            3
        } else if def.contains("480") || def.contains("SD") {
            2
        } else {
            1
        };
        if best.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
            best = Some((rank, u.to_string()));
        }
    }
    best.map(|(_, u)| u)
}

fn extract_trailer_mp4(resp: &Value) -> Option<String> {
    if let Some(urls) = resp
        .pointer("/data/title/latestTrailer/playbackURLs")
        .and_then(Value::as_array)
    {
        if let Some(u) = pick_best_mp4(urls) {
            return Some(u);
        }
    }
    if let Some(edges) = resp
        .pointer("/data/title/primaryVideos/edges")
        .and_then(Value::as_array)
    {
        for edge in edges {
            if let Some(urls) = edge
                .pointer("/node/playbackURLs")
                .and_then(Value::as_array)
            {
                if let Some(u) = pick_best_mp4(urls) {
                    return Some(u);
                }
            }
        }
    }
    None
}

pub fn resolve_trailer_mp4(cache: &DiskCache, imdb_id: &str) -> Option<String> {
    if !imdb_id.starts_with("tt") {
        return None;
    }
    let key = format!("trailer_mp4_v2:{imdb_id}");
    if let Some(cached) = cache.get_json(&key, CACHE_TTL_SECS) {
        if cached.starts_with("http://") || cached.starts_with("https://") {
            return Some(cached);
        }
    }

    let query = r#"query($id: ID!) {
      title(id: $id) {
        latestTrailer {
          playbackURLs { url videoDefinition videoMimeType }
        }
        primaryVideos(first: 3) {
          edges {
            node {
              playbackURLs { url videoDefinition videoMimeType }
            }
          }
        }
      }
    }"#;
    let headers = [
        ("User-Agent", BROWSER_UA),
        ("Accept", "application/json"),
        ("Origin", "https://www.imdb.com"),
        ("Referer", "https://www.imdb.com/"),
        ("x-imdb-client-name", "imdb-web-next-localized"),
    ];
    let resp = match post_json_with_headers(
        IMDB_GQL,
        &json!({ "query": query, "variables": { "id": imdb_id } }),
        &headers,
    ) {
        Ok(v) => v,
        Err(e) => {
            crate::log::write_line("trailer", &format!("resolve {imdb_id} failed: {e}"));
            return None;
        }
    };

    let chosen = extract_trailer_mp4(&resp)?;
    cache.put_json(&key, &chosen);
    Some(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_720p_mp4_over_hls_and_falls_back_to_primary_videos() {
        let resp = json!({
            "data": {
                "title": {
                    "latestTrailer": null,
                    "primaryVideos": {
                        "edges": [
                            {
                                "node": {
                                    "playbackURLs": [
                                        { "url": "https://cdn.example/master.m3u8", "videoDefinition": "DEF_AUTO", "videoMimeType": "application/x-mpegurl" },
                                        { "url": "https://cdn.example/1080.mp4", "videoDefinition": "DEF_1080p", "videoMimeType": "video/mp4" },
                                        { "url": "https://cdn.example/720.mp4", "videoDefinition": "DEF_720p", "videoMimeType": "video/mp4" }
                                    ]
                                }
                            }
                        ]
                    }
                }
            }
        });
        assert_eq!(
            extract_trailer_mp4(&resp).as_deref(),
            Some("https://cdn.example/720.mp4")
        );
    }

    #[test]
    #[ignore]
    fn live_resolve_imdb_trailer_mp4() {
        let dir = std::env::temp_dir().join(format!("nier_trailer_live_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = DiskCache::new(&dir);
        let movie = resolve_trailer_mp4(&cache, "tt0133093");
        let series = resolve_trailer_mp4(&cache, "tt0903747");
        eprintln!("movie trailer: {movie:?}");
        eprintln!("series trailer: {series:?}");
        assert!(movie.as_deref().is_some_and(|u| u.starts_with("https://") && u.contains(".mp4")));
        assert!(series.as_deref().is_some_and(|u| u.starts_with("https://") && u.contains(".mp4")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
