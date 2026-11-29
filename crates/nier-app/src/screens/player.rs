//! Screen 9: Full 16:9 Native webOS Player.
//! - Transparent GLES2 clear over LG hardware video plane.
//! - Clean soft top/bottom scrims only when OSD is active.
//! - Plain white + dark-outline EN/AR RTL subtitles (80%-150%, no box, bottom-anchored).
//! - 2-level Language-Grouped Subtitle Picker (preferred language first -> English -> A-Z).
//! - 15-second Skip Intro/Recap/Credits button (pause-aware; dismissed on Back/nav).
//! - Hardcoded 10s Left/Right seek + 4 OSD controls (Audio, Subtitles [+ manual Sync], Picture, Streams).

use crate::pointer::HitAction;
use crate::state::{App, AsyncMsg, PlayerMenu};
use crate::ui;
use nier_core::settings::{PictureSize, SEEK_STEP_SECS};
use nier_core::subtitles::{self, SubLangGroup};
use nier_gfx::palette::{self, Color};
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_platform::input::RemoteKey;
use nier_platform::video::{VideoSnapshot, VideoState};
use std::thread;
use std::time::{Duration, Instant};

fn build_sub_groups(app: &App, snap: &VideoSnapshot) -> Vec<SubLangGroup> {
    let emb_langs: Vec<&str> = snap.text_tracks.iter().map(|t| t.language.as_str()).collect();
    subtitles::group_subtitles_by_language(
        &emb_langs,
        &app.player_remote_subs,
        &app.settings.subtitle_lang,
    )
}

