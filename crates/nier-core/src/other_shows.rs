//! "Other Shows": pure same-franchise sequels, prequels, alternate seasons with different titles,
//! and franchise movies/spinoffs (e.g. Gintama, Monogatari, Attack on Titan, JoJo, Dexter, Breaking Bad,
//! John Wick, LOTR, Dune). Zero unrelated genre filler.

use crate::cache::DiskCache;
use crate::http::{get_text, get_text_with_headers, post_json, url_encode};
use crate::models::MediaItem;
use crate::stremio::{fetch_catalog, parse_media_item, CINEMETA};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::thread;

const ANILIST_URL: &str = "https://graphql.anilist.co";
const ARM_IDS_URL: &str = "https://arm.haglund.dev/api/v2/ids";
const ARM_IMDB_URL: &str = "https://arm.haglund.dev/api/v2/imdb";
const KITSU_API: &str = "https://kitsu.io/api/edge";
const WIKIDATA_SPARQL: &str = "https://query.wikidata.org/sparql";
const CACHE_TTL_SECS: u64 = 24 * 3600;

pub fn fetch_other_shows(
    cache: &DiskCache,
    id: &str,
    title: &str,
    media_type: &str,
) -> Vec<MediaItem> {
    let cache_key = format!("other_shows_v2:{id}");
    if let Some(raw) = cache.get_json(&cache_key, CACHE_TTL_SECS) {
        if let Ok(items) = serde_json::from_str::<Vec<MediaItem>>(&raw) {
            if !items.is_empty() {
                return items;
            }
        }
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    seen.insert(id.to_string());

    // 1. Anime franchise graph (2-hop AniList relations + concurrent ARM v2 Kitsu/IMDb mapping).
    //    Handles Gintama, Monogatari, Attack on Titan, JoJo, Fate, Dorohedoro, Youjo Senki, etc.
    if let Some(anime_items) = fetch_anime_franchise(id, title, &mut seen) {
        out.extend(anime_items);
    }

    // 2. Direct Kitsu media-relationships fallback for brand-new Kitsu entries not yet indexed in ARM.
    if out.is_empty() && id.starts_with("kitsu:") {
        out.extend(fetch_kitsu_direct_relations(id, &mut seen));
    }

    // 3. Western TV / Movie franchise graph (fast Wikidata SPARQL + concurrent Cinemeta enrichment).
    //    Handles Dexter, Breaking Bad, John Wick, LOTR, Dune, Star Wars, etc.
    if out.is_empty() && id.starts_with("tt") {
        out.extend(fetch_wikidata_franchise(id, media_type, &mut seen));
    }

    // 4. Clean franchise-prefix Cinemeta fallback ONLY if graph APIs returned 0 (strict exact prefix match,
    //    zero unrelated genre filler).
    if out.is_empty() && !title.is_empty() {
        out.extend(fetch_exact_prefix_fallback(id, title, media_type, &mut seen));
    }

    if !out.is_empty() {
        if let Ok(s) = serde_json::to_string(&out) {
            cache.put_json(&cache_key, &s);
        }
    }
    out
}

#[derive(Clone)]
struct AniNode {
    anilist_id: i64,
    format: String,
    name: String,
    poster: String,
    banner: String,
    rating: String,
    year: i64,
}

fn is_franchise_rel(rtype: &str) -> bool {
    matches!(
        rtype,
        "SEQUEL" | "PREQUEL" | "SIDE_STORY" | "SPIN_OFF" | "PARENT" | "ALTERNATIVE" | "SUMMARY"
    )
}

fn is_watchable_format(fmt: &str) -> bool {
    matches!(fmt, "TV" | "TV_SHORT" | "MOVIE" | "OVA" | "ONA" | "SPECIAL")
}

fn format_priority(fmt: &str) -> u8 {
    match fmt {
        "TV" | "ONA" => 0,
        "MOVIE" => 1,
        "OVA" | "TV_SHORT" => 2,
        _ => 3,
    }
}

fn parse_ani_node(node: &Value) -> Option<AniNode> {
    if node.get("type").and_then(Value::as_str) != Some("ANIME") {
        return None;
    }
    let fmt = node.get("format").and_then(Value::as_str).unwrap_or("");
    if !is_watchable_format(fmt) {
        return None;
    }
    let aid = node.get("id").and_then(Value::as_i64)?;
    let name = node
        .pointer("/title/english")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| node.pointer("/title/romaji").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    Some(AniNode {
        anilist_id: aid,
        format: fmt.to_string(),
        name,
        poster: node
            .pointer("/coverImage/large")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        banner: node
            .get("bannerImage")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        rating: node
            .get("averageScore")
            .and_then(Value::as_f64)
            .map(|s| format!("{:.1}", s / 10.0))
            .unwrap_or_default(),
        year: node.get("seasonYear").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn resolve_starting_anilist(stremio_id: &str, title: &str) -> (Option<i64>, Option<String>) {
    if let Some(kitsu_num) = stremio_id.strip_prefix("kitsu:") {
        let u = format!("{ARM_IDS_URL}?source=kitsu&id={kitsu_num}");
        if let Ok(raw) = get_text(&u) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let aid = v.get("anilist").and_then(Value::as_i64);
                let imdb = v.get("imdb").and_then(Value::as_str).map(String::from);
                if aid.is_some() {
                    return (aid, imdb);
                }
            }
        }
        // Fallback: search AniList by title for unmapped kitsu entries
        if !title.is_empty() {
            return (search_anilist_id_by_title(title), None);
        }
        return (None, None);
    }

    if stremio_id.starts_with("tt") {
        // Official ARM v2 IMDb lookup endpoint: returns [] for non-anime Western titles!
        let u = format!("{ARM_IMDB_URL}?id={stremio_id}");
        if let Ok(raw) = get_text(&u) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let aid = v
                    .as_array()
                    .and_then(|arr| arr.iter().find_map(|e| e.get("anilist").and_then(Value::as_i64)))
                    .or_else(|| v.get("anilist").and_then(Value::as_i64));
                if aid.is_some() {
                    return (aid, Some(stremio_id.to_string()));
                }
            }
        }
        return (None, Some(stremio_id.to_string()));
    }

    // Custom anime addon prefixes (e.g. anslayer:...) -> search AniList by title
    if !title.is_empty() {
        return (search_anilist_id_by_title(title), None);
    }
    (None, None)
}

