//! Screen 7 (Title Detail & Other Shows) + Screen 8 (Streams Drawer).
//! - Detail has strictly 4 buttons ONLY: Play (Hold OK -> Streams), Trailer, Library, Other Shows.
//! - Drop day badge shown ONLY on ongoing shows, never on finished shows.
//! - Other Shows displays pure same-franchise sequels/seasons/movies (zero genre filler).
//! - Strictly 1 focused element per screen.

use crate::pointer::HitAction;
use crate::state::{App, Screen};
use crate::ui;
use nier_core::models::{Episode, StreamItem};
use nier_gfx::palette::{self, Color};
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::{TexTier, TextureCache};
use nier_platform::input::RemoteKey;

fn unique_seasons(app: &App) -> Vec<i32> {
    let mut seasons = Vec::new();
    if let Some(ref m) = app.detail_meta {
        for e in &m.episodes {
            if e.season > 0 && !seasons.contains(&e.season) {
                seasons.push(e.season);
            }
        }
        seasons.sort_unstable();
    }
    seasons
}

fn season_episodes<'a>(app: &'a App, season: i32) -> Vec<&'a Episode> {
    app.detail_meta
        .as_ref()
        .map(|m| m.episodes.iter().filter(|e| e.season == season).collect())
        .unwrap_or_default()
}

fn current_play_target(app: &App) -> (String, String, i32, i32) {
    let seasons = unique_seasons(app);
    if !seasons.is_empty() {
        let s = seasons
            .get(app.detail_season_idx)
            .copied()
            .unwrap_or(seasons[0]);
        let eps = season_episodes(app, s);
        if let Some(ep) = eps.get(app.detail_ep_idx).or_else(|| eps.first()) {
            let label = format!("▶ Play S{}E{}", ep.season, ep.episode);
            return (label, ep.id.clone(), ep.season, ep.episode);
        }
    }
    // While series metadata is still loading, fall back to saved library video_id if present
    if app.detail_item.media_type == "series" {
        if let Some(li) = app.library.iter().find(|l| l.id == app.detail_item.id) {
            if !li.state.video_id.is_empty() {
                return ("▶ Resume".into(), li.state.video_id.clone(), 0, 0);
            }
        }
    }
    ("▶ Play".into(), app.detail_item.id.clone(), 0, 0)
}