pub fn draw_player(app: &App, r: &mut Renderer, t: &mut TextEngine) {
    let snap = app.video.snapshot();
    let osd_visible = app.player_menu != PlayerMenu::None
        || Instant::now() < app.player_osd_until
        || matches!(snap.state, VideoState::Loading | VideoState::Buffering | VideoState::Paused);

    if osd_visible {
        // Soft top & bottom scrims (zero harsh borders across video)
        r.fill_scrim_v(0.0, 0.0, 1920.0, 150.0, Color::rgba(0x16181B, 0.78), Color::rgba(0x16181B, 0.0));
        r.fill_scrim_v(0.0, 820.0, 1920.0, 260.0, Color::rgba(0x16181B, 0.0), Color::rgba(0x16181B, 0.88));

        t.draw_text(r, &app.player_title, 56.0, 38.0, 28.0, 1300.0, true, palette::INK);
        let cur_aud = snap
            .audio_tracks
            .get(snap.current_audio)
            .map(|a| a.language.to_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| app.detail_orig_lang.to_uppercase());
        let res_tag = if snap.height >= 2000 {
            format!("4K · {cur_aud}")
        } else if snap.height >= 1000 {
            format!("1080p · {cur_aud}")
        } else if snap.height >= 700 {
            format!("720p · {cur_aud}")
        } else {
            cur_aud
        };
        t.draw_right(r, &res_tag, 1460.0, 42.0, 22.0, 404.0, false, palette::INK_DIM);
    }

    // Active EN/AR RTL plain white + dark-outline subtitle (bottom-anchored, never clips 2-3 lines!)
    if let Some(sub_text) = subtitles::active_subtitle_at(
        &app.player_cues,
        snap.position_s,
        app.player_sub_offset_s,
    ) {
        let lines = sub_text.lines().count().clamp(1, 3) as f32;
        let sub_size = 44.0 * (app.settings.subtitle_size_pct as f32 / 100.0);
        let line_h = sub_size * 1.3;
        let bottom_y = if osd_visible { 876.0 } else { 1012.0 };
        let sub_y = (bottom_y - lines * line_h).max(160.0);
        t.draw_subtitle(r, &sub_text, 120.0, sub_y, sub_size, 1680.0);
    }

    // 15-second Skip Intro / Recap / Credits button (tucked cleanly bottom-right)
    if let Some(active) = app.player_active_skip {
        if let Some(seg) = app.player_skips.get(active.idx) {
            let sy = if osd_visible { 812.0 } else { 932.0 };
            let bw = (t.measure_width(&seg.label, 22.0, true) + 48.0).max(170.0);
            let skip_focused =
                app.player_menu == PlayerMenu::None && !app.player_controls_focused;
            app.record_hit(1864.0 - bw, sy, bw, 50.0, HitAction::PlayerSkip);
            ui::draw_chamfer_btn(r, t, 1864.0 - bw, sy, bw, 50.0, &seg.label, skip_focused);
        }
    }

    // Loading / Buffering status
    if matches!(snap.state, VideoState::Loading | VideoState::Buffering) {
        let st_txt = if snap.state == VideoState::Loading { "Loading…" } else { "Buffering…" };
        t.draw_centered(r, st_txt, 0.0, 515.0, 28.0, 1920.0, false, palette::INK_DIM);
    }

    // Bottom OSD bar: Zone 0 = focusable Scrub Timeline Bar (Left/Right +/-10s),
    // Zone 1 = unified Bottom Controls Row: Play/Pause <-> [Next] <-> Audio <-> Subtitles <-> Picture <-> Streams
    if osd_visible {
        let has_next = app.find_next_episode().is_some();
        let timeline_focused = !app.player_controls_focused
            && app.player_menu == PlayerMenu::None
            && app.player_active_skip.is_none();

        let bar_y = 924.0;
        let bar_h = if timeline_focused { 8.0 } else { 5.0 };
        app.record_hit(56.0, bar_y - 20.0, 1808.0, 44.0, HitAction::PlayerTimeline);
        let frac = if snap.duration_s > 0.0 {
            (snap.position_s / snap.duration_s).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let buf_frac = if snap.duration_s > 0.0 {
            (snap.buffered_end_s / snap.duration_s).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        r.fill_rect(56.0, bar_y, 1808.0, bar_h, palette::LINE_HI);
        r.fill_rect(56.0, bar_y, 1808.0 * buf_frac, bar_h, palette::MUTED);
        r.fill_rect(56.0, bar_y, 1808.0 * frac, bar_h, palette::INK);
        let thumb_x = (56.0 + 1808.0 * frac).clamp(62.0, 1858.0);
        if timeline_focused {
            // Crisp high-visibility focus handle on the timeline play line
            r.fill_rect(thumb_x - 10.0, bar_y - 8.0, 20.0, bar_h + 16.0, palette::BG);
            r.fill_rect(thumb_x - 7.0, bar_y - 5.0, 14.0, bar_h + 10.0, palette::INK);
        } else {
            r.fill_rect(thumb_x - 5.0, bar_y - 4.0, 10.0, bar_h + 8.0, palette::INK);
        }

        // Build unified bottom row controls: [Play/Pause] (+ [Next] if series) + [Audio, Subtitles, Picture, Streams]
        let btn_y = 956.0;
        let btn_h = 44.0;
        let row_active = app.player_controls_focused
            && app.player_menu == PlayerMenu::None
            && app.player_active_skip.is_none();

        // Slot 0: Play/Pause button (left)
        let play_w = 56.0;
        app.record_hit(56.0, btn_y, play_w, btn_h, HitAction::PlayerCtrl(0));
        let play_foc = row_active && app.player_osd_focus == 0;
        if play_foc {
            r.fill_rect(56.0, btn_y, play_w, btn_h, palette::INK);
        } else {
            r.fill_rect(56.0, btn_y, play_w, btn_h, palette::PANEL);
            r.stroke_rect(56.0, btn_y, play_w, btn_h, 1.0, palette::LINE);
        }
        let play_fg = if play_foc { palette::INK_INV } else { palette::INK };
        if snap.state == VideoState::Paused {
            r.draw_play_icon(56.0 + play_w * 0.5, btn_y + btn_h * 0.5, 20.0, play_fg);
        } else {
            r.draw_pause_icon(56.0 + play_w * 0.5, btn_y + btn_h * 0.5, 20.0, play_fg);
        }

        let mut left_end_x = 56.0 + play_w + 12.0;

        // Slot 1 (optional): Next Episode button (only shown when a next episode exists!)
        if has_next {
            let next_w = 112.0;
            app.record_hit(left_end_x, btn_y, next_w, btn_h, HitAction::PlayerCtrl(1));
            let next_foc = row_active && app.player_osd_focus == 1;
            if next_foc {
                r.fill_rect(left_end_x, btn_y, next_w, btn_h, palette::INK);
            } else {
                r.fill_rect(left_end_x, btn_y, next_w, btn_h, palette::PANEL);
                r.stroke_rect(left_end_x, btn_y, next_w, btn_h, 1.0, palette::LINE);
            }
            let next_fg = if next_foc { palette::INK_INV } else { palette::INK_DIM };
            r.draw_next_icon(left_end_x + 22.0, btn_y + btn_h * 0.5, 16.0, next_fg);
            t.draw_text(
                r,
                "Next",
                left_end_x + 42.0,
                btn_y + (btn_h - 22.0) * 0.5,
                20.0,
                64.0,
                next_foc,
                next_fg,
            );
            left_end_x += next_w + 18.0;
        } else {
            left_end_x += 8.0;
        }

        // Timestamp beside Play/Next
        let time_str = format!(
            "{} / {}",
            App::format_time(snap.position_s),
            App::format_time(snap.duration_s)
        );
        t.draw_text(r, &time_str, left_end_x, 964.0, 23.0, 320.0, false, palette::INK);

        // Right controls: Audio, Subtitles, Picture, Streams
        let right_base = if has_next { 2 } else { 1 };
        let aud_lb = format!(
            "Audio: {}",
            snap.audio_tracks
                .get(snap.current_audio)
                .map(|a| a.language.to_uppercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Auto".into())
        );
        let sub_base = short_sub(&app.player_sub_label);
        let sub_lb = if app.player_sub_offset_s.abs() >= 0.05 {
            format!("Subtitles: {sub_base} ({:+.1}s)", app.player_sub_offset_s)
        } else if app.settings.sub_auto_sync && sub_base != "Off" {
            format!("Subtitles: {sub_base} · Auto")
        } else {
            format!("Subtitles: {sub_base}")
        };
        let pic_lb = format!("Picture: {}", app.settings.picture_size.label());
        let ctrls = [aud_lb.as_str(), sub_lb.as_str(), pic_lb.as_str(), "Streams"];

        let mut total_w = 0.0f32;
        let widths: Vec<f32> = ctrls
            .iter()
            .map(|c| t.measure_width(c, 20.0, true) + 32.0)
            .collect();
        for w in &widths {
            total_w += *w + 12.0;
        }
        let mut cx = 1864.0 - (total_w - 12.0);
        for (i, lb) in ctrls.iter().enumerate() {
            let foc = row_active && app.player_osd_focus == right_base + i;
            app.record_hit(cx, btn_y, widths[i], btn_h, HitAction::PlayerCtrl(right_base + i));
            ui::draw_tab(r, t, cx, btn_y, widths[i], btn_h, lb, false, foc);
            cx += widths[i] + 12.0;
        }
    }

    // Pop-up picker panel for Audio / Subtitles (2-level grouped by language) / Picture Size
    if app.player_menu != PlayerMenu::None {
        draw_player_menu(app, &snap, r, t);
    }
}

fn short_sub(label: &str) -> String {
    label.split('·').next().unwrap_or(label).trim().to_string()
}

fn draw_player_menu(app: &App, snap: &VideoSnapshot, r: &mut Renderer, t: &mut TextEngine) {
    let px = 1240.0;
    let py = 240.0;
    let pw = 624.0;
    let ph = 640.0;
    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(px, py, pw, ph, HitAction::PopupBody);
    r.fill_rect(px, py, pw, ph, palette::PANEL);
    r.stroke_rect(px, py, pw, ph, 1.5, palette::LINE_HI);

    let groups = if app.player_menu == PlayerMenu::Subtitles {
        build_sub_groups(app, snap)
    } else {
        Vec::new()
    };

    let title = match app.player_menu {
        PlayerMenu::Audio => "AUDIO".to_string(),
        PlayerMenu::Subtitles => {
            if let Some(ref code) = app.player_sub_lang_group {
                let name = groups
                    .iter()
                    .find(|g| &g.lang_code == code)
                    .map(|g| g.lang_name.to_uppercase())
                    .unwrap_or_else(|| code.to_uppercase());
                format!("‹ SUBTITLES  ·  {name}")
            } else {
                "SUBTITLES".to_string()
            }
        }
        PlayerMenu::Picture => "PICTURE SIZE".to_string(),
        PlayerMenu::None => String::new(),
    };
    t.draw_text(r, &title, px + 28.0, py + 24.0, 22.0, pw - 56.0, true, palette::INK);
    if app.player_menu == PlayerMenu::Subtitles && app.player_sub_lang_group.is_some() {
        app.record_hit(px + 16.0, py + 12.0, pw - 32.0, 48.0, HitAction::PlayerMenuBack);
    }
    r.fill_rect(px + 28.0, py + 62.0, pw - 56.0, 1.0, palette::LINE);

    let rows: Vec<(String, String)> = match app.player_menu {
        PlayerMenu::Audio => snap
            .audio_tracks
            .iter()
            .map(|a| {
                let lb = if a.title.is_empty() {
                    format!("Track {} ({})", a.index + 1, a.language)
                } else {
                    format!("{} · {}", a.language.to_uppercase(), a.title)
                };
                let cur = if a.index == snap.current_audio { "✓" } else { "" };
                (lb, cur.into())
            })
            .collect(),
        PlayerMenu::Subtitles => {
            if let Some(ref code) = app.player_sub_lang_group {
                // Level 2: tracks strictly inside the chosen language!
                let mut out = Vec::new();
                if let Some(grp) = groups.iter().find(|g| &g.lang_code == code) {
                    for (n, &eidx) in grp.embedded_indices.iter().enumerate() {
                        let et = &snap.text_tracks[eidx];
                        let lb = if et.title.is_empty() {
                            format!("Embedded · Track {}", n + 1)
                        } else {
                            format!("Embedded · {}", et.title)
                        };
                        let cur = if snap.current_text == et.index as i32 { "✓" } else { "" };
                        out.push((lb, cur.into()));
                    }
                    for &ridx in &grp.remote_indices {
                        let rs = &app.player_remote_subs[ridx];
                        let cur = if !app.player_sub_active_url.is_empty()
                            && app.player_sub_active_url == rs.url
                        {
                            "✓"
                        } else {
                            ""
                        };
                        out.push((rs.label.clone(), cur.into()));
                    }
                }
                out
            } else {
                // Level 1: Off, Auto Sync (On/Off indicator), Manual Sync (Left/Right +/-0.2s), then Language Groups
                let is_off = app.player_cues.is_empty() && snap.current_text < 0;
                let auto_val = if !app.settings.sub_auto_sync {
                    "Off".to_string()
                } else if app.player_sub_syncing {
                    "On · Syncing…".to_string()
                } else if !app.player_sub_sync_note.is_empty() {
                    format!("On · {}", app.player_sub_sync_note)
                } else {
                    "On".to_string()
                };
                let auto_disp = if app.player_menu_idx == 1 {
                    format!("‹ {auto_val} ›")
                } else {
                    auto_val
                };
                let man_raw = format!("{:+.1}s", app.player_sub_offset_s);
                let man_disp = if app.player_menu_idx == 2 {
                    format!("‹ {man_raw} ›")
                } else {
                    man_raw
                };
                let mut out = vec![
                    ("Off".into(), if is_off { "✓".into() } else { String::new() }),
                    ("Auto Sync".into(), auto_disp),
                    ("Manual Sync".into(), man_disp),
                ];
                for grp in &groups {
                    let has_active_emb = grp
                        .embedded_indices
                        .iter()
                        .any(|&ei| snap.text_tracks[ei].index as i32 == snap.current_text);
                    let has_active_rem = !app.player_sub_active_url.is_empty()
                        && grp
                            .remote_indices
                            .iter()
                            .any(|&ri| app.player_remote_subs[ri].url == app.player_sub_active_url);
                    let cnt = grp.total_count();
                    let right = if has_active_emb || has_active_rem {
                        format!("✓ · {cnt} ›")
                    } else {
                        format!("{cnt} ›")
                    };
                    out.push((grp.lang_name.clone(), right));
                }
                out
            }
        }
        PlayerMenu::Picture => [PictureSize::Original, PictureSize::Fill, PictureSize::Zoom]
            .iter()
            .map(|&p| {
                let cur = if app.settings.picture_size == p { "✓" } else { "" };
                (p.label().to_string(), cur.into())
            })
            .collect(),
        PlayerMenu::None => Vec::new(),
    };

    if rows.is_empty() {
        t.draw_text(r, "No tracks available", px + 28.0, py + 92.0, 22.0, pw - 56.0, false, palette::MUTED);
        return;
    }
    let focus_idx = app.player_menu_idx.min(rows.len() - 1);
    let scroll = focus_idx.saturating_sub(5);
    for vi in 0..8 {
        let idx = scroll + vi;
        let Some((l, rv)) = rows.get(idx) else { break };
        let ry = py + 80.0 + vi as f32 * 64.0;
        app.record_hit(px + 24.0, ry, pw - 48.0, 56.0, HitAction::PlayerMenuItem(idx));
        // On Manual Sync row (Level 1 Subtitles idx 2), expose clickable -0.2s / +0.2s steppers
        if app.player_menu == PlayerMenu::Subtitles && app.player_sub_lang_group.is_none() && idx == 2 {
            app.record_hit(px + pw - 210.0, ry, 84.0, 56.0, HitAction::PlayerSubSyncStep(-1));
            app.record_hit(px + pw - 110.0, ry, 86.0, 56.0, HitAction::PlayerSubSyncStep(1));
        }
        ui::draw_list_row(
            r,
            t,
            px + 24.0,
            ry,
            pw - 48.0,
            56.0,
            l,
            rv,
            idx == focus_idx,
        );
    }
}

pub fn handle_player_key(app: &mut App, key: RemoteKey) {
    let snap = app.video.snapshot();

    // Active Skip Intro/Recap/Credits handling (only steals OK when focused, never kills on Play/Pause!)
    if let Some(active) = app.player_active_skip {
        if app.player_menu == PlayerMenu::None && !app.player_controls_focused {
            match key {
                RemoteKey::Ok => {
                    app.execute_active_skip();
                    return;
                }
                RemoteKey::Play | RemoteKey::Pause => {
                    app.player_osd_until = Instant::now() + Duration::from_secs(4);
                    app.video.toggle_pause();
                    return;
                }
                RemoteKey::Back => {
                    if !app.player_dismissed_skips.contains(&active.idx) {
                        app.player_dismissed_skips.push(active.idx);
                    }
                    app.player_active_skip = None;
                    return;
                }
                _ => {
                    if !app.player_dismissed_skips.contains(&active.idx) {
                        app.player_dismissed_skips.push(active.idx);
                    }
                    app.player_active_skip = None;
                }
            }
        }
    }

    if app.player_menu != PlayerMenu::None {
        handle_player_menu_key(app, &snap, key);
        return;
    }

    let has_next = app.find_next_episode().is_some();
    let max_ctrl_idx = if has_next { 5 } else { 4 };
    let right_base = if has_next { 2 } else { 1 };
    let osd_up = Instant::now() < app.player_osd_until
        || matches!(snap.state, VideoState::Loading | VideoState::Buffering | VideoState::Paused);

    if app.player_controls_focused {
        app.player_osd_until = Instant::now() + Duration::from_secs(6);
        app.player_osd_focus = app.player_osd_focus.min(max_ctrl_idx);
        match key {
            RemoteKey::Left => app.player_osd_focus = app.player_osd_focus.saturating_sub(1),
            RemoteKey::Right => app.player_osd_focus = (app.player_osd_focus + 1).min(max_ctrl_idx),
            RemoteKey::Up => {
                // Move UP cleanly onto the scrub timeline play line (Left/Right +/-10s!)
                app.player_controls_focused = false;
                app.player_osd_until = Instant::now() + Duration::from_secs(5);
            }
            RemoteKey::Down => {
                // Hide OSD cleanly
                app.player_controls_focused = false;
                app.player_osd_until = Instant::now();
            }
            RemoteKey::Back => {
                app.player_controls_focused = false;
                app.player_osd_until = Instant::now();
            }
            RemoteKey::Play | RemoteKey::Pause => app.video.toggle_pause(),
            RemoteKey::Rewind => app.video.seek_debounced(snap.position_s - SEEK_STEP_SECS),
            RemoteKey::FastForward => app.video.seek_debounced(snap.position_s + SEEK_STEP_SECS),
            RemoteKey::Ok => {
                if app.player_osd_focus == 0 {
                    app.video.toggle_pause();
                } else if has_next && app.player_osd_focus == 1 {
                    app.play_next_episode();
                } else {
                    match app.player_osd_focus.saturating_sub(right_base) {
                        0 => {
                            app.player_menu = PlayerMenu::Audio;
                            app.player_menu_idx =
                                snap.current_audio.min(snap.audio_tracks.len().saturating_sub(1));
                        }
                        1 => {
                            app.player_menu = PlayerMenu::Subtitles;
                            app.player_sub_lang_group = None;
                            app.player_menu_idx = 0;
                        }
                        2 => {
                            app.player_menu = PlayerMenu::Picture;
                            app.player_menu_idx =
                                App::picture_size_code(app.settings.picture_size) as usize;
                        }
                        _ => {
                            let title = app.player_title.clone();
                            let mt = app.player_media_type.clone();
                            let vid = app.player_video_id.clone();
                            app.stop_player();
                            app.open_streams_drawer(title, mt, vid);
                        }
                    }
                }
            }
            RemoteKey::Stop => app.stop_player(),
            _ => {}
        }
        return;
    }

    // Zone 0: Scrub Timeline Bar (Play Line) — Left/Right always seek -10s / +10s!
    match key {
        RemoteKey::Play | RemoteKey::Pause | RemoteKey::Ok => {
            app.player_osd_until = Instant::now() + Duration::from_secs(4);
            app.video.toggle_pause();
        }
        RemoteKey::Left | RemoteKey::Rewind => {
            app.player_osd_until = Instant::now() + Duration::from_secs(4);
            app.video.seek_debounced(snap.position_s - SEEK_STEP_SECS);
        }
        RemoteKey::Right | RemoteKey::FastForward => {
            app.player_osd_until = Instant::now() + Duration::from_secs(4);
            app.video.seek_debounced(snap.position_s + SEEK_STEP_SECS);
        }
        RemoteKey::Down => {
            // Move DOWN from timeline onto bottom controls row (Play/Pause, Next, Audio, Subtitles, Picture, Streams)
            app.player_controls_focused = true;
            app.player_osd_focus = app.player_osd_focus.min(max_ctrl_idx);
            app.player_osd_until = Instant::now() + Duration::from_secs(6);
        }
        RemoteKey::Up => {
            if osd_up {
                // Hide OSD cleanly when already on the timeline
                app.player_osd_until = Instant::now();
            } else {
                // Wake OSD on the timeline play line
                app.player_osd_until = Instant::now() + Duration::from_secs(4);
            }
        }
        RemoteKey::Back | RemoteKey::Stop => app.stop_player(),
        _ => {}
    }
}

fn handle_player_menu_key(app: &mut App, snap: &VideoSnapshot, key: RemoteKey) {
    let groups = if app.player_menu == PlayerMenu::Subtitles {
        build_sub_groups(app, snap)
    } else {
        Vec::new()
    };

    let max_len = match app.player_menu {
        PlayerMenu::Audio => snap.audio_tracks.len(),
        PlayerMenu::Subtitles => {
            if let Some(ref code) = app.player_sub_lang_group {
                groups
                    .iter()
                    .find(|g| &g.lang_code == code)
                    .map(SubLangGroup::total_count)
                    .unwrap_or(0)
            } else {
                3 + groups.len()
            }
        }
        PlayerMenu::Picture => 3,
        PlayerMenu::None => 0,
    };

    match key {
        RemoteKey::Up => app.player_menu_idx = app.player_menu_idx.saturating_sub(1),
        RemoteKey::Down => {
            if app.player_menu_idx + 1 < max_len {
                app.player_menu_idx += 1;
            }
        }
        RemoteKey::Back => {
            if app.player_menu == PlayerMenu::Subtitles && app.player_sub_lang_group.is_some() {
                app.player_sub_lang_group = None;
                app.player_menu_idx = 3.min(groups.len().saturating_add(2));
            } else {
                app.player_menu = PlayerMenu::None;
                app.player_sub_lang_group = None;
            }
        }
        RemoteKey::Left => {
            if app.player_menu == PlayerMenu::Subtitles {
                if app.player_sub_lang_group.is_some() {
                    app.player_sub_lang_group = None;
                    app.player_menu_idx = 3.min(groups.len().saturating_add(2));
                } else if app.player_menu_idx == 1 {
                    toggle_auto_sync(app);
                } else if app.player_menu_idx == 2 {
                    app.step_manual_sub_sync(-0.2);
                }
            }
        }
        RemoteKey::Right => {
            if app.player_menu == PlayerMenu::Subtitles && app.player_sub_lang_group.is_none() {
                if app.player_menu_idx == 1 {
                    toggle_auto_sync(app);
                } else if app.player_menu_idx == 2 {
                    app.step_manual_sub_sync(0.2);
                } else if app.player_menu_idx >= 3 {
                    if let Some(grp) = groups.get(app.player_menu_idx - 3) {
                        app.player_sub_lang_group = Some(grp.lang_code.clone());
                        app.player_menu_idx = 0;
                    }
                }
            }
        }
        RemoteKey::Ok => {
            match app.player_menu {
                PlayerMenu::Audio => {
                    if app.player_menu_idx < snap.audio_tracks.len() {
                        app.video.select_audio(app.player_menu_idx);
                    }
                    app.player_menu = PlayerMenu::None;
                }
                PlayerMenu::Subtitles => {
                    if let Some(code) = app.player_sub_lang_group.clone() {
                        // Level 2: select chosen embedded or remote track within this language
                        if let Some(grp) = groups.iter().find(|g| g.lang_code == code) {
                            let n_emb = grp.embedded_indices.len();
                            if app.player_menu_idx < n_emb {
                                let et = &snap.text_tracks[grp.embedded_indices[app.player_menu_idx]];
                                app.player_cues.clear();
                                app.player_sub_active_url.clear();
                                app.player_sub_label = grp.lang_name.clone();
                                app.video.select_embedded_text(et.index as i32);
                            } else if let Some(&ridx) = grp.remote_indices.get(app.player_menu_idx - n_emb) {
                                if let Some(rs) = app.player_remote_subs.get(ridx).cloned() {
                                    app.video.select_embedded_text(-1);
                                    app.player_sub_label = format!("{}…", rs.lang_name);
                                    app.player_sub_active_url = rs.url.clone();
                                    let gen = app.player_gen;
                                    let tx = app.tx.clone();
                                    thread::spawn(move || {
                                        match subtitles::download_and_parse(&rs.url, &rs.lang) {
                                            Ok(cues) if !cues.is_empty() => {
                                                let _ = tx.send(AsyncMsg::SubtitleLoaded {
                                                    gen,
                                                    cues,
                                                    label: rs.lang_name,
                                                    url: rs.url,
                                                });
                                            }
                                            Ok(_) => {
                                                let _ = tx.send(AsyncMsg::SubtitleFailed {
                                                    gen,
                                                    reason: format!("0 cues parsed for {}", rs.label),
                                                });
                                            }
                                            Err(e) => {
                                                let _ = tx.send(AsyncMsg::SubtitleFailed {
                                                    gen,
                                                    reason: format!("{} ({e})", rs.label),
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                        }
                        app.player_menu = PlayerMenu::None;
                        app.player_sub_lang_group = None;
                    } else if app.player_menu_idx == 0 {
                        app.player_cues.clear();
                        app.player_sub_active_url.clear();
                        app.player_sub_offset_s = 0.0;
                        app.player_sub_syncing = false;
                        app.player_sub_sync_note.clear();
                        app.player_sub_label = "Off".into();
                        app.video.select_embedded_text(-1);
                        app.player_menu = PlayerMenu::None;
                    } else if app.player_menu_idx == 1 {
                        // Toggle Auto Sync On/Off right inside Player -> Subtitles
                        toggle_auto_sync(app);
                    } else if app.player_menu_idx == 2 {
                        // OK on Manual Sync resets offset back to 0.0s (Left/Right steps -0.2s / +0.2s)
                        app.player_sub_offset_s = 0.0;
                        app.player_sub_sync_note.clear();
                    } else if let Some(grp) = groups.get(app.player_menu_idx - 3) {
                        // Drill into Level 2 tracks for this language!
                        app.player_sub_lang_group = Some(grp.lang_code.clone());
                        app.player_menu_idx = 0;
                    }
                }
                PlayerMenu::Picture => {
                    let chosen = match app.player_menu_idx {
                        1 => PictureSize::Fill,
                        2 => PictureSize::Zoom,
                        _ => PictureSize::Original,
                    };
                    app.settings.picture_size = chosen;
                    app.settings.save(&app.data_dir);
                    app.video.apply_aspect(App::picture_size_code(chosen));
                    app.player_menu = PlayerMenu::None;
                }
                PlayerMenu::None => {}
            }
        }
        _ => {}
    }
}

fn toggle_auto_sync(app: &mut App) {
    app.settings.sub_auto_sync = !app.settings.sub_auto_sync;
    app.settings.save(&app.data_dir);
    if app.settings.sub_auto_sync {
        app.trigger_auto_sub_sync();
    } else {
        app.player_sub_syncing = false;
        app.player_sub_sync_note.clear();
    }
}