fn search_anilist_id_by_title(title: &str) -> Option<i64> {
    let q = r#"query($search: String) { Media(search: $search, type: ANIME) { id } }"#;
    let resp = post_json(ANILIST_URL, &json!({ "query": q, "variables": { "search": title } })).ok()?;
    resp.pointer("/data/Media/id").and_then(Value::as_i64)
}

fn fetch_anime_franchise(
    stremio_id: &str,
    title: &str,
    seen: &mut HashSet<String>,
) -> Option<Vec<MediaItem>> {
    let (Some(root_aid), root_imdb) = resolve_starting_anilist(stremio_id, title) else {
        return None;
    };

    // Single 2-hop GraphQL query captures entire multi-season anime franchises in 1 round-trip!
    let query = r#"query($id: Int) {
      Media(id: $id, type: ANIME) {
        id
        relations {
          edges {
            relationType
            node {
              id type format
              title { english romaji }
              coverImage { large }
              bannerImage
              averageScore
              seasonYear
              relations {
                edges {
                  relationType
                  node {
                    id type format
                    title { english romaji }
                    coverImage { large }
                    bannerImage
                    averageScore
                    seasonYear
                  }
                }
              }
            }
          }
        }
      }
    }"#;

    let resp = post_json(ANILIST_URL, &json!({ "query": query, "variables": { "id": root_aid } })).ok()?;
    let edges = resp.pointer("/data/Media/relations/edges")?.as_array()?;

    let mut by_aid: HashMap<i64, AniNode> = HashMap::new();
    for edge in edges {
        let rtype = edge.get("relationType").and_then(Value::as_str).unwrap_or("");
        if !is_franchise_rel(rtype) {
            continue;
        }
        let Some(node) = edge.get("node") else { continue };
        if let Some(parsed) = parse_ani_node(node) {
            if parsed.anilist_id != root_aid {
                by_aid.entry(parsed.anilist_id).or_insert(parsed);
            }
        }
        // Walk hop 2 strictly across franchise relations
        if let Some(sub_edges) = node.pointer("/relations/edges").and_then(Value::as_array) {
            for e2 in sub_edges {
                let rt2 = e2.get("relationType").and_then(Value::as_str).unwrap_or("");
                if !is_franchise_rel(rt2) {
                    continue;
                }
                if let Some(n2) = e2.get("node").and_then(parse_ani_node) {
                    if n2.anilist_id != root_aid {
                        by_aid.entry(n2.anilist_id).or_insert(n2);
                    }
                }
            }
        }
    }
    if by_aid.is_empty() {
        return None;
    }

    // One lightweight batch expansion along SEQUEL/PREQUEL links so long franchises
    // (Gintama 2006->2021, Attack on Titan S1->Final, Monogatari, JoJo Parts 1-7) get every season!
    expand_sequel_chain(root_aid, &mut by_aid);

    let mut nodes: Vec<AniNode> = by_aid.into_values().collect();
    // Prioritize main TV/ONA/Movie entries first, ordered chronologically by release year.
    nodes.sort_by(|a, b| {
        format_priority(&a.format)
            .cmp(&format_priority(&b.format))
            .then_with(|| {
                let ya = if a.year == 0 { 9999 } else { a.year };
                let yb = if b.year == 0 { 9999 } else { b.year };
                ya.cmp(&yb)
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    nodes.truncate(24);

    // Concurrently resolve AniList ID -> (kitsu_id, imdb_id) via ARM v2 GET endpoint (6 workers).
    let work = Arc::new(Mutex::new(nodes.iter().map(|n| n.anilist_id).collect::<Vec<_>>()));
    let mapped: Arc<Mutex<HashMap<i64, (Option<i64>, Option<String>)>>> =
        Arc::new(Mutex::new(HashMap::new()));

    let mut threads = Vec::new();
    for _ in 0..6.min(nodes.len()) {
        let w = Arc::clone(&work);
        let m = Arc::clone(&mapped);
        threads.push(thread::spawn(move || loop {
            let aid = {
                let Ok(mut g) = w.lock() else { break };
                match g.pop() {
                    Some(id) => id,
                    None => break,
                }
            };
            let url = format!("{ARM_IDS_URL}?source=anilist&id={aid}");
            if let Ok(raw) = get_text(&url) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    let kitsu = v.get("kitsu").and_then(Value::as_i64);
                    let imdb = v
                        .get("imdb")
                        .and_then(Value::as_str)
                        .filter(|s| s.starts_with("tt"))
                        .map(String::from);
                    if kitsu.is_some() || imdb.is_some() {
                        if let Ok(mut mg) = m.lock() {
                            mg.insert(aid, (kitsu, imdb));
                        }
                    }
                }
            }
        }));
    }
    for th in threads {
        let _ = th.join();
    }

    let id_map = mapped.lock().map(|g| g.clone()).unwrap_or_default();
    let mut out = Vec::new();

    for n in nodes {
        let Some((kitsu_opt, imdb_opt)) = id_map.get(&n.anilist_id) else {
            continue;
        };
        let is_movie = n.format == "MOVIE";
        // For anime movies with a distinct IMDb ID, prefer IMDb (universal across addons).
        // For separate anime seasons/OVAs (which share one IMDb ID like Gintama tt0988818!),
        // prefer unique `kitsu:{id}` so every named season opens its own exact episodes & streams!
        let chosen_id = if is_movie {
            if let Some(im) = imdb_opt {
                if root_imdb.as_deref() != Some(im.as_str()) && !seen.contains(im) {
                    Some(im.clone())
                } else {
                    kitsu_opt.map(|k| format!("kitsu:{k}"))
                }
            } else {
                kitsu_opt.map(|k| format!("kitsu:{k}"))
            }
        } else if let Some(k) = kitsu_opt {
            Some(format!("kitsu:{k}"))
        } else if let Some(im) = imdb_opt {
            if root_imdb.as_deref() != Some(im.as_str()) {
                Some(im.clone())
            } else {
                None
            }
        } else {
            None
        };

        let Some(sid) = chosen_id else { continue };
        if !seen.insert(sid.clone()) {
            continue;
        }
        out.push(MediaItem {
            id: sid,
            media_type: if is_movie { "movie".into() } else { "series".into() },
            name: n.name,
            poster: n.poster,
            background: n.banner,
            imdb_rating: n.rating,
            year: if n.year > 0 { n.year.to_string() } else { String::new() },
            ..Default::default()
        });
    }

    // Re-sort output chronologically so Season 1 -> Season 2 -> Final Movie reads cleanly left-to-right!
    out.sort_by(|a, b| {
        let ya = a.year.parse::<i32>().unwrap_or(9999);
        let yb = b.year.parse::<i32>().unwrap_or(9999);
        ya.cmp(&yb).then_with(|| a.name.cmp(&b.name))
    });
    Some(out)
}

fn expand_sequel_chain(root_aid: i64, by_aid: &mut HashMap<i64, AniNode>) {
    let batch_query = r#"query($ids: [Int]) {
      Page(perPage: 25) {
        media(id_in: $ids, type: ANIME) {
          relations {
            edges {
              relationType
              node {
                id type format
                title { english romaji }
                coverImage { large }
                bannerImage
                averageScore
                seasonYear
                relations {
                  edges {
                    relationType
                    node {
                      id type format
                      title { english romaji }
                      coverImage { large }
                      bannerImage
                      averageScore
                      seasonYear
                    }
                  }
                }
              }
            }
          }
        }
      }
    }"#;

    // Expand frontier twice along SEQUEL/PREQUEL/PARENT/SIDE_STORY on main TV/ONA/MOVIE nodes
    let mut visited: HashSet<i64> = HashSet::new();
    visited.insert(root_aid);
    for _ in 0..2 {
        let frontier: Vec<i64> = by_aid
            .values()
            .filter(|n| matches!(n.format.as_str(), "TV" | "ONA" | "MOVIE") && visited.insert(n.anilist_id))
            .map(|n| n.anilist_id)
            .take(18)
            .collect();
        if frontier.is_empty() {
            break;
        }
        let Ok(resp) = post_json(
            ANILIST_URL,
            &json!({ "query": batch_query, "variables": { "ids": frontier } }),
        ) else {
            break;
        };
        let Some(media_list) = resp.pointer("/data/Page/media").and_then(Value::as_array) else {
            break;
        };
        let prev_len = by_aid.len();
        for m in media_list {
            let Some(edges) = m.pointer("/relations/edges").and_then(Value::as_array) else {
                continue;
            };
            for e in edges {
                let rt = e.get("relationType").and_then(Value::as_str).unwrap_or("");
                if !matches!(rt, "SEQUEL" | "PREQUEL" | "PARENT" | "SIDE_STORY" | "SPIN_OFF") {
                    continue;
                }
                let Some(node) = e.get("node") else { continue };
                if let Some(p) = parse_ani_node(node) {
                    if p.anilist_id != root_aid {
                        by_aid.entry(p.anilist_id).or_insert(p);
                    }
                }
                if let Some(sub) = node.pointer("/relations/edges").and_then(Value::as_array) {
                    for e2 in sub {
                        let rt2 = e2.get("relationType").and_then(Value::as_str).unwrap_or("");
                        if !matches!(rt2, "SEQUEL" | "PREQUEL") {
                            continue;
                        }
                        if let Some(p2) = e2.get("node").and_then(parse_ani_node) {
                            if p2.anilist_id != root_aid {
                                by_aid.entry(p2.anilist_id).or_insert(p2);
                            }
                        }
                    }
                }
            }
        }
        if by_aid.len() == prev_len || by_aid.len() >= 28 {
            break;
        }
    }
}

