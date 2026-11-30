use crate::http::{get_text, post_json, url_encode};
use crate::models::{
    Addon, CatalogDef, Episode, LibraryItem, LinkCode, MediaItem, MetaDetail, Session,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const STREMIO_API: &str = "https://api.strem.io";
pub const STREMIO_LINK_API: &str = "https://link.stremio.com";
pub const CINEMETA: &str = "https://v3-cinemeta.strem.io";

pub fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    epoch_to_iso(secs as i64)
}

/// Howard Hinnant civil-from-days algorithm (zero chrono dependency bloat).
pub fn epoch_to_iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.000Z")
}

/// Parses ISO-8601 UTC string (YYYY-MM-DDTHH:MM:SS...) to epoch milliseconds.
pub fn parse_iso_ms(s: &str) -> i64 {
    let b = s.as_bytes();
    if b.len() < 10 {
        return 0;
    }
    let parse_i = |range: std::ops::Range<usize>| -> Option<i64> {
        s.get(range)?.parse::<i64>().ok()
    };
    let (Some(yr), Some(mo), Some(da)) = (parse_i(0..4), parse_i(5..7), parse_i(8..10)) else {
        return 0;
    };
    let hh = parse_i(11..13).unwrap_or(0);
    let mm = parse_i(14..16).unwrap_or(0);
    let ss = parse_i(17..19).unwrap_or(0);

    let y = if mo <= 2 { yr - 1 } else { yr };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (days * 86_400 + hh * 3600 + mm * 60 + ss) * 1000
}