pub fn draw_detail(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    let bg = if !app.detail_item.background.is_empty() {
        app.detail_item.background.as_str()
    } else {
        app.detail_item.poster.as_str()
    };
    ui::draw_hero_backdrop(r, tex, bg, &app.detail_item.poster, 640.0);

    // Unified x = 64.0 left margin across title, metadata, synopsis, buttons, seasons, and episodes
    let x = 64.0;
    t.draw_multiline(r, &app.detail_item.name, x, 84.0, 46.0, 960.0, 2, true, palette::INK);
    let two_lines = t.measure_width(&app.detail_item.name, 46.0, true) > 960.0;
    let meta_y = if two_lines { 202.0 } else { 154.0 };

    let rt_and_lang = if !app.detail_orig_lang.is_empty() {
        if app.detail_item.runtime.is_empty() {
            app.detail_orig_lang.to_uppercase()
        } else {
            format!(
                "{}  ·  {}",
                app.detail_item.runtime,
                app.detail_orig_lang.to_uppercase()
            )
        }
    } else {
        app.detail_item.runtime.clone()
    };
    ui::draw_meta_strip(
        r,
        t,
        x,
        meta_y,
        &app.detail_item.imdb_rating,
        &app.detail_item.year,
        &rt_and_lang,
        &app.detail_item.drop_day,
        app.detail_item.ongoing,
    );

    if !app.detail_item.description.is_empty() {
        t.draw_multiline(
            r,
            &app.detail_item.description,
            x,
            meta_y + 52.0,
            23.0,
            820.0,
            2,
            false,
            palette::INK_DIM,
        );
    }

    // Exactly 4 compact action buttons ONLY (Play [Hold OK->Streams], Trailer, Library, Other Shows)
    let (play_lb, _, _, _) = current_play_target(app);
    let lib_lb = if app.is_in_library(&app.detail_item.id) {
        "✓ Library"
    } else {
        "+ Library"
    };
    let btns = [play_lb.as_str(), "Trailer", lib_lb, "Other Shows"];
    let mut bx = x;
    for (i, lb) in btns.iter().enumerate() {
        let bw = (t.measure_width(lb, 22.0, true) + 46.0).max(150.0);
        app.record_hit(bx, 356.0, bw, 52.0, HitAction::DetailBtn(i));
        ui::draw_chamfer_btn(
            r,
            t,
            bx,
            356.0,
            bw,
            52.0,
            lb,
            app.detail_zone == 0 && app.detail_btn_idx == i,
        );
        bx += bw + 16.0;
    }

    // Series Seasons + 4-column Episode cards (omitted cleanly for Movies)
    let seasons = unique_seasons(app);
    if seasons.is_empty() {
        return;
    }

    // Season tabs (quiet underline when selected, solid white ONLY when focused)
    r.fill_rect(x, 514.0, 1792.0, 1.0, palette::LINE);
    let mut sx = x;
    let s_scroll = app.detail_season_idx.saturating_sub(10);
    for (si, &sn) in seasons.iter().enumerate().skip(s_scroll).take(14) {
        let lb = format!("S{sn}");
        let sw = t.measure_width(&lb, 22.0, true) + 30.0;
        if sx + sw > 1864.0 {
            break;
        }
        let sel = si == app.detail_season_idx;
        let foc = app.detail_zone == 1 && sel;
        app.record_hit(sx, 466.0, sw, 48.0, HitAction::DetailSeason(si));
        if foc {
            r.fill_rect(sx, 466.0, sw, 40.0, palette::INK);
            t.draw_centered(r, &lb, sx, 474.0, 22.0, sw, true, palette::INK_INV);
        } else if sel {
            t.draw_centered(r, &lb, sx, 474.0, 22.0, sw, true, palette::INK);
            r.fill_rect(sx, 511.0, sw, 3.0, palette::INK);
        } else {
            t.draw_centered(r, &lb, sx, 474.0, 22.0, sw, false, palette::MUTED);
        }
        sx += sw + 16.0;
    }

    let active_season = seasons
        .get(app.detail_season_idx)
        .copied()
        .unwrap_or(seasons[0]);
    let eps = season_episodes(app, active_season);
    let scroll = app.detail_ep_idx.saturating_sub(2);
    let ew = 424.0;
    let eth = 216.0;
    let cap_h = 80.0;
    let gap = 24.0;
    let ep_fallback = if !app.detail_item.background.is_empty() {
        app.detail_item.background.as_str()
    } else {
        app.detail_item.poster.as_str()
    };

    for vi in 0..4 {
        let ei = scroll + vi;
        let Some(ep) = eps.get(ei) else { break };
        let ex = x + vi as f32 * (ew + gap);
        let ey = 548.0;
        app.record_hit(ex, ey, ew, eth + cap_h, HitAction::DetailEpisode(ei));
        let foc = app.detail_zone == 2 && ei == app.detail_ep_idx;

        r.fill_rect(ex, ey, ew, eth + cap_h, palette::PANEL);
        if let Some(h) = tex.get_or_request_fallback(&ep.thumbnail, ep_fallback, 480) {
            r.draw_texture_cover(h.id, h.w, h.h, ex, ey, ew, eth, 1.0);
        } else {
            r.fill_rect(ex, ey, ew, eth, palette::CARD);
        }
        let tag = format!("E{:02}", ep.episode);
        let tw = t.measure_width(&tag, 18.0, true) + 18.0;
        r.fill_rect(ex + 10.0, ey + 10.0, tw, 28.0, Color::rgba(0x16181B, 0.90));
        t.draw_centered(r, &tag, ex + 10.0, ey + 13.0, 18.0, tw, true, palette::INK);

        r.fill_rect(ex, ey + eth, ew, cap_h, palette::PANEL);
        let ep_title = if ep.title.is_empty() {
            format!("Episode {}", ep.episode)
        } else {
            ep.title.clone()
        };
        t.draw_multiline(
            r,
            &ep_title,
            ex + 14.0,
            ey + eth + 14.0,
            21.0,
            ew - 28.0,
            2,
            foc,
            if foc { palette::INK } else { palette::INK_DIM },
        );

        if foc {
            r.draw_card_focus(ex, ey, ew, eth + cap_h);
        } else {
            r.stroke_rect(ex, ey, ew, eth + cap_h, 1.0, palette::LINE);
        }
    }

    // Lookahead prefetch next 4 episodes ahead so horizontal episode scrolling is instant
    for ei in (scroll + 4)..(scroll + 8).min(eps.len()) {
        tex.prefetch_fallback(&eps[ei].thumbnail, ep_fallback, TexTier::Card);
    }
}

