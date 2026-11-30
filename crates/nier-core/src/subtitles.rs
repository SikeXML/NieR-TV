//! Universal plain-text subtitle parser (.srt, .vtt with cue settings/STYLE blocks, .ass stripped to clean text),
//! UTF-8 / UTF-16 / Windows-1256 Arabic decoding, Stremio addon subtitle fetch, language grouping, and manual on-demand sync.

use crate::http::{get_bytes, get_text, url_encode};
use crate::models::Addon;
use crate::orig_lang::canonical_lang;
use crate::stremio::{addon_base_url, addon_supports_resource};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone)]
pub struct SubCue {
    pub start_s: f64,
    pub end_s: f64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RemoteSub {
    /// Canonical ISO-639-2 code (e.g. "ara", "eng") or raw code if unknown.
    pub lang: String,
    /// Human-readable language name (e.g. "Arabic", "English").
    pub lang_name: String,
    pub url: String,
    /// Short human label for the player track list (e.g. "Community Subtitles · #1").
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct SubLangGroup {
    pub lang_code: String,
    pub lang_name: String,
    pub embedded_indices: Vec<usize>, // indices into snap.text_tracks
    pub remote_indices: Vec<usize>,   // indices into app.player_remote_subs
}

impl SubLangGroup {
    pub fn total_count(&self) -> usize {
        self.embedded_indices.len() + self.remote_indices.len()
    }
}

pub fn lang_display_name(raw: &str) -> String {
    let c = canonical_lang(raw);
    let key = if c.is_empty() {
        raw.trim().to_ascii_lowercase()
    } else {
        c.to_string()
    };
    match key.as_str() {
        "ara" | "ar" => "Arabic".into(),
        "eng" | "en" => "English".into(),
        "fre" | "fra" | "fr" => "French".into(),
        "spa" | "es" => "Spanish".into(),
        "ger" | "deu" | "de" => "German".into(),
        "ita" | "it" => "Italian".into(),
        "por" | "pob" | "pt" => "Portuguese".into(),
        "jpn" | "ja" => "Japanese".into(),
        "kor" | "ko" => "Korean".into(),
        "zho" | "chi" | "zh" => "Chinese".into(),
        "tur" | "tr" => "Turkish".into(),
        "rus" | "ru" => "Russian".into(),
        "hin" | "hi" => "Hindi".into(),
        "nld" | "dut" | "nl" => "Dutch".into(),
        "pol" | "pl" => "Polish".into(),
        "swe" | "sv" => "Swedish".into(),
        "nor" | "nb" | "no" => "Norwegian".into(),
        "dan" | "da" => "Danish".into(),
        "fin" | "fi" => "Finnish".into(),
        "heb" | "he" => "Hebrew".into(),
        "per" | "fas" | "fa" => "Persian".into(),
        "ind" | "id" => "Indonesian".into(),
        "ukr" | "uk" => "Ukrainian".into(),
        "ron" | "rum" | "ro" => "Romanian".into(),
        "hun" | "hu" => "Hungarian".into(),
        "ell" | "gre" | "el" => "Greek".into(),
        "ces" | "cze" | "cs" => "Czech".into(),
        "slk" | "slo" | "sk" => "Slovak".into(),
        "bul" | "bg" => "Bulgarian".into(),
        "hrv" | "hr" => "Croatian".into(),
        "srp" | "sr" => "Serbian".into(),
        "vie" | "vi" => "Vietnamese".into(),
        "tha" | "th" => "Thai".into(),
        "msa" | "may" | "ms" => "Malay".into(),
        "" => "Unknown".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Unknown".into(),
            }
        }
    }
}

pub fn normalize_sub_lang(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "und".into();
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "pob" || low == "pt-br" || low == "pt_br" {
        return "por".into();
    }
    let c = canonical_lang(trimmed);
    if !c.is_empty() {
        c.to_string()
    } else {
        low
    }
}