pub fn load_session(data_dir: &Path) -> Option<Session> {
    let raw = fs::read_to_string(data_dir.join("session.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_session(data_dir: &Path, session: &Session) {
    let _ = fs::create_dir_all(data_dir);
    if let Ok(text) = serde_json::to_string_pretty(session) {
        let _ = fs::write(data_dir.join("session.json"), text);
    }
}

pub fn clear_session(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join("session.json"));
    let _ = fs::remove_file(data_dir.join("addons.json"));
}

pub fn load_addons(data_dir: &Path) -> Vec<Addon> {
    fs::read_to_string(data_dir.join("addons.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_addons(data_dir: &Path, addons: &[Addon]) {
    let _ = fs::create_dir_all(data_dir);
    if let Ok(text) = serde_json::to_string(addons) {
        let _ = fs::write(data_dir.join("addons.json"), text);
    }
}

pub fn load_library(path: &Path) -> Vec<LibraryItem> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_library(path: &Path, items: &[LibraryItem]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string(items) {
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(tmp, path);
        }
    }
}

// ---- Auth ----

pub fn login_email(email: &str, password: &str) -> Result<Session, String> {
    let v = post_json(
        &format!("{STREMIO_API}/api/login"),
        &json!({ "email": email, "password": password }),
    )?;
    if let Some(err) = v.get("error").and_then(|e| e.get("message")).and_then(Value::as_str) {
        return Err(err.to_string());
    }
    let res = v.get("result").ok_or_else(|| "missing login result".to_string())?;
    let auth_key = res
        .get("authKey")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing authKey".to_string())?
        .to_string();
    let user = res.get("user");
    let u_email = user
        .and_then(|u| u.get("email"))
        .and_then(Value::as_str)
        .unwrap_or(email)
        .to_string();
    let user_id = user
        .and_then(|u| u.get("_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(Session {
        auth_key,
        email: u_email,
        user_id,
    })
}

pub fn create_link_code() -> Result<LinkCode, String> {
    let raw = get_text(&format!("{STREMIO_LINK_API}/api/create"))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let code = v
        .get("result")
        .and_then(|r| r.get("code"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing link code".to_string())?
        .to_string();
    let url = format!("{STREMIO_LINK_API}/{code}");
    Ok(LinkCode { code, url })
}

pub fn poll_link_code(code: &str) -> Result<Option<Session>, String> {
    let raw = get_text(&format!(
        "{STREMIO_LINK_API}/api/read?code={}",
        url_encode(code)
    ))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let Some(ak) = v
        .get("result")
        .and_then(|r| r.get("authKey"))
        .and_then(Value::as_str)
    else {
        return Ok(None);
    };
    get_user(ak).map(Some)
}

pub fn get_user(auth_key: &str) -> Result<Session, String> {
    let v = post_json(
        &format!("{STREMIO_API}/api/getUser"),
        &json!({ "authKey": auth_key }),
    )?;
    let res = v.get("result").ok_or_else(|| "invalid session".to_string())?;
    Ok(Session {
        auth_key: auth_key.to_string(),
        email: res
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        user_id: res
            .get("_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

pub fn logout(auth_key: &str) {
    let _ = post_json(
        &format!("{STREMIO_API}/api/logout"),
        &json!({ "authKey": auth_key }),
    );
}

// ---- Addons ----

pub fn fetch_addons(auth_key: &str) -> Result<Vec<Addon>, String> {
    let v = post_json(
        &format!("{STREMIO_API}/api/addonCollectionGet"),
        &json!({ "authKey": auth_key, "update": true }),
    )?;
    let arr = v
        .get("result")
        .and_then(|r| r.get("addons"))
        .and_then(Value::as_array)
        .ok_or_else(|| "missing addons".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        if let Ok(addon) = serde_json::from_value::<Addon>(entry.clone()) {
            if !addon.transport_url.is_empty() {
                out.push(addon);
            }
        }
    }
    Ok(out)
}

pub fn addon_base_url(transport_url: &str) -> &str {
    transport_url
        .strip_suffix("/manifest.json")
        .unwrap_or(transport_url)
        .trim_end_matches('/')
}

pub fn addon_supports_resource(addon: &Addon, resource: &str) -> bool {
    addon.manifest.resources.iter().any(|r| {
        r.as_str() == Some(resource)
            || r.get("name").and_then(Value::as_str) == Some(resource)
    })
}

pub fn stream_addon_names(addons: &[Addon]) -> Vec<String> {
    addons
        .iter()
        .filter(|a| addon_supports_resource(a, "stream"))
        .map(|a| a.manifest.name.clone())
        .filter(|n| !n.is_empty())
        .collect()
}

fn clean_ui_label(s: &str) -> String {
    // Strip emojis / private-use / unsupported dingbat glyphs that render as broken boxes in Inter.
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let cp = ch as u32;
        if cp >= 0x1F000 || (0x2600..=0x27BF).contains(&cp) || cp == 0xFE0F || cp == 0x200D {
            continue;
        }
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn classify_catalog_category(media_type: &str, addon_name: &str, cat_name: &str, cat_id: &str) -> String {
    let low_t = media_type.to_ascii_lowercase();
    if low_t == "anime" {
        return "anime".into();
    }
    let combined = format!(
        "{} {} {}",
        addon_name.to_ascii_lowercase(),
        cat_name.to_ascii_lowercase(),
        cat_id.to_ascii_lowercase()
    );
    if combined.contains("anime") || combined.contains("kitsu") || combined.contains("anslayer") {
        return "anime".into();
    }
    if low_t == "movie" {
        "movie".into()
    } else {
        "series".into()
    }
}

fn collect_addon_catalogs(addons: &[Addon], max_count: usize, include_type_suffix: bool) -> Vec<CatalogDef> {
    let mut out = Vec::new();
    for (ai, ad) in addons.iter().enumerate() {
        let base = addon_base_url(&ad.transport_url);
        for (ci, cat) in ad.manifest.catalogs.iter().enumerate() {
            if cat.media_type.is_empty() || cat.id.is_empty() {
                continue;
            }
            // Skip catalogs that strictly require search or external ids.
            let requires_extra = cat
                .extra
                .iter()
                .any(|e| e.is_required && e.name != "genre");
            if requires_extra {
                continue;
            }
            let cat_name = clean_ui_label(&cat.name);
            let addon_name = clean_ui_label(&ad.manifest.name);
            // Skip placeholder/empty upcoming catalogs
            if cat_name.to_ascii_lowercase().contains("no media") {
                continue;
            }
            let category = classify_catalog_category(&cat.media_type, &addon_name, &cat_name, &cat.id);
            let type_lb = match category.as_str() {
                "movie" => "Movies",
                "anime" => "Anime",
                _ => "Series",
            };
            let title = if cat_name.is_empty() {
                if addon_name.is_empty() {
                    type_lb.to_string()
                } else {
                    addon_name
                }
            } else if include_type_suffix && !cat_name.to_ascii_lowercase().contains(&type_lb.to_ascii_lowercase()) {
                format!("{cat_name} · {type_lb}")
            } else {
                cat_name
            };
            let genres = cat
                .extra
                .iter()
                .find(|e| e.name == "genre")
                .map(|e| e.options.clone())
                .filter(|g| !g.is_empty())
                .unwrap_or_else(|| cat.genres.clone());
            let supports_skip = cat.extra.iter().any(|e| e.name == "skip")
                || cat.extra_supported.iter().any(|s| s == "skip");
            let base_path = format!(
                "{base}/catalog/{}/{}",
                url_encode(&cat.media_type),
                url_encode(&cat.id)
            );
            out.push(CatalogDef {
                key: format!("a{ai}_{ci}"),
                title,
                media_type: cat.media_type.clone(),
                category,
                base_path,
                genres,
                supports_skip,
            });
            if out.len() >= max_count {
                return out;
            }
        }
    }
    if out.is_empty() {
        for (key, title, mtype, cid) in [
            ("cin_m_top", "Popular · Movies", "movie", "top"),
            ("cin_s_top", "Popular · Series", "series", "top"),
            ("cin_m_ir", "Top Rated · Movies", "movie", "imdbRating"),
            ("cin_s_ir", "Top Rated · Series", "series", "imdbRating"),
        ] {
            out.push(CatalogDef {
                key: key.into(),
                title: title.into(),
                media_type: mtype.into(),
                category: mtype.into(),
                base_path: format!("{CINEMETA}/catalog/{mtype}/{cid}"),
                genres: default_genres(),
                supports_skip: true,
            });
        }
    }
    out
}

pub fn build_home_catalogs(addons: &[Addon]) -> Vec<CatalogDef> {
    collect_addon_catalogs(addons, 8, true)
}

pub fn build_discover_catalogs(addons: &[Addon]) -> Vec<CatalogDef> {
    let mut out = collect_addon_catalogs(addons, 48, false);
    for d in &mut out {
        if d.genres.is_empty() {
            d.genres = default_genres();
        }
    }
    out
}

fn default_genres() -> Vec<String> {
    [
        "Action",
        "Adventure",
        "Animation",
        "Comedy",
        "Crime",
        "Drama",
        "Fantasy",
        "Horror",
        "Mystery",
        "Sci-Fi",
        "Thriller",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

// ---- 2-Way Library Sync (Main Profile Only) ----

pub fn merge_library_lists(local: Vec<LibraryItem>, remote: Vec<LibraryItem>) -> Vec<LibraryItem> {
    let mut map: HashMap<String, LibraryItem> = HashMap::with_capacity(local.len() + remote.len());
    for item in local {
        if !item.id.is_empty() {
            map.insert(item.id.clone(), item);
        }
    }
    for r in remote {
        if r.id.is_empty() {
            continue;
        }
        match map.get(&r.id) {
            Some(l) if parse_iso_ms(&l.mtime) >= parse_iso_ms(&r.mtime) => {}
            _ => {
                map.insert(r.id.clone(), r);
            }
        }
    }
    let mut out: Vec<LibraryItem> = map.into_values().collect();
    out.sort_by_key(|item| std::cmp::Reverse(parse_iso_ms(&item.mtime)));
    out
}

pub fn sync_library_two_way(
    auth_key: &str,
    local: Vec<LibraryItem>,
) -> Result<Vec<LibraryItem>, String> {
    let meta_v = post_json(
        &format!("{STREMIO_API}/api/datastoreMeta"),
        &json!({ "authKey": auth_key, "collection": "libraryItem" }),
    )?;
    let rows = meta_v
        .get("result")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing datastoreMeta result".to_string())?;

    let mut local_map: HashMap<String, LibraryItem> = local
        .into_iter()
        .filter(|i| !i.id.is_empty())
        .map(|i| (i.id.clone(), i))
        .collect();
    let mut remote_mtimes: HashMap<String, i64> = HashMap::with_capacity(rows.len());
    let mut want_ids: Vec<(String, i64)> = Vec::new();

    for row in rows {
        let Some(arr) = row.as_array() else { continue };
        let Some(id) = arr.first().and_then(Value::as_str) else { continue };
        let mt = match arr.get(1) {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
            Some(Value::String(s)) => parse_iso_ms(s),
            _ => 0,
        };
        remote_mtimes.insert(id.to_string(), mt);
        let need = match local_map.get(id) {
            None => true,
            Some(loc) => parse_iso_ms(&loc.mtime) < mt,
        };
        if need {
            want_ids.push((id.to_string(), mt));
        }
    }

    // Push locally newer items (up to 100 per sync).
    let mut push: Vec<Value> = Vec::new();
    for item in local_map.values() {
        if item.media_type == "other" {
            continue;
        }
        let newer = match remote_mtimes.get(&item.id) {
            Some(&rm) => parse_iso_ms(&item.mtime) > rm,
            None => !item.removed || item.temp,
        };
        if newer && push.len() < 100 {
            if let Ok(val) = serde_json::to_value(item) {
                push.push(val);
            }
        }
    }
    if !push.is_empty() {
        let _ = post_json(
            &format!("{STREMIO_API}/api/datastorePut"),
            &json!({ "authKey": auth_key, "collection": "libraryItem", "changes": push }),
        );
    }

    // Pull newest missing/updated items (up to 500, in chunks of 100).
    want_ids.sort_by_key(|w| std::cmp::Reverse(w.1));
    want_ids.truncate(500);

    let mut pulled = Vec::new();
    for chunk in want_ids.chunks(100) {
        let ids: Vec<&str> = chunk.iter().map(|(id, _)| id.as_str()).collect();
        if let Ok(resp) = post_json(
            &format!("{STREMIO_API}/api/datastoreGet"),
            &json!({
                "authKey": auth_key,
                "collection": "libraryItem",
                "ids": ids,
                "all": false
            }),
        ) {
            if let Some(arr) = resp.get("result").and_then(Value::as_array) {
                for entry in arr {
                    if let Ok(item) = serde_json::from_value::<LibraryItem>(entry.clone()) {
                        pulled.push(item);
                    }
                }
            }
        }
    }

    let local_vec: Vec<LibraryItem> = local_map.drain().map(|(_, v)| v).collect();
    Ok(merge_library_lists(local_vec, pulled))
}

pub fn push_library_item(auth_key: &str, item: &LibraryItem) {
    if let Ok(val) = serde_json::to_value(item) {
        let _ = post_json(
            &format!("{STREMIO_API}/api/datastorePut"),
            &json!({
                "authKey": auth_key,
                "collection": "libraryItem",
                "changes": [val]
            }),
        );
    }
}

pub fn dismiss_continue_watching(item: &mut LibraryItem) {
    let now = now_iso();
    item.state.time_offset = 0;
    item.state.no_notif = true;
    item.state.last_watched = now.clone();
    item.mtime = now;
}

// ---- Catalog, Meta & Search Parsing ----

pub fn parse_media_item(m: &Value, default_type: &str) -> Option<MediaItem> {
    let id = m
        .get("id")
        .or_else(|| m.get("_id"))
        .and_then(Value::as_str)?
        .to_string();
    if id.is_empty() {
        return None;
    }
    let name = m.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let media_type = m
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(default_type)
        .to_string();
    let poster = m.get("poster").and_then(Value::as_str).unwrap_or("").to_string();
    let background = m
        .get("background")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let logo = m.get("logo").and_then(Value::as_str).unwrap_or("").to_string();
    let description = m
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let imdb_rating = match m.get("imdbRating") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => format!("{:.1}", n.as_f64().unwrap_or(0.0)),
        _ => String::new(),
    };
    let year = m
        .get("releaseInfo")
        .and_then(Value::as_str)
        .map(String::from)
        .or_else(|| {
            m.get("year").map(|y| match y {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
        })
        .unwrap_or_default();
    let runtime = m.get("runtime").and_then(Value::as_str).unwrap_or("").to_string();

    Some(MediaItem {
        id,
        media_type,
        name,
        poster,
        background,
        logo,
        description,
        imdb_rating,
        year,
        runtime,
        drop_day: String::new(),
        ongoing: false,
    })
}

pub fn fetch_catalog(url: &str, media_type: &str) -> Result<Vec<MediaItem>, String> {
    let raw = get_text(url)?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let metas = v
        .get("metas")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing metas".to_string())?;
    Ok(metas
        .iter()
        .filter_map(|m| parse_media_item(m, media_type))
        .collect())
}

pub fn fetch_meta(addons: &[Addon], media_type: &str, id: &str) -> Result<MetaDetail, String> {
    let mut bases: Vec<String> = addons
        .iter()
        .filter(|a| addon_supports_resource(a, "meta"))
        .filter(|a| {
            a.manifest.id_prefixes.is_empty()
                || a.manifest.id_prefixes.iter().any(|p| id.starts_with(p.as_str()))
        })
        .map(|a| addon_base_url(&a.transport_url).to_string())
        .collect();
    if id.starts_with("tt") && !bases.iter().any(|b| b == CINEMETA) {
        bases.push(CINEMETA.to_string());
    }
    if id.starts_with("kitsu:") && !bases.iter().any(|b| b.contains("kitsu")) {
        bases.push("https://anime-kitsu.strem.fun".to_string());
    }
    if bases.is_empty() {
        bases.push(CINEMETA.to_string());
    }
    let path = format!("/meta/{}/{}.json", url_encode(media_type), url_encode(id));
    for base in bases {
        let url = format!("{base}{path}");
        if let Ok(raw) = get_text(&url) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(m) = v.get("meta") {
                    if let Some(item) = parse_media_item(m, media_type) {
                        let status = m
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let language = m
                            .get("language")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let country = m
                            .get("country")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let genres = m
                            .get("genres")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .map(String::from)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let trailer_yt = m
                            .get("trailers")
                            .and_then(Value::as_array)
                            .and_then(|arr| arr.first())
                            .and_then(|t| t.get("source"))
                            .and_then(Value::as_str)
                            .map(String::from);
                        let episodes = m
                            .get("videos")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|ep| {
                                        let eid = ep.get("id").and_then(Value::as_str)?.to_string();
                                        let title = ep
                                            .get("title")
                                            .or_else(|| ep.get("name"))
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let season = ep
                                            .get("season")
                                            .and_then(Value::as_i64)
                                            .unwrap_or(1)
                                            as i32;
                                        let episode = ep
                                            .get("episode")
                                            .or_else(|| ep.get("number"))
                                            .and_then(Value::as_i64)
                                            .unwrap_or(0)
                                            as i32;
                                        let thumbnail = ep
                                            .get("thumbnail")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let overview = ep
                                            .get("overview")
                                            .or_else(|| ep.get("description"))
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let released = ep
                                            .get("released")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let released_epoch = parse_iso_ms(&released) / 1000;
                                        Some(Episode {
                                            id: eid,
                                            title,
                                            season,
                                            episode,
                                            thumbnail,
                                            overview,
                                            released,
                                            released_epoch,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();

                        return Ok(MetaDetail {
                            item,
                            status,
                            language,
                            country,
                            genres,
                            episodes,
                            trailer_yt,
                        });
                    }
                }
            }
        }
    }
    Err(format!("meta not found for {id}"))
}

pub fn search_imdb_and_addons(addons: &[Addon], query: &str) -> Vec<MediaItem> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // 1. Instant Cinemeta movie + series search (always includes IMDb ratings).
    let enc = url_encode(q);
    let mut urls: Vec<(String, String)> = Vec::new();
    for ad in addons {
        let base = addon_base_url(&ad.transport_url);
        for cat in &ad.manifest.catalogs {
            let can_search = cat.extra.iter().any(|e| e.name == "search");
            if can_search && !cat.media_type.is_empty() && !cat.id.is_empty() {
                let u = format!(
                    "{base}/catalog/{}/{}/search={enc}.json",
                    url_encode(&cat.media_type),
                    url_encode(&cat.id)
                );
                urls.push((u, cat.media_type.clone()));
                if urls.len() >= 4 {
                    break;
                }
            }
        }
        if urls.len() >= 4 {
            break;
        }
    }
    if urls.is_empty() {
        urls.push((
            format!("{CINEMETA}/catalog/movie/top/search={enc}.json"),
            "movie".into(),
        ));
        urls.push((
            format!("{CINEMETA}/catalog/series/top/search={enc}.json"),
            "series".into(),
        ));
    }

    for (url, mtype) in urls {
        if let Ok(items) = fetch_catalog(&url, &mtype) {
            for it in items {
                if seen.insert(it.id.clone()) {
                    results.push(it);
                    if results.len() >= 24 {
                        return results;
                    }
                }
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_roundtrip_and_merge() {
        let ms = parse_iso_ms("2026-11-29T15:00:00.000Z");
        assert!(ms > 1_700_000_000_000);
        assert_eq!(epoch_to_iso(ms / 1000), "2026-11-29T15:00:00.000Z");

        let mut old = LibraryItem {
            id: "tt1".into(),
            name: "Dexter".into(),
            mtime: "2026-11-28T10:00:00.000Z".into(),
            ..Default::default()
        };
        let newer = LibraryItem {
            id: "tt1".into(),
            name: "Dexter".into(),
            mtime: "2026-11-29T12:00:00.000Z".into(),
            ..Default::default()
        };
        let merged = merge_library_lists(vec![old.clone()], vec![newer]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].mtime, "2026-11-29T12:00:00.000Z");

        old.state.time_offset = 500_000;
        dismiss_continue_watching(&mut old);
        assert_eq!(old.state.time_offset, 0);
    }

    #[test]
    fn catalog_url_builder() {
        let def = CatalogDef {
            key: "k".into(),
            title: "Popular".into(),
            media_type: "series".into(),
            category: "series".into(),
            base_path: "https://v3-cinemeta.strem.io/catalog/series/top".into(),
            genres: vec!["Sci-Fi".into()],
            supports_skip: true,
        };
        assert_eq!(
            def.build_url(None, 0),
            "https://v3-cinemeta.strem.io/catalog/series/top.json"
        );
        assert_eq!(
            def.build_url(Some("Sci-Fi"), 20),
            "https://v3-cinemeta.strem.io/catalog/series/top/genre=Sci-Fi&skip=20.json"
        );
    }

    #[test]
    fn addon_manifest_deserializes_null_fields() {
        let raw = r#"{
            "transportUrl": "https://torrentio.strem.fun/manifest.json",
            "manifest": {
                "id": "com.stremio.torrentio.addon",
                "name": "Torrentio",
                "version": null,
                "types": ["movie", "series"],
                "resources": ["stream"],
                "idPrefixes": ["tt", "kitsu"],
                "catalogs": [
                    {
                        "type": "series",
                        "id": "top",
                        "name": null,
                        "genres": null,
                        "extra": [
                            { "name": "genre", "isRequired": null, "options": null }
                        ]
                    }
                ]
            }
        }"#;
        let addon: Addon = serde_json::from_str(raw).expect("null fields must deserialize cleanly");
        assert_eq!(addon.manifest.name, "Torrentio");
        assert!(addon.manifest.version.is_empty());
        assert_eq!(addon.manifest.id_prefixes, vec!["tt", "kitsu"]);
        assert_eq!(addon.manifest.catalogs.len(), 1);
        assert!(addon.manifest.catalogs[0].extra[0].options.is_empty());
        assert!(addon_supports_resource(&addon, "stream"));
    }
}