pub fn handle_detail_key(app: &mut App, key: RemoteKey) {
    let seasons = unique_seasons(app);
    let ep_len = if !seasons.is_empty() {
        let s = seasons
            .get(app.detail_season_idx)
            .copied()
            .unwrap_or(seasons[0]);
        season_episodes(app, s).len()
    } else {
        0
    };

    match app.detail_zone {
        0 => match key {
            RemoteKey::Left => app.detail_btn_idx = app.detail_btn_idx.saturating_sub(1),
            RemoteKey::Right => app.detail_btn_idx = (app.detail_btn_idx + 1).min(3),
            RemoteKey::Down => {
                if !seasons.is_empty() {
                    app.detail_zone = 1;
                }
            }
            RemoteKey::Ok => match app.detail_btn_idx {
                0 => {
                    let (_, vid, s, e) = current_play_target(app);
                    let title = if s > 0 {
                        format!("{} · S{:02}E{:02}", app.detail_item.name, s, e)
                    } else {
                        app.detail_item.name.clone()
                    };
                    app.instant_play(title, app.detail_item.media_type.clone(), vid, s, e);
                }
                1 => app.play_trailer_fullscreen(),
                2 => {
                    let it = app.detail_item.clone();
                    app.toggle_in_library(&it);
                }
                _ => app.open_other_shows(),
            },
            RemoteKey::OkHold => {
                // Hold OK on Play opens Streams drawer directly!
                if app.detail_btn_idx == 0 {
                    let (_, vid, s, e) = current_play_target(app);
                    let title = if s > 0 {
                        format!("{} · S{:02}E{:02}", app.detail_item.name, s, e)
                    } else {
                        app.detail_item.name.clone()
                    };
                    app.player_season = s;
                    app.player_episode = e;
                    app.player_media_id = app.detail_item.id.clone();
                    app.open_streams_drawer(title, app.detail_item.media_type.clone(), vid);
                }
            }
            RemoteKey::Back => {
                app.screen = app.return_stack.pop().unwrap_or(Screen::Home);
            }
            _ => {}
        },
        1 => match key {
            RemoteKey::Up => app.detail_zone = 0,
            RemoteKey::Down | RemoteKey::Ok => {
                if ep_len > 0 {
                    app.detail_zone = 2;
                    app.detail_ep_idx = app.detail_ep_idx.min(ep_len - 1);
                }
            }
            RemoteKey::Left => {
                if app.detail_season_idx > 0 {
                    app.detail_season_idx -= 1;
                    app.detail_ep_idx = 0;
                }
            }
            RemoteKey::Right => {
                if app.detail_season_idx + 1 < seasons.len() {
                    app.detail_season_idx += 1;
                    app.detail_ep_idx = 0;
                }
            }
            RemoteKey::Back => app.detail_zone = 0,
            _ => {}
        },
        _ => match key {
            RemoteKey::Up => app.detail_zone = 1,
            RemoteKey::Left => app.detail_ep_idx = app.detail_ep_idx.saturating_sub(1),
            RemoteKey::Right => {
                if app.detail_ep_idx + 1 < ep_len {
                    app.detail_ep_idx += 1;
                }
            }
            RemoteKey::Ok => {
                let (_, vid, s, e) = current_play_target(app);
                let title = format!("{} · S{:02}E{:02}", app.detail_item.name, s, e);
                app.instant_play(title, app.detail_item.media_type.clone(), vid, s, e);
            }
            RemoteKey::OkHold => {
                let (_, vid, s, e) = current_play_target(app);
                let title = format!("{} · S{:02}E{:02}", app.detail_item.name, s, e);
                app.player_season = s;
                app.player_episode = e;
                app.player_media_id = app.detail_item.id.clone();
                app.open_streams_drawer(title, app.detail_item.media_type.clone(), vid);
            }
            RemoteKey::Back => app.detail_zone = 0,
            _ => {}
        },
    }
}