/// Groups embedded & remote subtitles by language, sorted with:
/// 1) User's preferred language first (if present)
/// 2) English second (if present and not preferred)
/// 3) All other languages sorted alphabetically.
pub fn group_subtitles_by_language(
    embedded_langs: &[&str],
    remote: &[RemoteSub],
    preferred_lang: &str,
) -> Vec<SubLangGroup> {
    let mut map: BTreeMap<String, SubLangGroup> = BTreeMap::new();

    for (i, &lang_raw) in embedded_langs.iter().enumerate() {
        let code = normalize_sub_lang(lang_raw);
        let name = if code == "und" {
            "Embedded".to_string()
        } else {
            lang_display_name(&code)
        };
        map.entry(code.clone())
            .or_insert_with(|| SubLangGroup {
                lang_code: code,
                lang_name: name,
                embedded_indices: Vec::new(),
                remote_indices: Vec::new(),
            })
            .embedded_indices
            .push(i);
    }

    for (i, rs) in remote.iter().enumerate() {
        let code = normalize_sub_lang(&rs.lang);
        let name = if rs.lang_name.is_empty() {
            lang_display_name(&code)
        } else {
            rs.lang_name.clone()
        };
        map.entry(code.clone())
            .or_insert_with(|| SubLangGroup {
                lang_code: code,
                lang_name: name,
                embedded_indices: Vec::new(),
                remote_indices: Vec::new(),
            })
            .remote_indices
            .push(i);
    }

    let pref = normalize_sub_lang(preferred_lang);
    let mut groups: Vec<SubLangGroup> = map.into_values().collect();
    groups.sort_by(|a, b| {
        let rank = |g: &SubLangGroup| -> u8 {
            if !preferred_lang.is_empty() && g.lang_code == pref {
                0
            } else if g.lang_code == "eng" {
                1
            } else if g.lang_code == "und" {
                3
            } else {
                2
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.lang_name.cmp(&b.lang_name))
    });
    groups
}

pub fn fetch_addon_subtitles(addons: &[Addon], media_type: &str, video_id: &str) -> Vec<RemoteSub> {
    let mut out = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut bases: Vec<(String, String)> = addons
        .iter()
        .filter(|a| addon_supports_resource(a, "subtitles"))
        .map(|a| (a.manifest.name.clone(), addon_base_url(&a.transport_url).to_string()))
        .collect();
    if bases.is_empty() {
        bases.push(("OpenSubtitles".into(), "https://opensubtitles-v3.strem.io".into()));
    }
    let path = format!("/subtitles/{}/{}.json", url_encode(media_type), url_encode(video_id));
    for (name, base) in bases {
        let Ok(raw) = get_text(&format!("{base}{path}")) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(arr) = v.get("subtitles").and_then(Value::as_array) else { continue };
        let mut per_lang_counter: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for s in arr {
            let Some(url) = s.get("url").and_then(Value::as_str) else { continue };
            if url.is_empty() || !seen_urls.insert(url.to_string()) {
                continue;
            }
            let lang_raw = s.get("lang").and_then(Value::as_str).unwrap_or("");
            let lang = normalize_sub_lang(lang_raw);
            let lang_name = lang_display_name(&lang);
            let num = per_lang_counter
                .entry(lang.clone())
                .and_modify(|n| *n += 1)
                .or_insert(1);
            let short_addon = name
                .replace("Stremio ", "")
                .replace(" Subtitles", "")
                .trim()
                .to_string();
            let addon_lb = if short_addon.is_empty() {
                name.clone()
            } else {
                short_addon
            };
            let release = s
                .get("releaseGroup")
                .or_else(|| s.get("subtitleFileName"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let label = if !release.is_empty() && release.len() <= 24 {
                format!("{addon_lb} · {release}")
            } else {
                format!("{addon_lb} · #{num}")
            };
            out.push(RemoteSub {
                lang,
                lang_name,
                url: url.to_string(),
                label,
            });
        }
    }
    out
}

pub fn download_and_parse(url: &str, lang_hint: &str) -> Result<Vec<SubCue>, String> {
    let bytes = get_bytes(url, 4 * 1024 * 1024)?;
    let text = decode_subtitle_bytes(&bytes, lang_hint);
    Ok(parse_subtitles(&text))
}

/// Decodes UTF-8 (with BOM strip), UTF-16 LE/BE, or falls back cleanly to Windows-1256 (Arabic) / Latin-1.
pub fn decode_subtitle_bytes(bytes: &[u8], lang_hint: &str) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 4 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 4 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(slice) {
        return s.to_string();
    }
    if canonical_lang(lang_hint) == "ara" || normalize_sub_lang(lang_hint) == "ara" {
        return decode_cp1256(slice);
    }
    slice.iter().map(|&b| b as char).collect()
}

fn decode_cp1256(bytes: &[u8]) -> String {
    // Standard Windows-1256 high-byte mapping (0x80..=0xFF) for legacy Arabic .srt files.
    const CP1256: [char; 128] = [
        '\u{20AC}', '\u{067E}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{02C6}', '\u{2030}', '\u{0679}', '\u{2039}', '\u{0152}', '\u{0686}', '\u{0698}', '\u{0688}',
        '\u{06AF}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
        '\u{06A9}', '\u{2122}', '\u{0691}', '\u{203A}', '\u{0153}', '\u{200C}', '\u{200D}', '\u{06BA}',
        '\u{00A0}', '\u{060C}', '\u{00A2}', '\u{00A3}', '\u{00A4}', '\u{00A5}', '\u{00A6}', '\u{00A7}',
        '\u{00A8}', '\u{00A9}', '\u{06BE}', '\u{00AB}', '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{00AF}',
        '\u{00B0}', '\u{00B1}', '\u{00B2}', '\u{00B3}', '\u{00B4}', '\u{00B5}', '\u{00B6}', '\u{00B7}',
        '\u{00B8}', '\u{00B9}', '\u{061B}', '\u{00BB}', '\u{00BC}', '\u{00BD}', '\u{00BE}', '\u{061F}',
        '\u{06C1}', '\u{0621}', '\u{0622}', '\u{0623}', '\u{0624}', '\u{0625}', '\u{0626}', '\u{0627}',
        '\u{0628}', '\u{0629}', '\u{062A}', '\u{062B}', '\u{062C}', '\u{062D}', '\u{062E}', '\u{062F}',
        '\u{0630}', '\u{0631}', '\u{0632}', '\u{0633}', '\u{0634}', '\u{0635}', '\u{0636}', '\u{0637}',
        '\u{0638}', '\u{0639}', '\u{063A}', '\u{0640}', '\u{0641}', '\u{0642}', '\u{0643}', '\u{0644}',
        '\u{0645}', '\u{0646}', '\u{0647}', '\u{0648}', '\u{0649}', '\u{064A}', '\u{064B}', '\u{064C}',
        '\u{064D}', '\u{064E}', '\u{064F}', '\u{0650}', '\u{0651}', '\u{0652}', '\u{00EE}', '\u{00EF}',
        '\u{0654}', '\u{0655}', '\u{0656}', '\u{0657}', '\u{0658}', '\u{0659}', '\u{065A}', '\u{065B}',
        '\u{065C}', '\u{065D}', '\u{065E}', '\u{065F}', '\u{00FC}', '\u{200E}', '\u{200F}', '\u{06D2}',
    ];
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(CP1256[(b - 0x80) as usize]);
        }
    }
    out
}

