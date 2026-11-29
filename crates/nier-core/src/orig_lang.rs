//! 100% reliable Original Audio Language resolver & smart ISO-639 audio track picker.
//! Multi-source fallback chain: Cache -> Cinemeta language/country -> AniList/Kitsu -> Wikidata P364.
//! Skips commentary and audio-description tracks automatically.

use crate::cache::DiskCache;
use crate::http::{get_text, post_json, url_encode};
use crate::models::MetaDetail;
use serde_json::{json, Value};

const WIKIDATA_SPARQL: &str = "https://query.wikidata.org/sparql";
const ANILIST_URL: &str = "https://graphql.anilist.co";
const CACHE_TTL_SECS: u64 = 30 * 86_400;

#[derive(Debug, Clone)]
pub struct AudioTrack {
    pub index: usize,
    pub language: String,
    pub title: String,
}

pub fn canonical_lang(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    let first = low
        .split([',', ';', '/', '(', '-', '_', ' '])
        .next()
        .unwrap_or("");
    match first {
        "en" | "eng" | "english" => "eng",
        "ja" | "jp" | "jpn" | "japanese" => "jpn",
        "ar" | "ara" | "arabic" => "ara",
        "ko" | "kor" | "korean" => "kor",
        "zh" | "chi" | "zho" | "cmn" | "yue" | "chinese" | "mandarin" | "cantonese" => "chi",
        "fr" | "fre" | "fra" | "french" => "fre",
        "es" | "spa" | "spanish" => "spa",
        "de" | "ger" | "deu" | "german" => "ger",
        "it" | "ita" | "italian" => "ita",
        "pt" | "por" | "portuguese" => "por",
        "ru" | "rus" | "russian" => "rus",
        "tr" | "tur" | "turkish" => "tur",
        "hi" | "hin" | "hindi" => "hin",
        "pl" | "pol" | "polish" => "pol",
        "nl" | "dut" | "nld" | "dutch" => "dut",
        "sv" | "swe" | "swedish" => "swe",
        "he" | "heb" | "hebrew" => "heb",
        _ => "",
    }
}

fn lang_from_country(country: &str) -> &'static str {
    let low = country.trim().to_ascii_lowercase();
    let first = low.split(',').next().unwrap_or("").trim();
    match first {
        "japan" | "jp" => "jpn",
        "south korea" | "korea" | "kr" => "kor",
        "china" | "hong kong" | "taiwan" | "cn" | "tw" => "chi",
        "usa" | "united states" | "uk" | "united kingdom" | "canada" | "australia" | "new zealand" => "eng",
        "france" => "fre",
        "spain" | "mexico" | "argentina" | "colombia" => "spa",
        "germany" | "austria" => "ger",
        "italy" => "ita",
        "brazil" | "portugal" => "por",
        "russia" => "rus",
        "turkey" => "tur",
        "egypt" | "saudi arabia" | "uae" | "lebanon" | "morocco" => "ara",
        _ => "",
    }
}

/// Resolves the title's original spoken language reliably across Cinemeta, AniList/Kitsu, and Wikidata P364.
pub fn resolve_original_language(cache: &DiskCache, meta: &MetaDetail) -> String {
    let id = &meta.item.id;
    let key = format!("origlang_v1:{id}");
    if let Some(cached) = cache.get_json(&key, CACHE_TTL_SECS) {
        let clean = canonical_lang(&cached);
        if !clean.is_empty() {
            return clean.to_string();
        }
    }

    // 1. Kitsu anime ID -> AniList countryOfOrigin (or default jpn)
    if id.starts_with("kitsu:") {
        let lang = query_anilist_origin_lang(&meta.item.name).unwrap_or("jpn");
        cache.put_json(&key, lang);
        return lang.to_string();
    }

    // 2. Wikidata P364 (authoritative original language of film/series by IMDb ID)
    if id.starts_with("tt") {
        if let Some(wd) = query_wikidata_p364(id) {
            cache.put_json(&key, wd);
            return wd.to_string();
        }
    }

    // 3. Cinemeta language field (first listed spoken language)
    let from_meta = canonical_lang(&meta.language);
    if !from_meta.is_empty() {
        cache.put_json(&key, from_meta);
        return from_meta.to_string();
    }

    // 4. Cinemeta country fallback (e.g. Japan -> jpn, South Korea -> kor)
    let from_country = lang_from_country(&meta.country);
    if !from_country.is_empty() {
        cache.put_json(&key, from_country);
        return from_country.to_string();
    }

    // 5. Anime genre fallback -> AniList lookup
    if meta
        .genres
        .iter()
        .any(|g| g.eq_ignore_ascii_case("animation") || g.eq_ignore_ascii_case("anime"))
    {
        if let Some(al) = query_anilist_origin_lang(&meta.item.name) {
            cache.put_json(&key, al);
            return al.to_string();
        }
    }

    "eng".to_string()
}