// ======================== OTHER SHOWS (SAME FRANCHISE) ========================

pub fn draw_other_shows(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    let heading = format!("Other Shows  ·  {}", app.detail_item.name);
    t.draw_text(r, &heading, 56.0, 44.0, 30.0, 1400.0, true, palette::INK);
    r.fill_rect(56.0, 92.0, 1808.0, 1.0, palette::LINE);

    if app.other_shows_loading {
        t.draw_text(r, "Loading…", 56.0, 140.0, 24.0, 800.0, false, palette::MUTED);
        return;
    }
    if app.other_shows_items.is_empty() {
        t.draw_text(r, "No related franchise entries found", 56.0, 140.0, 24.0, 800.0, false, palette::MUTED);
        return;
    }

    let cols = 6usize;
    let pw = 276.0;
    let ph = 398.0;
    let gap = 22.0;
    let focus_row = app.other_shows_idx / cols;
    let total_rows = app.other_shows_items.len().div_ceil(cols);
    let start_row = focus_row.min(total_rows.saturating_sub(2));

    for vr in 0..2 {
        let row = start_row + vr;
        for col in 0..cols {
            let idx = row * cols + col;
            let Some(it) = app.other_shows_items.get(idx) else { break };
            let cx = 56.0 + col as f32 * (pw + gap);
            let cy = 128.0 + vr as f32 * (ph + gap);
            app.record_hit(cx, cy, pw, ph, HitAction::OtherShowCard(idx));
            let tag = if !it.imdb_rating.is_empty() {
                it.imdb_rating.clone()
            } else {
                it.year.clone()
            };
            ui::draw_poster_card(
                r,
                t,
                tex,
                cx,
                cy,
                pw,
                ph,
                &it.poster,
                &it.name,
                &tag,
                0.0,
                idx == app.other_shows_idx,
            );
        }
    }
    // Lookahead prefetch next 2 rows of Other Shows
    let pre_start = (start_row + 2) * cols;
    let pre_end = ((start_row + 4) * cols).min(app.other_shows_items.len());
    for it in &app.other_shows_items[pre_start.min(pre_end)..pre_end] {
        tex.prefetch(&it.poster, TexTier::Card);
    }
}

pub fn handle_other_shows_key(app: &mut App, key: RemoteKey) {
    let cols = 6usize;
    match key {
        RemoteKey::Left => app.other_shows_idx = app.other_shows_idx.saturating_sub(1),
        RemoteKey::Right => {
            if app.other_shows_idx + 1 < app.other_shows_items.len() {
                app.other_shows_idx += 1;
            }
        }
        RemoteKey::Up => {
            if app.other_shows_idx >= cols {
                app.other_shows_idx -= cols;
            }
        }
        RemoteKey::Down => {
            if app.other_shows_idx + cols < app.other_shows_items.len() {
                app.other_shows_idx += cols;
            }
        }
        RemoteKey::Ok => {
            if let Some(it) = app.other_shows_items.get(app.other_shows_idx).cloned() {
                app.open_detail(it);
            }
        }
        RemoteKey::Back => {
            app.screen = app.return_stack.pop().unwrap_or(Screen::Detail);
        }
        _ => {}
    }
}