pub fn parse_subtitles(raw: &str) -> Vec<SubCue> {
    if raw.contains("[Events]") && raw.contains("Dialogue:") {
        parse_ass(raw)
    } else {
        parse_srt_vtt(raw)
    }
}

/// Extracts ONLY the first whitespace-separated timestamp token before splitting on `:`,
/// so WebVTT cue settings (`00:00:05.650 line:90.0% align:center`) parse cleanly 100% of the time!
fn parse_timestamp(s: &str) -> Option<f64> {
    let token = s.split_whitespace().next()?.trim().replace(',', ".");
    let parts: Vec<&str> = token.split(':').collect();
    match parts.len() {
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let sec: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let sec: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Line-by-line SRT & WebVTT parser (handles STYLE/NOTE blocks, whitespace blank lines, VTT settings, HTML entities).
fn parse_srt_vtt(raw: &str) -> Vec<SubCue> {
    let mut cues = Vec::new();
    let norm = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = norm.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some((lhs, rhs)) = trimmed.split_once("-->") {
            if let (Some(start_s), Some(end_s)) = (parse_timestamp(lhs), parse_timestamp(rhs)) {
                i += 1;
                let mut text_lines = Vec::new();
                while i < lines.len() {
                    let cur = lines[i].trim();
                    if cur.is_empty() {
                        i += 1;
                        break;
                    }
                    if cur.contains("-->") {
                        break;
                    }
                    let cleaned = strip_markup_tags(cur);
                    if !cleaned.is_empty() {
                        text_lines.push(cleaned);
                    }
                    i += 1;
                }
                let text = text_lines.join("\n");
                if !text.is_empty() && end_s > start_s {
                    cues.push(SubCue { start_s, end_s, text });
                }
                continue;
            }
        }
        i += 1;
    }

    cues.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    cues
}

fn parse_ass(raw: &str) -> Vec<SubCue> {
    let mut cues = Vec::new();
    for line in raw.lines() {
        let Some(rest) = line.strip_prefix("Dialogue:") else { continue };
        let parts: Vec<&str> = rest.splitn(10, ',').collect();
        if parts.len() < 10 {
            continue;
        }
        let (Some(start_s), Some(end_s)) = (parse_timestamp(parts[1]), parse_timestamp(parts[2]))
        else {
            continue;
        };
        let cleaned = strip_ass_tags(parts[9]);
        if !cleaned.is_empty() && end_s > start_s {
            cues.push(SubCue {
                start_s,
                end_s,
                text: cleaned,
            });
        }
    }
    cues.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    cues
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&lrm;", "")
        .replace("&rlm;", "")
}

fn strip_markup_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_angle = false;
    let mut in_brace = false;
    for ch in s.chars() {
        match ch {
            '<' => in_angle = true,
            '>' => in_angle = false,
            '{' => in_brace = true,
            '}' => in_brace = false,
            // Strip explicit RLE/PDF/LRM/RLM formatting controls so cosmic-text handles clean Unicode BiDi
            '\u{202A}'..='\u{202E}' | '\u{200E}' | '\u{200F}' => {}
            _ if !in_angle && !in_brace => out.push(ch),
            _ => {}
        }
    }
    decode_html_entities(out.trim())
}