fn fetch_kitsu_direct_relations(kitsu_id: &str, seen: &mut HashSet<String>) -> Vec<MediaItem> {
    let Some(num) = kitsu_id.strip_prefix("kitsu:") else {
        return Vec::new();
    };
    let url = format!("{KITSU_API}/anime/{num}/media-relationships?include=destination&page%5Blimit%5D=20");
    let Ok(raw) = get_text_with_headers(&url, &[("Accept", "application/vnd.api+json")]) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let mut included: HashMap<String, &Value> = HashMap::new();
    if let Some(inc) = v.get("included").and_then(Value::as_array) {
        for obj in inc {
            if obj.get("type").and_then(Value::as_str) == Some("anime") {
                if let Some(id) = obj.get("id").and_then(Value::as_str) {
                    included.insert(id.to_string(), obj);
                }
            }
        }
    }
    let mut out = Vec::new();
    if let Some(data) = v.get("data").and_then(Value::as_array) {
        for rel in data {
            let role = rel
                .pointer("/attributes/role")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !matches!(
                role,
                "sequel" | "prequel" | "side_story" | "spinoff" | "parent_story" | "alternative_version" | "alternative_setting" | "summary"
            ) {
                continue;
            }
            let Some(dest_id) = rel.pointer("/relationships/destination/data/id").and_then(Value::as_str) else {
                continue;
            };
            let Some(obj) = included.get(dest_id) else { continue };
            let sid = format!("kitsu:{dest_id}");
            if !seen.insert(sid.clone()) {
                continue;
            }
            let attrs = obj.get("attributes").unwrap_or(obj);
            let name = attrs
                .get("canonicalTitle")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let subtype = attrs.get("subtype").and_then(Value::as_str).unwrap_or("");
            let poster = attrs
                .pointer("/posterImage/large")
                .or_else(|| attrs.pointer("/posterImage/medium"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let bg = attrs
                .pointer("/coverImage/large")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let year = attrs
                .get("startDate")
                .and_then(Value::as_str)
                .map(|d| d.chars().take(4).collect())
                .unwrap_or_default();
            out.push(MediaItem {
                id: sid,
                media_type: if subtype.eq_ignore_ascii_case("movie") {
                    "movie".into()
                } else {
                    "series".into()
                },
                name,
                poster,
                background: bg,
                year,
                ..Default::default()
            });
        }
    }
    out
}

fn fetch_wikidata_franchise(
    imdb_id: &str,
    default_type: &str,
    seen: &mut HashSet<String>,
) -> Vec<MediaItem> {
    // Lean non-grouped SPARQL query (<0.3s even for huge franchises like Dune/LOTR/Dexter/John Wick!)
    // Includes exact Wikidata P31 film/series hint so miniseries like Frank Herbert's Dune probe `series` first.
    let sparql = format!(
        "SELECT DISTINCT ?imdb ?kind WHERE {{ \
          ?item wdt:P345 \"{imdb_id}\". \
          {{ ?item wdt:P179 ?s. ?other wdt:P179 ?s. }} \
          UNION {{ ?item wdt:P8345 ?f. ?other wdt:P8345 ?f. }} \
          UNION {{ ?item (wdt:P155|wdt:P156|wdt:P4969) ?other. }} \
          UNION {{ ?other (wdt:P155|wdt:P156|wdt:P4969) ?item. }} \
          ?other wdt:P345 ?imdb. \
          FILTER(STRSTARTS(?imdb, \"tt\") && ?imdb != \"{imdb_id}\") \
          FILTER NOT EXISTS {{ ?other wdt:P31 wd:Q21191270. }} \
          FILTER NOT EXISTS {{ ?other wdt:P31 wd:Q1983062. }} \
          FILTER NOT EXISTS {{ ?other wdt:P31 wd:Q3464665. }} \
          FILTER NOT EXISTS {{ ?other wdt:P31 wd:Q7889. }} \
          BIND(IF(EXISTS {{ ?other wdt:P31 wd:Q5398426 }} || EXISTS {{ ?other wdt:P31 wd:Q1259759 }} || EXISTS {{ ?other wdt:P31 wd:Q581714 }}, \"series\", IF(EXISTS {{ ?other wdt:P31 wd:Q11424 }}, \"movie\", \"\")) AS ?kind) \
        }} LIMIT 24"
    );
    let url = format!("{WIKIDATA_SPARQL}?query={}", url_encode(&sparql));
    let Ok(raw) = get_text_with_headers(&url, &[("Accept", "application/sparql-results+json")]) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(bindings) = v.pointer("/results/bindings").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut ids: Vec<(String, String)> = Vec::new();
    for b in bindings {
        let Some(oid) = b.pointer("/imdb/value").and_then(Value::as_str) else { continue };
        let kind = b.pointer("/kind/value").and_then(Value::as_str).unwrap_or("").to_string();
        if oid.starts_with("tt") && seen.insert(oid.to_string()) {
            ids.push((oid.to_string(), kind));
        }
    }
    if ids.is_empty() {
        return Vec::new();
    }

    // Enrich all Wikidata tt IDs concurrently via Cinemeta (gets real titles, ratings, posters, exact movie/series type,
    // and automatically filters out books/video games that Cinemeta doesn't carry!).
    let work = Arc::new(Mutex::new(ids));
    let results: Arc<Mutex<Vec<MediaItem>>> = Arc::new(Mutex::new(Vec::new()));
    let default_pref = if default_type == "movie" { "movie" } else { "series" };

    let mut threads = Vec::new();
    for _ in 0..6 {
        let w = Arc::clone(&work);
        let res = Arc::clone(&results);
        let def_p = default_pref.to_string();
        threads.push(thread::spawn(move || loop {
            let (oid, kind) = {
                let Ok(mut g) = w.lock() else { break };
                match g.pop() {
                    Some(pair) => pair,
                    None => break,
                }
            };
            let first = match kind.as_str() {
                "series" => "series",
                "movie" => "movie",
                _ => def_p.as_str(),
            };
            let second = if first == "movie" { "series" } else { "movie" };
            if let Some(item) = fetch_cinemeta_brief(&oid, first).or_else(|| fetch_cinemeta_brief(&oid, second)) {
                if let Ok(mut rg) = res.lock() {
                    rg.push(item);
                }
            }
        }));
    }
    for th in threads {
        let _ = th.join();
    }

    let mut out = results.lock().map(|g| g.clone()).unwrap_or_default();
    out.sort_by(|a, b| {
        let ya = a.year.chars().take(4).collect::<String>().parse::<i32>().unwrap_or(9999);
        let yb = b.year.chars().take(4).collect::<String>().parse::<i32>().unwrap_or(9999);
        ya.cmp(&yb).then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn fetch_cinemeta_brief(imdb_id: &str, media_type: &str) -> Option<MediaItem> {
    let url = format!("{CINEMETA}/meta/{media_type}/{imdb_id}.json");
    let raw = get_text(&url).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let m = v.get("meta")?;
    let mut item = parse_media_item(m, media_type)?;
    if item.name.is_empty() {
        return None;
    }
    if item.poster.is_empty() {
        item.poster = format!("https://images.metahub.space/poster/medium/{imdb_id}/img");
    }
    Some(item)
}

/// Strict same-franchise prefix fallback (only runs if AniList, Kitsu, and Wikidata all returned 0).
/// Example: "Dexter: Resurrection" -> prefix "Dexter" -> keeps ONLY titles starting with "Dexter:" / "Dexter ".
fn fetch_exact_prefix_fallback(
    current_id: &str,
    title: &str,
    media_type: &str,
    seen: &mut HashSet<String>,
) -> Vec<MediaItem> {
    let base = title
        .split([':', '–', '—'])
        .next()
        .unwrap_or(title)
        .trim();
    if base.len() < 4 {
        return Vec::new();
    }
    let base_low = base.to_ascii_lowercase();
    let enc = url_encode(base);
    let mut out = Vec::new();
    for mtype in [media_type, if media_type == "movie" { "series" } else { "movie" }] {
        let url = format!("{CINEMETA}/catalog/{mtype}/top/search={enc}.json");
        if let Ok(items) = fetch_catalog(&url, mtype) {
            for it in items {
                if it.id == current_id || !seen.insert(it.id.clone()) {
                    continue;
                }
                let nlow = it.name.to_ascii_lowercase();
                if nlow.contains("parody")
                    || nlow.contains("xxx")
                    || nlow.contains("symphony")
                    || nlow.contains("appendices")
                    || nlow.contains("behind the scenes")
                {
                    continue;
                }
                let exact_match = nlow == base_low
                    || nlow.starts_with(&format!("{base_low}:"))
                    || nlow.starts_with(&format!("{base_low} "));
                let rating_ok = it.imdb_rating.is_empty()
                    || it.imdb_rating.parse::<f32>().unwrap_or(0.0) >= 5.5;
                if exact_match && rating_ok {
                    out.push(it);
                    if out.len() >= 10 {
                        return out;
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn franchise_filters_drop_crossovers_and_music() {
        assert!(is_franchise_rel("SEQUEL"));
        assert!(is_franchise_rel("PREQUEL"));
        assert!(is_franchise_rel("SIDE_STORY"));
        assert!(is_franchise_rel("SPIN_OFF"));
        assert!(!is_franchise_rel("CHARACTER"));
        assert!(!is_franchise_rel("ADAPTATION"));
        assert!(!is_franchise_rel("OTHER"));
        assert!(is_watchable_format("TV"));
        assert!(is_watchable_format("MOVIE"));
        assert!(!is_watchable_format("MUSIC"));
        assert!(!is_watchable_format("MANGA"));
    }

    #[test]
    #[ignore]
    fn live_other_shows_matrix() {
        let dir = std::env::temp_dir().join(format!("nier_os_live_{}", std::process::id()));
        let cache = DiskCache::new(&dir);
        let cases = [
            ("tt0988818", "Gintama", "series"),
            ("tt2560140", "Attack on Titan", "series"),
            ("tt1480925", "Bakemonogatari", "series"),
            ("kitsu:49847", "Steel Ball Run: JoJo no Kimyou na Bouken", "series"),
            ("kitsu:44778", "Youjo Senki II", "series"),
            ("tt33043892", "Dexter: Resurrection", "series"),
            ("tt0903747", "Breaking Bad", "series"),
            ("tt0120737", "The Lord of the Rings: The Fellowship of the Ring", "movie"),
            ("tt1160419", "Dune", "movie"),
        ];
        for (id, title, mtype) in cases {
            let t0 = std::time::Instant::now();
            let items = fetch_other_shows(&cache, id, title, mtype);
            let names: Vec<String> = items
                .iter()
                .take(8)
                .map(|m| format!("{} [{}|{}|{}]", m.name, m.id, m.media_type, m.year))
                .collect();
            eprintln!(
                "LIVE {title} ({id}) -> {} item(s) in {:.2}s: {:?}",
                items.len(),
                t0.elapsed().as_secs_f32(),
                names
            );
            assert!(!items.is_empty(), "Expected franchise entries for {title} ({id})");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