// ======================== SCREEN 8: STREAMS DRAWER ========================

fn stream_addon_tabs(app: &App) -> Vec<String> {
    let mut tabs = vec!["All".to_string()];
    for s in &app.streams_all {
        if !s.addon_name.is_empty() && !tabs.contains(&s.addon_name) {
            tabs.push(s.addon_name.clone());
        }
    }
    tabs
}

fn filtered_streams<'a>(app: &'a App, tabs: &[String]) -> Vec<&'a StreamItem> {
    if app.streams_addon_idx == 0 {
        app.streams_all.iter().collect()
    } else if let Some(name) = tabs.get(app.streams_addon_idx) {
        app.streams_all
            .iter()
            .filter(|s| &s.addon_name == name)
            .collect()
    } else {
        app.streams_all.iter().collect()
    }
}

pub fn draw_streams(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    // Dimmed context on left
    let bg = if !app.detail_item.background.is_empty() {
        app.detail_item.background.as_str()
    } else {
        app.detail_item.poster.as_str()
    };
    ui::draw_hero_backdrop(r, tex, bg, &app.detail_item.poster, 1080.0);
    r.fill_rect(0.0, 0.0, 920.0, 1080.0, Color::rgba(0x16181B, 0.55));
    t.draw_multiline(r, &app.streams_target_title, 64.0, 480.0, 36.0, 800.0, 2, true, palette::INK);

    // Flush right-docked matte drawer (980px wide, sharp 90° edges, 1px quiet left border)
    let dx = 940.0;
    let dw = 980.0;
    app.record_hit(0.0, 0.0, dx, 1080.0, HitAction::Back);
    r.fill_rect(dx, 0.0, dw, 1080.0, palette::PANEL);
    r.fill_rect(dx, 0.0, 1.5, 1080.0, palette::LINE);

    t.draw_text(r, "STREAMS", dx + 40.0, 38.0, 24.0, 300.0, true, palette::INK);

    let tabs = stream_addon_tabs(app);
    let mut tx = dx + 40.0;
    for (i, lb) in tabs.iter().take(6).enumerate() {
        let tw = t.measure_width(lb, 20.0, true) + 26.0;
        app.record_hit(tx, 84.0, tw, 36.0, HitAction::StreamsTab(i));
        ui::draw_tab(
            r,
            t,
            tx,
            84.0,
            tw,
            36.0,
            lb,
            i == app.streams_addon_idx,
            app.streams_zone == 0 && i == app.streams_addon_idx,
        );
        tx += tw + 10.0;
    }
    r.fill_rect(dx + 40.0, 134.0, dw - 80.0, 1.0, palette::LINE);

    let list = filtered_streams(app, &tabs);
    if app.streams_loading {
        t.draw_text(r, "Loading…", dx + 40.0, 168.0, 24.0, 400.0, false, palette::MUTED);
        return;
    }
    if list.is_empty() {
        t.draw_text(r, "No streams found", dx + 40.0, 168.0, 24.0, 400.0, false, palette::MUTED);
        return;
    }

    let focus_idx = app.streams_row_idx.min(list.len().saturating_sub(1));
    let scroll = focus_idx.saturating_sub(5);
    let row_h = 84.0;
    let row_gap = 10.0;
    for vi in 0..9 {
        let idx = scroll + vi;
        let Some(st) = list.get(idx) else { break };
        let ry = 156.0 + vi as f32 * (row_h + row_gap);
        app.record_hit(dx + 40.0, ry, dw - 80.0, row_h, HitAction::StreamsRow(idx));
        let foc = app.streams_zone == 1 && idx == focus_idx;

        if foc {
            r.fill_rect(dx + 40.0, ry, dw - 80.0, row_h, palette::SURFACE_HI);
            r.stroke_rect(dx + 40.0, ry, dw - 80.0, row_h, 1.0, Color::rgba(0xE8EAE6, 0.48));
            r.fill_rect(dx + 40.0, ry, 4.0, row_h, palette::INK);
        } else {
            r.fill_rect(dx + 40.0, ry, dw - 80.0, row_h, palette::BG);
            r.stroke_rect(dx + 40.0, ry, dw - 80.0, row_h, 1.0, palette::LINE);
        }

        // Col 1: Resolution
        let res_lb = match st.resolution {
            2160 => "4K",
            1080 => "1080p",
            720 => "720p",
            480 => "480p",
            _ => "SD",
        };
        t.draw_text(
            r,
            res_lb,
            dx + 60.0,
            ry + 28.0,
            24.0,
            100.0,
            true,
            if foc { palette::INK } else { palette::INK_DIM },
        );

        // Col 2: Title + Addon/Size/Peers
        t.draw_text(
            r,
            &st.title,
            dx + 168.0,
            ry + 15.0,
            21.0,
            610.0,
            foc,
            if foc { palette::INK } else { palette::INK_DIM },
        );
        let meta = if st.is_debrid {
            format!("{}  ·  {}", st.addon_name, st.size_label)
        } else {
            format!("{}  ·  {}  ·  {}P", st.addon_name, st.size_label, st.peers)
        };
        t.draw_text(r, &meta, dx + 168.0, ry + 48.0, 18.0, 610.0, false, palette::MUTED);

        // Col 3: DEBRID / P2P badge
        let badge = if st.is_debrid { "DEBRID" } else { "P2P" };
        let bw = 96.0;
        let bx = dx + dw - 40.0 - bw - 14.0;
        r.fill_rect(bx, ry + 26.0, bw, 32.0, palette::PANEL);
        r.stroke_rect(
            bx,
            ry + 26.0,
            bw,
            32.0,
            1.0,
            if st.is_debrid { palette::LINE_HI } else { palette::LINE },
        );
        t.draw_centered(
            r,
            badge,
            bx,
            ry + 31.0,
            18.0,
            bw,
            st.is_debrid,
            if st.is_debrid { palette::INK } else { palette::MUTED },
        );
    }
}