fn strip_ass_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_brace = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => in_brace = true,
            '}' => in_brace = false,
            '\\' if !in_brace => match chars.peek().copied() {
                Some('N' | 'n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('h') => {
                    chars.next();
                    out.push(' ');
                }
                _ => out.push(ch),
            },
            '\u{202A}'..='\u{202E}' | '\u{200E}' | '\u{200F}' => {}
            _ if !in_brace => out.push(ch),
            _ => {}
        }
    }
    decode_html_entities(out.trim())
}

pub fn active_subtitle_at(cues: &[SubCue], time_s: f64, offset_s: f64) -> Option<String> {
    let t = time_s + offset_s;
    let idx = cues.partition_point(|c| c.start_s <= t);
    let mut lines = Vec::new();
    let start = idx.saturating_sub(4);
    for c in &cues[start..idx] {
        if t >= c.start_s && t <= c.end_s {
            lines.push(c.text.as_str());
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

/// Manual on-demand subtitle sync: estimates time shift (seconds) by matching cue-start histogram
/// against a reference subtitle (zero CPU/network unless user explicitly clicks Sync in Player).
pub fn estimate_sync_offset(target: &[SubCue], reference: &[SubCue]) -> Option<f64> {
    if target.len() < 15 || reference.len() < 15 {
        return None;
    }
    let mut buckets: std::collections::HashMap<i32, u32> = std::collections::HashMap::new();
    let max_t = target.len().min(300);
    let max_r = reference.len().min(300);
    for tc in &target[..max_t] {
        for rc in &reference[..max_r] {
            let diff = rc.start_s - tc.start_s;
            if diff.abs() <= 30.0 {
                let bin = (diff * 10.0).round() as i32; // 0.1s resolution
                *buckets.entry(bin).or_insert(0) += 1;
            }
        }
    }
    let (best_bin, best_votes) = buckets.into_iter().max_by_key(|&(_, v)| v)?;
    if best_votes < 8 {
        return None;
    }
    Some(best_bin as f64 / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_vtt_with_settings_and_ass_cleanly() {
        let srt = "1\n00:00:01,000 --> 00:00:03,500\n<i>Hello &amp; Hi</i>\n\n2\n00:00:04,000 --> 00:00:06,000\n\u{202B}\u{200F}مرحبا\u{200F}\n";
        let cues = parse_subtitles(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(active_subtitle_at(&cues, 2.0, 0.0).as_deref(), Some("Hello & Hi"));
        assert_eq!(active_subtitle_at(&cues, 5.0, 0.0).as_deref(), Some("مرحبا"));

        // Exact real-world WebVTT from Stremio Community Subtitles Arabic (with STYLE + cue settings!)
        let vtt = "WEBVTT\n\nSTYLE\n::cue(.Default) { color: #ffffff; }\n\n1\n00:00:02.890 --> 00:00:05.650 line:90.0% line-align:end position-align:center\n<v.Default><b>!أهلًا بكم أيها الأتباع الجدد</b></v>\n\n2\n00:00:06.170 --> 00:00:10.530 line:90.0%\n<v.Default><b>سطر أول\nسطر ثاني</b></v>\n";
        let vcues = parse_subtitles(vtt);
        assert_eq!(vcues.len(), 2);
        assert_eq!(
            active_subtitle_at(&vcues, 4.0, 0.0).as_deref(),
            Some("!أهلًا بكم أيها الأتباع الجدد")
        );
        assert_eq!(
            active_subtitle_at(&vcues, 8.0, 0.0).as_deref(),
            Some("سطر أول\nسطر ثاني")
        );

        let ass = "[Events]\nDialogue: 0,0:00:10.00,0:00:12.50,Default,,0,0,0,,{\\an8\\pos(960,80)}Line 1\\NLine 2\n";
        let acues = parse_subtitles(ass);
        assert_eq!(acues.len(), 1);
        assert_eq!(acues[0].text, "Line 1\nLine 2");
    }

    #[test]
    fn groups_and_sorts_subtitles_by_language() {
        let remote = vec![
            RemoteSub { lang: "tur".into(), lang_name: "Turkish".into(), url: "u1".into(), label: "OS #1".into() },
            RemoteSub { lang: "eng".into(), lang_name: "English".into(), url: "u2".into(), label: "OS #1".into() },
            RemoteSub { lang: "ara".into(), lang_name: "Arabic".into(), url: "u3".into(), label: "Comm #1".into() },
            RemoteSub { lang: "ara".into(), lang_name: "Arabic".into(), url: "u4".into(), label: "OS #1".into() },
            RemoteSub { lang: "fre".into(), lang_name: "French".into(), url: "u5".into(), label: "OS #1".into() },
        ];
        let groups = group_subtitles_by_language(&["ar", "ja"], &remote, "ara");
        assert_eq!(groups[0].lang_code, "ara");
        assert_eq!(groups[0].total_count(), 3); // 1 embedded + 2 remote
        assert_eq!(groups[1].lang_code, "eng");
        assert_eq!(groups[2].lang_code, "fre");
        assert_eq!(groups[3].lang_code, "jpn");
        assert_eq!(groups[4].lang_code, "tur");
    }

    #[test]
    fn manual_sync_detects_shift() {
        let ref_cues: Vec<SubCue> = (0..30)
            .map(|i| SubCue {
                start_s: i as f64 * 4.0 + 10.0,
                end_s: i as f64 * 4.0 + 12.0,
                text: "x".into(),
            })
            .collect();
        let shifted: Vec<SubCue> = ref_cues
            .iter()
            .map(|c| SubCue {
                start_s: c.start_s - 2.5,
                end_s: c.end_s - 2.5,
                text: "y".into(),
            })
            .collect();
        let off = estimate_sync_offset(&shifted, &ref_cues).unwrap();
        assert!((off - 2.5).abs() < 0.2);
    }
}
