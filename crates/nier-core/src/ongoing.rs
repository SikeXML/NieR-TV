//! Ongoing show tracking, local-timezone episode drop-day detection, and smart Continue Watching ordering.
//! - Caught-up ongoing shows move to the END of Continue Watching with their weekday badge (e.g. "Mon").
//! - When a new episode drops, the show jumps back to the FRONT with "NEW · E{n}".
//! - Drop-day badges appear ONLY on ongoing shows, never on finished/ended shows.

use crate::anime::local_weekday_from_epoch;
use crate::models::{Episode, LibraryItem, MetaDetail};
use crate::stremio::parse_iso_ms;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct OngoingInfo {
    pub ongoing: bool,
    pub drop_day_long: String,
    pub drop_day_short: String,
    pub latest_aired_video_id: String,
    pub latest_aired_ep: i32,
    pub latest_aired_epoch: i64,
}

#[derive(Debug, Clone)]
pub struct CwCard {
    pub item: LibraryItem,
    pub badge: String,
    pub is_new_drop: bool,
    pub is_caught_up_ongoing: bool,
    pub drop_day_long: String,
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn analyze_ongoing(meta: &MetaDetail, now_secs: i64) -> OngoingInfo {
    let status_low = meta.status.to_ascii_lowercase();
    let explicitly_ended = status_low.contains("ended")
        || status_low.contains("canceled")
        || status_low.contains("cancelled")
        || status_low.contains("finished");

    let mut aired: Vec<&Episode> = meta
        .episodes
        .iter()
        .filter(|e| e.season > 0 && e.released_epoch > 0 && e.released_epoch <= now_secs)
        .collect();
    aired.sort_by_key(|e| e.released_epoch);

    let mut future: Vec<&Episode> = meta
        .episodes
        .iter()
        .filter(|e| e.season > 0 && e.released_epoch > now_secs)
        .collect();
    future.sort_by_key(|e| e.released_epoch);

    let status_continuing = status_low.contains("continuing")
        || status_low.contains("returning")
        || status_low.contains("airing");

    // Consider a show ongoing if not explicitly ended and either has future episodes,
    // status says Continuing/Returning, or aired an episode in the last 21 days.
    let recent_aired = aired
        .last()
        .map(|e| now_secs - e.released_epoch <= 21 * 86_400)
        .unwrap_or(false);
    let ongoing = !explicitly_ended && (status_continuing || !future.is_empty() || recent_aired);

    let (latest_aired_video_id, latest_aired_ep, latest_aired_epoch) = aired
        .last()
        .map(|e| (e.id.clone(), e.episode, e.released_epoch))
        .unwrap_or_default();

    // Only compute drop weekday for ongoing shows (strictly empty on finished shows!).
    let (drop_day_long, drop_day_short) = if ongoing {
        let ref_epoch = future
            .first()
            .map(|e| e.released_epoch)
            .or_else(|| aired.last().map(|e| e.released_epoch))
            .unwrap_or(0);
        let (l, s) = local_weekday_from_epoch(ref_epoch);
        (l.to_string(), s.to_string())
    } else {
        (String::new(), String::new())
    };

    OngoingInfo {
        ongoing,
        drop_day_long,
        drop_day_short,
        latest_aired_video_id,
        latest_aired_ep,
        latest_aired_epoch,
    }
}

/// Builds the Continue Watching row:
/// 1. Front: active in-progress shows/movies + ongoing shows with a NEW dropped episode.
/// 2. End: ongoing shows where user caught up on the latest aired episode (with weekday badge).
///
/// Finished shows that are completed or manually dismissed are omitted.
pub fn build_continue_watching(
    library: &[LibraryItem],
    ongoing_map: &HashMap<String, OngoingInfo>,
) -> Vec<CwCard> {
    let mut front = Vec::new();
    let mut back = Vec::new();

    for item in library {
        if item.media_type == "other" || item.name.is_empty() || (item.removed && !item.temp) {
            continue;
        }
        let info = ongoing_map.get(&item.id);
        let last_watch_secs = parse_iso_ms(&item.state.last_watched) / 1000;

        if let Some(og) = info.filter(|o| o.ongoing) {
            let has_new_drop = !og.latest_aired_video_id.is_empty()
                && !item.state.video_id.is_empty()
                && item.state.video_id != og.latest_aired_video_id
                && og.latest_aired_epoch > last_watch_secs;

            if has_new_drop {
                let badge = if og.latest_aired_ep > 0 {
                    format!("NEW · E{}", og.latest_aired_ep)
                } else {
                    "NEW".into()
                };
                front.push(CwCard {
                    item: item.clone(),
                    badge,
                    is_new_drop: true,
                    is_caught_up_ongoing: false,
                    drop_day_long: og.drop_day_long.clone(),
                });
                continue;
            }

            if item.is_in_progress() {
                front.push(CwCard {
                    item: item.clone(),
                    badge: String::new(),
                    is_new_drop: false,
                    is_caught_up_ongoing: false,
                    drop_day_long: og.drop_day_long.clone(),
                });
                continue;
            }

            // Caught up on latest episode of an ongoing show -> move to END with drop day badge!
            let was_watched = !item.state.video_id.is_empty() && last_watch_secs > 0 && !item.state.no_notif;
            if was_watched {
                back.push(CwCard {
                    item: item.clone(),
                    badge: og.drop_day_short.clone(),
                    is_new_drop: false,
                    is_caught_up_ongoing: true,
                    drop_day_long: og.drop_day_long.clone(),
                });
                continue;
            }
        } else if item.is_in_progress() {
            front.push(CwCard {
                item: item.clone(),
                badge: String::new(),
                is_new_drop: false,
                is_caught_up_ongoing: false,
                drop_day_long: String::new(),
            });
        } else if item.media_type == "series"
            && !item.state.video_id.is_empty()
            && item.state.time_offset > 0
            && last_watch_secs > 0
        {
            // Series where user finished an episode (>96%) and next episode exists (matches Stremio CW!)
            let is_completed_series = info.is_some_and(|og| {
                !og.ongoing && !og.latest_aired_video_id.is_empty() && item.state.video_id == og.latest_aired_video_id
            });
            if !is_completed_series {
                front.push(CwCard {
                    item: item.clone(),
                    badge: String::new(),
                    is_new_drop: false,
                    is_caught_up_ongoing: false,
                    drop_day_long: String::new(),
                });
            }
        }
    }

    // Front: NEW drops first, then most recently watched (_mtime / lastWatched).
    front.sort_by(|a, b| {
        b.is_new_drop.cmp(&a.is_new_drop).then_with(|| {
            let ta = parse_iso_ms(&a.item.state.last_watched).max(parse_iso_ms(&a.item.mtime));
            let tb = parse_iso_ms(&b.item.state.last_watched).max(parse_iso_ms(&b.item.mtime));
            tb.cmp(&ta)
        })
    });
    // Back (caught-up ongoing): most recently watched first.
    back.sort_by(|a, b| {
        let ta = parse_iso_ms(&a.item.state.last_watched).max(parse_iso_ms(&a.item.mtime));
        let tb = parse_iso_ms(&b.item.state.last_watched).max(parse_iso_ms(&b.item.mtime));
        tb.cmp(&ta)
    });

    front.truncate(16);
    back.truncate(8);
    front.extend(back);
    front
}

pub fn now_secs() -> i64 {
    now_epoch_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LibraryState;

    #[test]
    fn ongoing_cw_ordering_and_drop_day() {
        let now = 1_770_000_000i64;
        let finished_meta = MetaDetail {
            status: "Ended".into(),
            episodes: vec![Episode {
                id: "tt1:1:10".into(),
                season: 1,
                episode: 10,
                released_epoch: now - 86_400,
                ..Default::default()
            }],
            ..Default::default()
        };
        let fin = analyze_ongoing(&finished_meta, now);
        assert!(!fin.ongoing);
        assert!(fin.drop_day_long.is_empty());

        let airing_meta = MetaDetail {
            status: "Continuing".into(),
            episodes: vec![
                Episode {
                    id: "tt2:1:8".into(),
                    season: 1,
                    episode: 8,
                    released_epoch: now - 7 * 86_400,
                    ..Default::default()
                },
                Episode {
                    id: "tt2:1:9".into(),
                    season: 1,
                    episode: 9,
                    released_epoch: now - 3600,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let og = analyze_ongoing(&airing_meta, now);
        assert!(og.ongoing);
        assert!(!og.drop_day_short.is_empty());

        let mut map = HashMap::new();
        map.insert("tt_caught".into(), OngoingInfo {
            ongoing: true,
            drop_day_long: "Thursdays".into(),
            drop_day_short: "Thu".into(),
            latest_aired_video_id: "tt_caught:1:6".into(),
            latest_aired_ep: 6,
            latest_aired_epoch: now - 86_400,
        });
        map.insert("tt_new".into(), og);

        let lib = vec![
            LibraryItem {
                id: "tt_caught".into(),
                name: "Caught Up Show".into(),
                state: LibraryState {
                    video_id: "tt_caught:1:6".into(),
                    last_watched: "2026-11-29T10:00:00.000Z".into(),
                    time_offset: 0,
                    duration: 1_400_000,
                    ..Default::default()
                },
                ..Default::default()
            },
            LibraryItem {
                id: "tt_mid".into(),
                name: "In Progress Show".into(),
                state: LibraryState {
                    video_id: "tt_mid:2:2".into(),
                    last_watched: "2026-11-28T10:00:00.000Z".into(),
                    time_offset: 500_000,
                    duration: 1_500_000,
                    ..Default::default()
                },
                ..Default::default()
            },
            LibraryItem {
                id: "tt_new".into(),
                name: "New Drop Show".into(),
                state: LibraryState {
                    video_id: "tt2:1:8".into(),
                    last_watched: "2025-01-01T10:00:00.000Z".into(),
                    time_offset: 0,
                    duration: 1_400_000,
                    ..Default::default()
                },
                ..Default::default()
            },
        ];

        let cw = build_continue_watching(&lib, &map);
        assert_eq!(cw.len(), 3);
        assert_eq!(cw[0].item.id, "tt_new");
        assert_eq!(cw[0].badge, "NEW · E9");
        assert_eq!(cw[1].item.id, "tt_mid");
        assert_eq!(cw[2].item.id, "tt_caught");
        assert!(cw[2].is_caught_up_ongoing);
        assert_eq!(cw[2].badge, "Thu");
    }
}