pub fn handle_streams_key(app: &mut App, key: RemoteKey) {
    let tabs = stream_addon_tabs(app);
    let count = filtered_streams(app, &tabs).len();

    if app.streams_zone == 0 {
        match key {
            RemoteKey::Left => {
                app.streams_addon_idx = app.streams_addon_idx.saturating_sub(1);
                app.streams_row_idx = 0;
            }
            RemoteKey::Right => {
                if app.streams_addon_idx + 1 < tabs.len() {
                    app.streams_addon_idx += 1;
                    app.streams_row_idx = 0;
                }
            }
            RemoteKey::Down | RemoteKey::Ok => {
                if count > 0 {
                    app.streams_zone = 1;
                }
            }
            RemoteKey::Back => {
                app.screen = app.return_stack.pop().unwrap_or(Screen::Detail);
            }
            _ => {}
        }
        return;
    }

    match key {
        RemoteKey::Up => {
            if app.streams_row_idx == 0 {
                app.streams_zone = 0;
            } else {
                app.streams_row_idx -= 1;
            }
        }
        RemoteKey::Down => {
            if app.streams_row_idx + 1 < count {
                app.streams_row_idx += 1;
            }
        }
        RemoteKey::Ok => {
            if let Some(chosen) = filtered_streams(app, &tabs).get(app.streams_row_idx).map(|s| (*s).clone()) {
                app.start_stream_playback(&chosen, false);
            }
        }
        RemoteKey::Back => {
            app.screen = app.return_stack.pop().unwrap_or(Screen::Detail);
        }
        _ => {}
    }
}