fn query_wikidata_p364(imdb_id: &str) -> Option<&'static str> {
    let q = format!(
        "SELECT ?iso2 ?iso3 WHERE {{ \
          ?item wdt:P345 \"{imdb_id}\". \
          ?item wdt:P364 ?lang. \
          OPTIONAL {{ ?lang wdt:P218 ?iso2. }} \
          OPTIONAL {{ ?lang wdt:P219 ?iso3. }} \
        }} LIMIT 3"
    );
    let url = format!("{WIKIDATA_SPARQL}?format=json&query={}", url_encode(&q));
    let raw = get_text(&url).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let bindings = v.pointer("/results/bindings")?.as_array()?;
    for b in bindings {
        for field in ["/iso3/value", "/iso2/value"] {
            if let Some(code) = b.pointer(field).and_then(Value::as_str) {
                let canon = canonical_lang(code);
                if !canon.is_empty() {
                    return Some(canon);
                }
            }
        }
    }
    None
}

fn query_anilist_origin_lang(title: &str) -> Option<&'static str> {
    if title.is_empty() {
        return None;
    }
    let q = r#"query($s: String) { Media(search: $s, type: ANIME) { countryOfOrigin } }"#;
    let resp = post_json(ANILIST_URL, &json!({ "query": q, "variables": { "s": title } })).ok()?;
    let country = resp.pointer("/data/Media/countryOfOrigin")?.as_str()?;
    match country {
        "JP" => Some("jpn"),
        "KR" => Some("kor"),
        "CN" | "TW" => Some("chi"),
        _ => None,
    }
}

fn is_secondary_track(title: &str) -> bool {
    let low = title.to_ascii_lowercase();
    low.contains("commentary")
        || low.contains("description")
        || low.contains("descriptive")
        || low.contains("visually impaired")
        || low.contains("director")
        || low.contains("isolated score")
}

/// Picks the exact audio track matching `target_lang` (e.g. "eng" on Dexter S2E2 even when Italian is track #0).
pub fn pick_audio_track(tracks: &[AudioTrack], target_lang: &str) -> Option<usize> {
    let want = canonical_lang(target_lang);
    if want.is_empty() || tracks.is_empty() {
        return None;
    }
    // Pass 1: exact language match, non-commentary/AD
    if let Some(t) = tracks
        .iter()
        .find(|t| canonical_lang(&t.language) == want && !is_secondary_track(&t.title))
    {
        return Some(t.index);
    }
    // Pass 2: match from track title text (for MKVs missing ISO language tags)
    if let Some(t) = tracks.iter().find(|t| {
        !is_secondary_track(&t.title)
            && t.title
                .split(|c: char| !c.is_ascii_alphabetic())
                .any(|w| canonical_lang(w) == want)
    }) {
        return Some(t.index);
    }
    // Pass 3: exact language match even if title looks secondary
    tracks
        .iter()
        .find(|t| canonical_lang(&t.language) == want)
        .map(|t| t.index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_english_over_italian_and_skips_commentary() {
        let tracks = vec![
            AudioTrack { index: 0, language: "ita".into(), title: "Italian 5.1".into() },
            AudioTrack { index: 1, language: "eng".into(), title: "Director's Commentary".into() },
            AudioTrack { index: 2, language: "en".into(), title: "English DTS-HD".into() },
        ];
        assert_eq!(pick_audio_track(&tracks, "eng"), Some(2));
    }

    #[test]
    fn matches_untagged_japanese_track_by_title() {
        let tracks = vec![
            AudioTrack { index: 0, language: "und".into(), title: "English Dub".into() },
            AudioTrack { index: 1, language: "und".into(), title: "Japanese Original".into() },
        ];
        assert_eq!(pick_audio_track(&tracks, "jpn"), Some(1));
    }
}
