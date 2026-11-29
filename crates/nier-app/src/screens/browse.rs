//! Screen 3 (Home), Screen 4 (Discover), Screen 5 (Library), Screen 6 (Search).
//! - Home: full-bleed cinematic hero backdrop + strictly 1 row at the bottom (Continue Watching first,
//!   auto-hiding top nav when scrolled down), smooth horizontal scroll, and lookahead preloading
//!   (left/right + 2 rows down only).
//! - Discover: real dropdown menus for Type (Movies/Series/Anime), Catalog, and Genre with geometric
//!   vector chevrons (zero missing font glyphs), crisp hero backdrop, 2 full poster rows, and lookahead preload.

use crate::pointer::HitAction;
use crate::state::{App, LibFilter, LibSort, Screen};
use crate::ui;
use nier_core::models::MediaItem;
use nier_core::stremio;
use nier_gfx::palette;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::{TexTier, TextureCache};
use nier_platform::input::RemoteKey;

// ======================== SHARED HERO URL HELPER ========================

fn best_hero_bg(item: &MediaItem) -> String {
    if !item.background.is_empty() {
        return item.background.clone();
    }
    if item.id.starts_with("tt") {
        return format!("https://images.metahub.space/background/medium/{}/img", item.id);
    }
    item.poster.clone()
}

// ======================== SCREEN 3: HOME ========================

struct HomeRowView<'a> {
    title: &'a str,
    is_cw: bool,
    len: usize,
}

fn home_row_list(app: &App) -> Vec<HomeRowView<'_>> {
    let mut rows = Vec::new();
    if !app.cw_cards.is_empty() {
        rows.push(HomeRowView {
            title: "Continue Watching",
            is_cw: true,
            len: app.cw_cards.len(),
        });
    }
    for r in &app.home_rows {
        if !r.items.is_empty() {
            rows.push(HomeRowView {
                title: r.title.as_str(),
                is_cw: false,
                len: r.items.len(),
            });
        }
    }
    // Anime Airing Now sits cleanly at the very bottom!
    if !app.anime_airing.is_empty() {
        rows.push(HomeRowView {
            title: "Anime Airing Now",
            is_cw: false,
            len: app.anime_airing.len(),
        });
    }
    rows
}

fn cw_backdrop_url(app: &App, cw: &nier_core::ongoing::CwCard) -> String {
    if let Some(m) = app.meta_cache.get(&cw.item.id) {
        if !m.background.is_empty() {
            return m.background.clone();
        }
    }
    if !cw.item.background.is_empty() {
        return cw.item.background.clone();
    }
    if cw.item.id.starts_with("tt") {
        return format!("https://images.metahub.space/background/medium/{}/img", cw.item.id);
    }
    cw.item.poster.clone()
}

fn home_item_at(app: &App, row_idx: usize, col_idx: usize) -> Option<MediaItem> {
    let mut cur = 0usize;
    if !app.cw_cards.is_empty() {
        if row_idx == cur {
            let cw = app.cw_cards.get(col_idx)?;
            let bg = cw_backdrop_url(app, cw);
            if let Some(cached) = app.meta_cache.get(&cw.item.id) {
                let mut m = cached.clone();
                if m.name.is_empty() {
                    m.name = cw.item.name.clone();
                }
                if m.poster.is_empty() {
                    m.poster = cw.item.poster.clone();
                }
                if m.background.is_empty() {
                    m.background = bg;
                }
                if !cw.drop_day_long.is_empty() {
                    m.drop_day = cw.drop_day_long.clone();
                    m.ongoing = true;
                }
                return Some(m);
            }
            return Some(MediaItem {
                id: cw.item.id.clone(),
                media_type: cw.item.media_type.clone(),
                name: cw.item.name.clone(),
                poster: cw.item.poster.clone(),
                background: bg,
                drop_day: cw.drop_day_long.clone(),
                ongoing: !cw.drop_day_long.is_empty(),
                ..Default::default()
            });
        }
        cur += 1;
    }
    for r in &app.home_rows {
        if !r.items.is_empty() {
            if row_idx == cur {
                return r.items.get(col_idx).cloned();
            }
            cur += 1;
        }
    }
    if !app.anime_airing.is_empty() && row_idx == cur {
        return app.anime_airing.get(col_idx).cloned();
    }
    None
}

pub const DISCOVER_COLS: usize = 7;

pub fn focused_home_meta_targets(app: &App) -> (Option<MediaItem>, Vec<MediaItem>) {
    let rows = home_row_list(app);
    if rows.is_empty() {
        return (None, Vec::new());
    }
    let ri = app.home_row_idx.min(rows.len() - 1);
    let focused = home_item_at(app, ri, app.home_col_idx);
    let mut neighbors = Vec::with_capacity(2);
    if let Some(next) = home_item_at(app, ri, app.home_col_idx + 1) {
        neighbors.push(next);
    }
    if app.home_col_idx > 0 {
        if let Some(prev) = home_item_at(app, ri, app.home_col_idx - 1) {
            neighbors.push(prev);
        }
    }
    (focused, neighbors)
}

pub fn focused_discover_meta_targets(app: &App) -> (Option<MediaItem>, Vec<MediaItem>) {
    let focused = app.disc_items.get(app.disc_grid_idx).cloned();
    let mut neighbors = Vec::with_capacity(2);
    if let Some(next) = app.disc_items.get(app.disc_grid_idx + 1).cloned() {
        neighbors.push(next);
    }
    if app.disc_grid_idx > 0 {
        if let Some(prev) = app.disc_items.get(app.disc_grid_idx - 1).cloned() {
            neighbors.push(prev);
        }
    }
    (focused, neighbors)
}

pub fn focused_library_meta_targets(app: &App) -> (Option<MediaItem>, Vec<MediaItem>) {
    let items = app.filtered_library();
    if items.is_empty() {
        return (None, Vec::new());
    }
    let idx = app.lib_grid_idx.min(items.len() - 1);
    let to_media = |i: &nier_core::models::LibraryItem| MediaItem {
        id: i.id.clone(),
        media_type: i.media_type.clone(),
        name: i.name.clone(),
        poster: i.poster.clone(),
        background: i.background.clone(),
        ..Default::default()
    };
    let focused = items.get(idx).map(|i| to_media(i));
    let mut neighbors = Vec::with_capacity(1);
    if let Some(next) = items.get(idx + 1).map(|i| to_media(i)) {
        neighbors.push(next);
    }
    (focused, neighbors)
}

pub fn focused_search_meta_targets(app: &App) -> (Option<MediaItem>, Vec<MediaItem>) {
    let focused = app.search_items.get(app.search_grid_idx).cloned();
    let mut neighbors = Vec::with_capacity(1);
    if let Some(next) = app.search_items.get(app.search_grid_idx + 1).cloned() {
        neighbors.push(next);
    }
    (focused, neighbors)
}

fn home_target_scroll_x(is_cw: bool, col_idx: usize) -> f32 {
    if is_cw {
        // Wide 16:9 cards: 356 + 22 gap = 378 stride. Keep cols 0..=2 pinned, glide smoothly after.
        col_idx.saturating_sub(2) as f32 * 378.0
    } else {
        // Portrait 2:3 cards: 232 + 22 gap = 254 stride. Keep cols 0..=3 pinned, glide smoothly after.
        col_idx.saturating_sub(3) as f32 * 254.0
    }
}

/// Smoothly interpolates Home's horizontal row scroll at 60 fps (zero jarring snap/refresh).
pub fn tick_home_scroll(app: &mut App) {
    let rows = home_row_list(app);
    if rows.is_empty() {
        return;
    }
    let ri = app.home_row_idx.min(rows.len() - 1);
    let target = home_target_scroll_x(rows[ri].is_cw, app.home_col_idx);
    let diff = target - app.home_scroll_x;
    if diff.abs() < 0.75 {
        app.home_scroll_x = target;
    } else {
        app.home_scroll_x += diff * 0.28;
    }
}

/// Rolling lookahead preloader on Home that actively follows the user:
/// - Resets stale low-priority jobs behind the user whenever row/column window moves.
/// - Active row: col-3..col+10 cards + sharp 1280px hero backdrops (col-2..col+4).
/// - Next 2 rows down (ri+1, ri+2): leading cards AND cards around current col_idx + hero backdrops.
/// - Previous 1 row up (ri-1): cards around current col_idx so scrolling back up is instant.
fn preload_home(app: &App, rows: &[HomeRowView<'_>], active_row_idx: usize, tex: &mut TextureCache) {
    let anchor = (1u64 << 56)
        | ((active_row_idx as u64) << 32)
        | (((app.home_col_idx / 4) as u64) << 16)
        | ((rows.len().min(0xFFFF)) as u64);
    tex.sync_prefetch_anchor(anchor);

    if let Some(rv) = rows.get(active_row_idx) {
        let c_start = app.home_col_idx.saturating_sub(3);
        let c_end = (app.home_col_idx + 10).min(rv.len);
        for ci in c_start..c_end {
            if rv.is_cw {
                if let Some(cw) = app.cw_cards.get(ci) {
                    let img = cw_backdrop_url(app, cw);
                    tex.prefetch_fallback(&img, &cw.item.poster, TexTier::Card);
                    if ci >= app.home_col_idx.saturating_sub(2) && ci <= app.home_col_idx + 4 {
                        tex.prefetch_fallback(&img, &cw.item.poster, TexTier::Hero);
                    }
                }
            } else if let Some(it) = home_item_at(app, active_row_idx, ci) {
                tex.prefetch(&it.poster, TexTier::Card);
                if ci >= app.home_col_idx.saturating_sub(2) && ci <= app.home_col_idx + 4 {
                    let bg = best_hero_bg(&it);
                    tex.prefetch_fallback(&bg, &it.poster, TexTier::Hero);
                }
            }
        }
    }

    // Dynamic +2-row rolling buffer below the active row (follows active_row_idx + home_col_idx!)
    for offset in 1..=2 {
        let ri = active_row_idx + offset;
        let Some(rv) = rows.get(ri) else { break };
        let focused_col = app.home_col_idx.min(rv.len.saturating_sub(1));
        let win_start = focused_col.saturating_sub(3);
        let win_end = (focused_col + 9).min(rv.len);
        for ci in win_start..win_end {
            if let Some(it) = home_item_at(app, ri, ci) {
                tex.prefetch(&it.poster, TexTier::Card);
                if ci == focused_col || ci == focused_col + 1 {
                    let bg = best_hero_bg(&it);
                    tex.prefetch_fallback(&bg, &it.poster, TexTier::Hero);
                }
            }
        }
        // Also warm leading cards 0..8 if user is scrolled far right
        if win_start > 0 {
            for ci in 0..rv.len.min(8).min(win_start) {
                if let Some(it) = home_item_at(app, ri, ci) {
                    tex.prefetch(&it.poster, TexTier::Card);
                }
            }
        }
    }

    // Warm 1 row above so returning upward is also seamless
    if active_row_idx > 0 {
        let ri = active_row_idx - 1;
        if let Some(rv) = rows.get(ri) {
            let focused_col = app.home_col_idx.min(rv.len.saturating_sub(1));
            let win_start = focused_col.saturating_sub(3);
            let win_end = (focused_col + 8).min(rv.len);
            for ci in win_start..win_end {
                if rv.is_cw {
                    if let Some(cw) = app.cw_cards.get(ci) {
                        let img = cw_backdrop_url(app, cw);
                        tex.prefetch_fallback(&img, &cw.item.poster, TexTier::Card);
                    }
                } else if let Some(it) = home_item_at(app, ri, ci) {
                    tex.prefetch(&it.poster, TexTier::Card);
                }
            }
        }
    }
}

pub fn draw_home(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    let rows = home_row_list(app);
    let active_row_idx = if rows.is_empty() {
        0
    } else {
        app.home_row_idx.min(rows.len() - 1)
    };
    let focused_item = home_item_at(app, active_row_idx, app.home_col_idx);
    // Top nav buttons hide automatically when scrolling down from row 0 (revealed near top on desktop pointer)
    let show_nav = active_row_idx == 0
        || app.nav_focused
        || (app.env.caps.pointer_enabled && app.pointer_y < 96.0);

    // 1. Full-screen cinematic hero backdrop behind the single bottom row
    if !app.hover_trailer_playing() {
        if let Some(ref fi) = focused_item {
            let bg = best_hero_bg(fi);
            ui::draw_hero_backdrop(r, tex, &bg, &fi.poster, 1080.0);
        }
    } else {
        // Subtle scrim over live Hover Poster trailer so title & bottom row stay razor legible
        r.fill_scrim_h(0.0, 0.0, 740.0, 620.0, palette::Color::rgba(0x16181B, 0.72), palette::Color::rgba(0x16181B, 0.0));
        r.fill_scrim_v(0.0, 520.0, 1920.0, 560.0, palette::Color::rgba(0x16181B, 0.14), palette::BG);
    }

    // 2. Floating top nav (strictly hidden when scrolled down from top row)
    if show_nav {
        ui::draw_floating_nav(app, r, t, 3);
    }

    // 3. Hero Title + Metadata + Synopsis
    let active_is_cw = rows.get(active_row_idx).is_some_and(|rv| rv.is_cw);
    let title_y = if show_nav {
        if active_is_cw { 280.0 } else { 188.0 }
    } else {
        136.0
    };
    if let Some(ref fi) = focused_item {
        t.draw_multiline(r, &fi.name, 56.0, title_y, 46.0, 880.0, 2, true, palette::INK);
        let two_lines = t.measure_width(&fi.name, 46.0, true) > 880.0;
        let meta_y = title_y + if two_lines { 118.0 } else { 68.0 };
        ui::draw_meta_strip(
            r,
            t,
            56.0,
            meta_y,
            &fi.imdb_rating,
            &fi.year,
            &fi.runtime,
            &fi.drop_day,
            fi.ongoing,
        );
        if !fi.description.is_empty() {
            t.draw_multiline(
                r,
                &fi.description,
                56.0,
                meta_y + 48.0,
                22.0,
                780.0,
                2,
                false,
                palette::INK_DIM,
            );
        }
    }

    // 4. STRICTLY ONE ROW anchored cleanly at the bottom of the screen!
    let Some(rv) = rows.get(active_row_idx) else {
        return;
    };
    let is_active_row = !app.nav_focused;

    if rv.is_cw {
        let header_y = 774.0;
        let cy = 810.0;
        let cw_w = 356.0;
        let cw_h = 200.0;
        let gap = 22.0;
        let stride = cw_w + gap;

        let upper = rv.title.to_uppercase();
        t.draw_text(r, &upper, 56.0, header_y, 19.0, 520.0, true, palette::INK_DIM);
        let tw = t.measure_width(&upper, 19.0, true);
        r.fill_rect(56.0 + tw + 18.0, header_y + 11.0, 1808.0 - tw - 18.0, 1.0, palette::LINE);

        let first_vis = ((app.home_scroll_x - 56.0) / stride).floor().max(0.0) as usize;
        for ci in first_vis..app.cw_cards.len() {
            let cx = 56.0 + ci as f32 * stride - app.home_scroll_x;
            if cx > 1940.0 {
                break;
            }
            if cx + cw_w < -20.0 {
                continue;
            }
            let cw = &app.cw_cards[ci];
            let img = cw_backdrop_url(app, cw);
            app.record_hit(cx, cy, cw_w, cw_h, HitAction::HomeCard(ci));
            ui::draw_wide_card(
                r,
                t,
                tex,
                cx,
                cy,
                cw_w,
                cw_h,
                &img,
                &cw.item.poster,
                &cw.item.name,
                &cw.badge,
                cw.is_new_drop,
                cw.item.progress_fraction(),
                is_active_row && ci == app.home_col_idx,
            );
        }
    } else {
        let header_y = 636.0;
        let cy = 672.0;
        let pw = 232.0;
        let ph = 340.0;
        let gap = 22.0;
        let stride = pw + gap;

        let upper = rv.title.to_uppercase();
        t.draw_text(r, &upper, 56.0, header_y, 19.0, 520.0, true, palette::INK_DIM);
        let tw = t.measure_width(&upper, 19.0, true);
        r.fill_rect(56.0 + tw + 18.0, header_y + 11.0, 1808.0 - tw - 18.0, 1.0, palette::LINE);

        let first_vis = ((app.home_scroll_x - 56.0) / stride).floor().max(0.0) as usize;
        for ci in first_vis..rv.len {
            let cx = 56.0 + ci as f32 * stride - app.home_scroll_x;
            if cx > 1940.0 {
                break;
            }
            if cx + pw < -20.0 {
                continue;
            }
            let Some(it) = home_item_at(app, active_row_idx, ci) else { break };
            let tag = if it.ongoing && !it.drop_day.is_empty() {
                it.drop_day.chars().take(3).collect::<String>()
            } else {
                it.imdb_rating.clone()
            };
            app.record_hit(cx, cy, pw, ph, HitAction::HomeCard(ci));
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
                is_active_row && ci == app.home_col_idx,
            );
        }
    }

    // 5. Lookahead prefetching (active row neighbors + next 2 rows down ONLY)
    preload_home(app, &rows, active_row_idx, tex);

    // Hold-OK Continue Watching Dismiss overlay
    if app.home_cw_menu {
        app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
        app.record_hit(760.0, 440.0, 400.0, 150.0, HitAction::PopupBody);
        r.fill_rect(760.0, 440.0, 400.0, 150.0, palette::PANEL);
        r.stroke_rect(760.0, 440.0, 400.0, 150.0, 1.5, palette::LINE_HI);
        t.draw_centered(r, "Continue Watching", 760.0, 464.0, 22.0, 400.0, true, palette::INK_DIM);
        app.record_hit(810.0, 514.0, 300.0, 52.0, HitAction::HomeDismiss);
        ui::draw_chamfer_btn(r, t, 810.0, 514.0, 300.0, 52.0, "Dismiss", true);
    }
}

pub fn handle_home_key(app: &mut App, key: RemoteKey) {
    app.on_navigation_activity();
    if app.home_cw_menu {
        match key {
            RemoteKey::Ok => {
                if let Some(cw) = app.cw_cards.get(app.home_col_idx) {
                    let id = cw.item.id.clone();
                    if let Some(li) = app.library.iter_mut().find(|l| l.id == id) {
                        stremio::dismiss_continue_watching(li);
                        let clone = li.clone();
                        app.persist_library_and_sync(&clone);
                    }
                    app.rebuild_cw();
                }
                app.home_cw_menu = false;
            }
            RemoteKey::Back => app.home_cw_menu = false,
            _ => {}
        }
        return;
    }

    let rows: Vec<(bool, usize)> = home_row_list(app).iter().map(|r| (r.is_cw, r.len)).collect();
    if app.nav_focused {
        handle_nav_bar_key(app, key);
        return;
    }

    match key {
        RemoteKey::Up => {
            if app.home_row_idx == 0 {
                app.focus_nav_bar();
            } else {
                app.home_row_idx -= 1;
                let (is_cw, len) = rows.get(app.home_row_idx).copied().unwrap_or((false, 1));
                app.home_col_idx = app.home_col_idx.min(len.saturating_sub(1));
                app.home_scroll_x = home_target_scroll_x(is_cw, app.home_col_idx);
            }
        }
        RemoteKey::Down => {
            if app.home_row_idx + 1 < rows.len() {
                app.home_row_idx += 1;
                let (is_cw, len) = rows.get(app.home_row_idx).copied().unwrap_or((false, 1));
                app.home_col_idx = app.home_col_idx.min(len.saturating_sub(1));
                app.home_scroll_x = home_target_scroll_x(is_cw, app.home_col_idx);
            }
        }
        RemoteKey::Left => app.home_col_idx = app.home_col_idx.saturating_sub(1),
        RemoteKey::Right => {
            let max_c = rows
                .get(app.home_row_idx)
                .map(|(_, l)| *l)
                .unwrap_or(1)
                .saturating_sub(1);
            app.home_col_idx = (app.home_col_idx + 1).min(max_c);
        }
        RemoteKey::Ok => {
            if let Some(item) = home_item_at(app, app.home_row_idx, app.home_col_idx) {
                app.open_detail(item);
            }
        }
        RemoteKey::OkHold => {
            if app.home_row_idx == 0 && !app.cw_cards.is_empty() {
                app.home_cw_menu = true;
            }
        }
        RemoteKey::Back => app.focus_nav_bar(),
        _ => {}
    }
}

// ======================== SCREEN 4: DISCOVER ========================

fn discover_dropdown_items(app: &App, menu_col: usize) -> (Vec<String>, usize) {
    match menu_col {
        0 => {
            let types = app.disc_type_entries();
            let labels = types.iter().map(|(_, lb)| (*lb).to_string()).collect();
            let sel = app.disc_type_idx.min(types.len().saturating_sub(1));
            (labels, sel)
        }
        1 => {
            let cats = app.disc_catalogs_for_active_type();
            let labels = cats.iter().map(|c| c.title.clone()).collect();
            let sel = app.disc_cat_idx.min(cats.len().saturating_sub(1));
            (labels, sel)
        }
        _ => {
            let cats = app.disc_catalogs_for_active_type();
            let mut labels = vec!["All Genres".to_string()];
            if let Some(cat) = cats.get(app.disc_cat_idx.min(cats.len().saturating_sub(1))) {
                labels.extend(cat.genres.iter().cloned());
            }
            let sel = app.disc_genre_idx.min(labels.len().saturating_sub(1));
            (labels, sel)
        }
    }
}

pub fn draw_discover(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    // Exact same poster card size as Home (232x340) across 7 symmetric columns, + full-bleed 1080p hero bg!
    let cols = DISCOVER_COLS;
    let pw = 232.0;
    let ph = 340.0;
    let hgap = 30.0;
    let vgap = 22.0;
    let focus_row = app.disc_grid_idx / cols;
    let total_rows = app.disc_items.len().div_ceil(cols);
    let start_row = focus_row.min(total_rows.saturating_sub(2));

    // Hide filters & top nav automatically once scrolled past the top row!
    let show_filters = focus_row == 0
        || app.disc_zone == 0
        || app.disc_open_menu.is_some()
        || app.nav_focused
        || (app.env.caps.pointer_enabled && app.pointer_y < 130.0);
    let show_nav = focus_row == 0
        || app.disc_zone == 0
        || app.nav_focused
        || (app.env.caps.pointer_enabled && app.pointer_y < 96.0);

    let focused_item = app.disc_items.get(app.disc_grid_idx);

    // 1. Full-bleed 1920x1080 hero backdrop (matches Home) or live Hover Poster trailer
    if !app.hover_trailer_playing() {
        if let Some(fi) = focused_item {
            let bg = best_hero_bg(fi);
            ui::draw_hero_backdrop(r, tex, &bg, &fi.poster, 1080.0);
        }
    } else {
        r.fill_scrim_h(0.0, 0.0, 740.0, 420.0, palette::Color::rgba(0x16181B, 0.72), palette::Color::rgba(0x16181B, 0.0));
        r.fill_scrim_v(0.0, 320.0, 1920.0, 760.0, palette::Color::rgba(0x16181B, 0.14), palette::Color::rgba(0x16181B, 0.88));
    }

    // 2. Floating top nav (hidden when scrolled past top row)
    if show_nav {
        ui::draw_floating_nav(app, r, t, 2);
    }

    // 3. Hero Title + Metadata + Synopsis
    if let Some(fi) = focused_item {
        if show_filters {
            t.draw_text(r, &fi.name, 56.0, 84.0, 38.0, 1100.0, true, palette::INK);
            ui::draw_meta_strip(
                r,
                t,
                56.0,
                136.0,
                &fi.imdb_rating,
                &fi.year,
                &fi.runtime,
                &fi.drop_day,
                fi.ongoing,
            );
            if !fi.description.is_empty() {
                t.draw_multiline(
                    r,
                    &fi.description,
                    56.0,
                    180.0,
                    21.0,
                    920.0,
                    2,
                    false,
                    palette::INK_DIM,
                );
            }
        } else {
            let title_y = 72.0;
            t.draw_multiline(r, &fi.name, 56.0, title_y, 46.0, 880.0, 2, true, palette::INK);
            let two_lines = t.measure_width(&fi.name, 46.0, true) > 880.0;
            let meta_y = title_y + if two_lines { 118.0 } else { 66.0 };
            ui::draw_meta_strip(
                r,
                t,
                56.0,
                meta_y,
                &fi.imdb_rating,
                &fi.year,
                &fi.runtime,
                &fi.drop_day,
                fi.ongoing,
            );
            if !fi.description.is_empty() {
                t.draw_multiline(
                    r,
                    &fi.description,
                    56.0,
                    meta_y + 44.0,
                    22.0,
                    820.0,
                    if two_lines { 1 } else { 2 },
                    false,
                    palette::INK_DIM,
                );
            }
        }
    }

    // 4. Filter dropdown bar (invisible once scrolled past top row!)
    let filter_y = 264.0;
    let filter_h = 42.0;
    let types = app.disc_type_entries();
    let type_label = types
        .get(app.disc_type_idx.min(types.len().saturating_sub(1)))
        .map(|(_, lb)| *lb)
        .unwrap_or("Movies");
    let cats = app.disc_catalogs_for_active_type();
    let cur_cat = cats.get(app.disc_cat_idx.min(cats.len().saturating_sub(1))).copied();
    let cat_label = cur_cat.map(|c| c.title.as_str()).unwrap_or("Popular");
    let genre_label = if app.disc_genre_idx == 0 {
        "All Genres"
    } else {
        cur_cat
            .and_then(|c| c.genres.get(app.disc_genre_idx - 1))
            .map(|s| s.as_str())
            .unwrap_or("All Genres")
    };
    let tw = (t.measure_width(type_label, 20.0, true) + 52.0).max(146.0);
    let cw = (t.measure_width(cat_label, 20.0, true) + 52.0).clamp(170.0, 380.0);
    let gw = (t.measure_width(genre_label, 20.0, true) + 52.0).clamp(170.0, 320.0);
    let x0 = 56.0;
    let x1 = x0 + tw + 14.0;
    let x2 = x1 + cw + 14.0;

    if show_filters {
        let filter_active = !app.nav_focused && app.disc_zone == 0 && app.disc_open_menu.is_none();
        app.record_hit(x0, filter_y, tw, filter_h, HitAction::DiscoverFilter(0));
        ui::draw_dropdown_btn(
            r,
            t,
            x0,
            filter_y,
            tw,
            filter_h,
            type_label,
            true,
            filter_active && app.disc_filter_col == 0,
            app.disc_open_menu == Some(0),
        );
        app.record_hit(x1, filter_y, cw, filter_h, HitAction::DiscoverFilter(1));
        ui::draw_dropdown_btn(
            r,
            t,
            x1,
            filter_y,
            cw,
            filter_h,
            cat_label,
            true,
            filter_active && app.disc_filter_col == 1,
            app.disc_open_menu == Some(1),
        );
        app.record_hit(x2, filter_y, gw, filter_h, HitAction::DiscoverFilter(2));
        ui::draw_dropdown_btn(
            r,
            t,
            x2,
            filter_y,
            gw,
            filter_h,
            genre_label,
            app.disc_genre_idx > 0,
            filter_active && app.disc_filter_col == 2,
            app.disc_open_menu == Some(2),
        );
    }

    // 5. 2 Full Rows x 7 Columns of Home-sized 232x340 portrait posters (y = 334..1036)
    let grid_y = 334.0;
    for vr in 0..2 {
        let row = start_row + vr;
        for col in 0..cols {
            let idx = row * cols + col;
            let Some(it) = app.disc_items.get(idx) else { break };
            let cx = 56.0 + col as f32 * (pw + hgap);
            let cy = grid_y + vr as f32 * (ph + vgap);
            app.record_hit(cx, cy, pw, ph, HitAction::DiscoverCard(idx));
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
                &it.imdb_rating,
                0.0,
                !app.nav_focused
                    && app.disc_open_menu.is_none()
                    && app.disc_zone == 1
                    && idx == app.disc_grid_idx,
            );
        }
    }

    if app.disc_loading_more && focus_row + 2 >= total_rows {
        t.draw_centered(r, "Loading more…", 0.0, 1044.0, 18.0, 1920.0, false, palette::MUTED);
    }

    // 6. Rolling +2-row buffer lookahead that actively follows start_row everywhere
    let anchor = (2u64 << 56)
        | ((start_row as u64) << 32)
        | ((app.disc_gen & 0xFFFF) << 16)
        | ((app.disc_items.len().min(0xFFFF)) as u64);
    tex.sync_prefetch_anchor(anchor);
    let pre_start = (start_row + 2) * cols;
    let pre_end = ((start_row + 4) * cols).min(app.disc_items.len());
    for it in &app.disc_items[pre_start.min(pre_end)..pre_end] {
        tex.prefetch(&it.poster, TexTier::Card);
    }
    if start_row > 0 {
        let up_start = (start_row - 1) * cols;
        let up_end = (start_row * cols).min(app.disc_items.len());
        for it in &app.disc_items[up_start.min(up_end)..up_end] {
            tex.prefetch(&it.poster, TexTier::Card);
        }
    }
    for nb in [
        app.disc_grid_idx.saturating_sub(1),
        app.disc_grid_idx + 1,
        app.disc_grid_idx + 2,
        app.disc_grid_idx + cols,
        app.disc_grid_idx + cols * 2,
    ] {
        if let Some(it) = app.disc_items.get(nb) {
            let bg = best_hero_bg(it);
            tex.prefetch_fallback(&bg, &it.poster, TexTier::Hero);
        }
    }

    // 7. Floating dropdown overlay (rendered cleanly on top of cards)
    if let Some(menu_col) = app.disc_open_menu {
        let (items, sel) = discover_dropdown_items(app, menu_col);
        let (mx, mw) = match menu_col {
            0 => (x0, 220.0),
            1 => (x1, cw.max(300.0)),
            _ => (x2, 260.0),
        };
        ui::draw_dropdown_menu(
            app,
            r,
            t,
            mx,
            filter_y + filter_h + 6.0,
            mw,
            &items,
            sel,
            app.disc_menu_idx,
            HitAction::DiscoverMenuItem,
        );
    }
}

pub fn handle_discover_key(app: &mut App, key: RemoteKey) {
    app.on_navigation_activity();
    if let Some(menu_col) = app.disc_open_menu {
        let (items, _) = discover_dropdown_items(app, menu_col);
        match key {
            RemoteKey::Up => app.disc_menu_idx = app.disc_menu_idx.saturating_sub(1),
            RemoteKey::Down => {
                if app.disc_menu_idx + 1 < items.len() {
                    app.disc_menu_idx += 1;
                }
            }
            RemoteKey::Ok => {
                match menu_col {
                    0 => {
                        app.disc_type_idx = app.disc_menu_idx;
                        app.disc_cat_idx = 0;
                        app.disc_genre_idx = 0;
                    }
                    1 => {
                        app.disc_cat_idx = app.disc_menu_idx;
                        app.disc_genre_idx = 0;
                    }
                    _ => {
                        app.disc_genre_idx = app.disc_menu_idx;
                    }
                }
                app.disc_open_menu = None;
                app.refresh_discover_bg();
            }
            RemoteKey::Back | RemoteKey::Left | RemoteKey::Right => {
                app.disc_open_menu = None;
            }
            _ => {}
        }
        return;
    }

    if app.nav_focused {
        handle_nav_bar_key(app, key);
        return;
    }
    let cols = DISCOVER_COLS;
    if app.disc_zone == 0 {
        match key {
            RemoteKey::Up | RemoteKey::Back => app.focus_nav_bar(),
            RemoteKey::Down => {
                if !app.disc_items.is_empty() {
                    app.disc_zone = 1;
                }
            }
            RemoteKey::Left => app.disc_filter_col = app.disc_filter_col.saturating_sub(1),
            RemoteKey::Right => app.disc_filter_col = (app.disc_filter_col + 1).min(2),
            RemoteKey::Ok => {
                let (items, sel) = discover_dropdown_items(app, app.disc_filter_col);
                if !items.is_empty() {
                    app.disc_open_menu = Some(app.disc_filter_col);
                    app.disc_menu_idx = sel;
                }
            }
            _ => {}
        }
        return;
    }

    match key {
        RemoteKey::Up => {
            if app.disc_grid_idx < cols {
                app.disc_zone = 0;
            } else {
                app.disc_grid_idx -= cols;
            }
        }
        RemoteKey::Down => {
            let total_rows = app.disc_items.len().div_ceil(cols);
            let cur_row = app.disc_grid_idx / cols;
            if app.disc_grid_idx + cols < app.disc_items.len() {
                app.disc_grid_idx += cols;
            } else if cur_row + 1 < total_rows && !app.disc_items.is_empty() {
                app.disc_grid_idx = app.disc_items.len() - 1;
            }
            app.maybe_load_more_discover(cols);
        }
        RemoteKey::Left => app.disc_grid_idx = app.disc_grid_idx.saturating_sub(1),
        RemoteKey::Right => {
            if app.disc_grid_idx + 1 < app.disc_items.len() {
                app.disc_grid_idx += 1;
            }
            app.maybe_load_more_discover(cols);
        }
        RemoteKey::Ok => {
            if let Some(it) = app.disc_items.get(app.disc_grid_idx).cloned() {
                app.open_detail(it);
            }
        }
        RemoteKey::Back => app.focus_nav_bar(),
        _ => {}
    }
}

// ======================== SCREEN 5: LIBRARY ========================

pub fn draw_library(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    ui::draw_floating_nav(app, r, t, 4);

    // Compact single-row filter + Sort dropdown (vector chevron, zero missing glyphs)
    let mut fx = 56.0;
    let filter_zone = !app.nav_focused && app.lib_zone == 0 && !app.lib_sort_open;
    for (i, f) in LibFilter::ALL.iter().enumerate() {
        let lb = f.label();
        let w = t.measure_width(lb, 20.0, true) + 28.0;
        app.record_hit(fx, 90.0, w, 38.0, HitAction::LibraryFilter(i));
        ui::draw_tab(
            r,
            t,
            fx,
            90.0,
            w,
            38.0,
            lb,
            i == app.lib_filter_idx,
            filter_zone && i == app.lib_bar_focus,
        );
        fx += w + 10.0;
    }

    let sort_lb = app.lib_sort.label();
    let sw = (t.measure_width(sort_lb, 20.0, true) + 52.0).max(144.0);
    let sx = 1864.0 - sw;
    app.record_hit(sx, 90.0, sw, 38.0, HitAction::LibrarySortBtn);
    ui::draw_dropdown_btn(
        r,
        t,
        sx,
        90.0,
        sw,
        38.0,
        sort_lb,
        false,
        filter_zone && app.lib_bar_focus == LibFilter::ALL.len(),
        app.lib_sort_open,
    );

    let items: Vec<_> = app.filtered_library().into_iter().cloned().collect();
    let grid_idx = app.lib_grid_idx.min(items.len().saturating_sub(1));

    // Compact 1-line focused metadata strip
    if let Some(fi) = items.get(grid_idx) {
        t.draw_text(r, &fi.name, 56.0, 148.0, 24.0, 900.0, true, palette::INK);
        let tw = t.measure_width(&fi.name, 24.0, true);
        r.fill_rect(56.0 + tw + 18.0, 162.0, 1808.0 - tw - 18.0, 1.0, palette::LINE);
    }

    // Dense 6-column poster grid (2 full rows)
    let cols = 6usize;
    let pw = 276.0;
    let ph = 398.0;
    let gap = 22.0;
    let focus_row = grid_idx / cols;
    let total_rows = items.len().div_ceil(cols);
    let start_row = focus_row.min(total_rows.saturating_sub(2));

    for vr in 0..2 {
        let row = start_row + vr;
        for col in 0..cols {
            let idx = row * cols + col;
            let Some(it) = items.get(idx) else { break };
            let cx = 56.0 + col as f32 * (pw + gap);
            let cy = 196.0 + vr as f32 * (ph + gap);
            app.record_hit(cx, cy, pw, ph, HitAction::LibraryCard(idx));
            let day = app.format_drop_day_short(&it.id);
            let tag = if !day.is_empty() {
                day
            } else if it.is_watched() {
                "✓".into()
            } else {
                String::new()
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
                it.progress_fraction(),
                !app.nav_focused && !app.lib_sort_open && app.lib_zone == 1 && idx == grid_idx,
            );
        }
    }

    // Rolling +2-row buffer lookahead on Library (follows start_row everywhere)
    let anchor = (3u64 << 56) | ((start_row as u64) << 32) | ((items.len().min(0xFFFF)) as u64);
    tex.sync_prefetch_anchor(anchor);
    let pre_start = (start_row + 2) * cols;
    let pre_end = ((start_row + 4) * cols).min(items.len());
    for it in &items[pre_start.min(pre_end)..pre_end] {
        tex.prefetch(&it.poster, TexTier::Card);
    }
    if start_row > 0 {
        let up_start = (start_row - 1) * cols;
        let up_end = (start_row * cols).min(items.len());
        for it in &items[up_start.min(up_end)..up_end] {
            tex.prefetch(&it.poster, TexTier::Card);
        }
    }

    // Library Sort dropdown overlay
    if app.lib_sort_open {
        let labels: Vec<String> = LibSort::ALL.iter().map(|s| s.label().to_string()).collect();
        let sel = LibSort::ALL
            .iter()
            .position(|&s| s == app.lib_sort)
            .unwrap_or(0);
        ui::draw_dropdown_menu(
            app,
            r,
            t,
            sx,
            134.0,
            sw.max(180.0),
            &labels,
            sel,
            app.lib_sort_menu_idx,
            HitAction::LibrarySortItem,
        );
    }

    // Hold-OK Library action overlay (Mark Watched/Unwatched, Remove)
    if app.lib_action_menu {
        app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
        app.record_hit(720.0, 400.0, 480.0, 210.0, HitAction::PopupBody);
        r.fill_rect(720.0, 400.0, 480.0, 210.0, palette::PANEL);
        r.stroke_rect(720.0, 400.0, 480.0, 210.0, 1.5, palette::LINE_HI);
        app.record_hit(744.0, 434.0, 432.0, 56.0, HitAction::LibraryActionItem(0));
        ui::draw_list_row(r, t, 744.0, 434.0, 432.0, 56.0, "Toggle Watched", "", app.lib_action_idx == 0);
        app.record_hit(744.0, 504.0, 432.0, 56.0, HitAction::LibraryActionItem(1));
        ui::draw_list_row(r, t, 744.0, 504.0, 432.0, 56.0, "Remove from Library", "", app.lib_action_idx == 1);
    }
}

pub fn handle_library_key(app: &mut App, key: RemoteKey) {
    if app.lib_sort_open {
        match key {
            RemoteKey::Up => app.lib_sort_menu_idx = app.lib_sort_menu_idx.saturating_sub(1),
            RemoteKey::Down => {
                if app.lib_sort_menu_idx + 1 < LibSort::ALL.len() {
                    app.lib_sort_menu_idx += 1;
                }
            }
            RemoteKey::Ok => {
                app.lib_sort = LibSort::ALL[app.lib_sort_menu_idx.min(LibSort::ALL.len() - 1)];
                app.lib_grid_idx = 0;
                app.lib_sort_open = false;
            }
            RemoteKey::Back | RemoteKey::Left | RemoteKey::Right => app.lib_sort_open = false,
            _ => {}
        }
        return;
    }

    if app.lib_action_menu {
        match key {
            RemoteKey::Up => app.lib_action_idx = 0,
            RemoteKey::Down => app.lib_action_idx = 1,
            RemoteKey::Back => app.lib_action_menu = false,
            RemoteKey::Ok => {
                let target_id = app
                    .filtered_library()
                    .get(app.lib_grid_idx)
                    .map(|i| i.id.clone());
                if let Some(id) = target_id {
                    if let Some(li) = app.library.iter_mut().find(|l| l.id == id) {
                        let now = stremio::now_iso();
                        if app.lib_action_idx == 0 {
                            if li.is_watched() {
                                li.state.flagged_watched = 0;
                                li.state.times_watched = 0;
                                li.state.time_offset = 0;
                            } else {
                                li.state.flagged_watched = 1;
                                li.state.times_watched = li.state.times_watched.max(1);
                            }
                        } else {
                            li.removed = true;
                        }
                        li.mtime = now;
                        let clone = li.clone();
                        app.persist_library_and_sync(&clone);
                        app.rebuild_cw();
                    }
                }
                app.lib_action_menu = false;
            }
            _ => {}
        }
        return;
    }

    if app.nav_focused {
        handle_nav_bar_key(app, key);
        return;
    }

    let count = app.filtered_library().len();
    let cols = 6usize;

    if app.lib_zone == 0 {
        let sort_pos = LibFilter::ALL.len();
        match key {
            RemoteKey::Up | RemoteKey::Back => app.focus_nav_bar(),
            RemoteKey::Down => {
                if count > 0 {
                    app.lib_zone = 1;
                    app.lib_grid_idx = app.lib_grid_idx.min(count - 1);
                }
            }
            RemoteKey::Left => {
                app.lib_bar_focus = app.lib_bar_focus.saturating_sub(1);
                if app.lib_bar_focus < sort_pos {
                    app.lib_filter_idx = app.lib_bar_focus;
                    app.lib_grid_idx = 0;
                }
            }
            RemoteKey::Right => {
                app.lib_bar_focus = (app.lib_bar_focus + 1).min(sort_pos);
                if app.lib_bar_focus < sort_pos {
                    app.lib_filter_idx = app.lib_bar_focus;
                    app.lib_grid_idx = 0;
                }
            }
            RemoteKey::Ok => {
                if app.lib_bar_focus == sort_pos {
                    app.lib_sort_open = true;
                    app.lib_sort_menu_idx = LibSort::ALL
                        .iter()
                        .position(|&s| s == app.lib_sort)
                        .unwrap_or(0);
                } else {
                    app.lib_filter_idx = app.lib_bar_focus;
                    app.lib_grid_idx = 0;
                }
            }
            _ => {}
        }
        return;
    }

    match key {
        RemoteKey::Up => {
            if app.lib_grid_idx < cols {
                app.lib_zone = 0;
                app.lib_bar_focus = app.lib_filter_idx;
            } else {
                app.lib_grid_idx -= cols;
            }
        }
        RemoteKey::Down => {
            let total_rows = count.div_ceil(cols);
            let cur_row = app.lib_grid_idx / cols;
            if app.lib_grid_idx + cols < count {
                app.lib_grid_idx += cols;
            } else if cur_row + 1 < total_rows && count > 0 {
                app.lib_grid_idx = count - 1;
            }
        }
        RemoteKey::Left => app.lib_grid_idx = app.lib_grid_idx.saturating_sub(1),
        RemoteKey::Right => {
            if app.lib_grid_idx + 1 < count {
                app.lib_grid_idx += 1;
            }
        }
        RemoteKey::Ok => {
            let chosen = app.filtered_library().get(app.lib_grid_idx).map(|i| MediaItem {
                id: i.id.clone(),
                media_type: i.media_type.clone(),
                name: i.name.clone(),
                poster: i.poster.clone(),
                background: i.background.clone(),
                ..Default::default()
            });
            if let Some(m) = chosen {
                app.open_detail(m);
            }
        }
        RemoteKey::OkHold => {
            if app.lib_grid_idx < count {
                app.lib_action_menu = true;
                app.lib_action_idx = 0;
            }
        }
        RemoteKey::Back => app.focus_nav_bar(),
        _ => {}
    }
}

// ======================== SCREEN 6: SEARCH ========================

const SEARCH_KEYS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

pub fn draw_search(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    ui::draw_floating_nav(app, r, t, 1);

    let lx = 56.0;
    let lw = 480.0;

    // Query display box (clickable on desktop/mobile to lock direct text entry)
    let search_typing = app.wants_direct_text_input()
        || (!app.env.caps.direct_text_input && !app.nav_focused && app.search_zone <= 2);
    let search_hover = app.hover_hit == Some(HitAction::SearchInput);
    app.record_hit(lx, 100.0, lw, 54.0, HitAction::SearchInput);
    r.fill_rect(
        lx,
        100.0,
        lw,
        54.0,
        if search_typing { palette::SURFACE_HI } else { palette::PANEL },
    );
    r.stroke_rect(
        lx,
        100.0,
        lw,
        54.0,
        if search_typing { 2.0 } else { 1.0 },
        if search_typing {
            palette::INK
        } else if search_hover {
            palette::LINE_HI
        } else {
            palette::LINE
        },
    );
    let q_disp = if search_typing {
        format!("{}|", app.search_query)
    } else if app.search_query.is_empty() {
        "Search".to_string()
    } else {
        app.search_query.clone()
    };
    let q_col = if app.search_query.is_empty() && !search_typing {
        palette::MUTED
    } else {
        palette::INK
    };
    t.draw_text(r, &q_disp, lx + 16.0, 114.0, 26.0, lw - 32.0, false, q_col);

    // Horizontal quick suggestions right underneath (top 3 results, 1 tap above keyboard)
    let mut sx = lx;
    for i in 0..3 {
        let Some(it) = app.search_items.get(i) else { break };
        let sw = 154.0;
        let foc = !app.nav_focused && app.search_zone == 0 && app.search_sug_idx == i;
        app.record_hit(sx, 168.0, sw, 36.0, HitAction::SearchSug(i));
        ui::draw_tab(r, t, sx, 168.0, sw, 36.0, &it.name, false, foc);
        sx += sw + 9.0;
    }

    // Full 6x6 A-Z + 0-9 crisp 90-degree keyboard (zero 123 mode toggle)
    let kw = 74.0;
    let kh = 62.0;
    let gap = 7.0;
    let ky0 = 224.0;
    for (i, &ch) in SEARCH_KEYS.iter().enumerate() {
        let col = i % 6;
        let row = i / 6;
        let kx = lx + col as f32 * (kw + gap);
        let ky = ky0 + row as f32 * (kh + gap);
        app.record_hit(kx, ky, kw, kh, HitAction::SearchKb(i));
        let foc = !app.nav_focused && app.search_zone == 1 && app.search_kb_idx == i;
        r.fill_rect(kx, ky, kw, kh, if foc { palette::INK } else { palette::CARD });
        if !foc {
            r.stroke_rect(kx, ky, kw, kh, 1.0, palette::LINE);
        }
        let s = (ch as char).to_string();
        t.draw_centered(
            r,
            &s,
            kx,
            ky + 17.0,
            24.0,
            kw,
            foc,
            if foc { palette::INK_INV } else { palette::INK },
        );
    }

    // 3-key action row: Space / Del / Clear
    let ay = ky0 + 6.0 * (kh + gap) + 8.0;
    let aw = (lw - 2.0 * gap) / 3.0;
    for (i, lb) in ["Space", "Del", "Clear"].iter().enumerate() {
        let ax = lx + i as f32 * (aw + gap);
        app.record_hit(ax, ay, aw, 52.0, HitAction::SearchAct(i));
        let foc = !app.nav_focused && app.search_zone == 2 && app.search_act_idx == i;
        r.fill_rect(ax, ay, aw, 52.0, if foc { palette::INK } else { palette::CARD });
        if !foc {
            r.stroke_rect(ax, ay, aw, 52.0, 1.0, palette::LINE);
        }
        t.draw_centered(
            r,
            lb,
            ax,
            ay + 14.0,
            22.0,
            aw,
            foc,
            if foc { palette::INK_INV } else { palette::INK_DIM },
        );
    }

    // Quiet 1px vertical divider
    r.fill_rect(lx + lw + 28.0, 100.0, 1.0, 910.0, palette::LINE);

    // Right 4-column poster results grid with IMDb ratings
    let rx = lx + lw + 58.0;
    let pw = 298.0;
    let ph = 428.0;
    let rgap = 22.0;
    let focus_row = app.search_grid_idx / 4;
    let total_rows = app.search_items.len().div_ceil(4);
    let start_row = focus_row.min(total_rows.saturating_sub(2));
    for vr in 0..2 {
        let row = start_row + vr;
        for col in 0..4 {
            let idx = row * 4 + col;
            let Some(it) = app.search_items.get(idx) else { break };
            let cx = rx + col as f32 * (pw + rgap);
            let cy = 100.0 + vr as f32 * (ph + rgap);
            app.record_hit(cx, cy, pw, ph, HitAction::SearchCard(idx));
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
                &it.imdb_rating,
                0.0,
                !app.nav_focused && app.search_zone == 3 && app.search_grid_idx == idx,
            );
        }
    }

    // Rolling +2-row buffer lookahead on Search (follows start_row everywhere)
    let anchor = (4u64 << 56)
        | ((start_row as u64) << 32)
        | ((app.search_gen & 0xFFFF) << 16)
        | ((app.search_items.len().min(0xFFFF)) as u64);
    tex.sync_prefetch_anchor(anchor);
    let pre_start = (start_row + 2) * 4;
    let pre_end = ((start_row + 4) * 4).min(app.search_items.len());
    for it in &app.search_items[pre_start.min(pre_end)..pre_end] {
        tex.prefetch(&it.poster, TexTier::Card);
    }
}

pub fn handle_search_key(app: &mut App, key: RemoteKey) {
    if app.nav_focused {
        handle_nav_bar_key(app, key);
        return;
    }

    match app.search_zone {
        0 => match key {
            RemoteKey::Up | RemoteKey::Back => app.focus_nav_bar(),
            RemoteKey::Down => app.search_zone = 1,
            RemoteKey::Left => app.search_sug_idx = app.search_sug_idx.saturating_sub(1),
            RemoteKey::Right => {
                if app.search_sug_idx + 1 < app.search_items.len().min(3) {
                    app.search_sug_idx += 1;
                } else if !app.search_items.is_empty() {
                    app.search_zone = 3;
                    app.text_input_focused = false;
                }
            }
            RemoteKey::Ok => {
                if let Some(it) = app.search_items.get(app.search_sug_idx).cloned() {
                    app.open_detail(it);
                }
            }
            _ => {}
        },
        1 => match key {
            RemoteKey::Up => {
                if app.search_kb_idx < 6 {
                    if !app.search_items.is_empty() {
                        app.search_zone = 0;
                        app.text_input_focused = false;
                    } else {
                        app.text_input_focused = false;
                        app.focus_nav_bar();
                    }
                } else {
                    app.search_kb_idx -= 6;
                }
            }
            RemoteKey::Down => {
                if app.search_kb_idx + 6 < SEARCH_KEYS.len() {
                    app.search_kb_idx += 6;
                } else {
                    app.search_zone = 2;
                    app.search_act_idx = ((app.search_kb_idx % 6) / 2).min(2);
                }
            }
            RemoteKey::Left => app.search_kb_idx = app.search_kb_idx.saturating_sub(1),
            RemoteKey::Right => {
                if app.search_kb_idx % 6 == 5 && !app.search_items.is_empty() {
                    app.search_zone = 3;
                    app.text_input_focused = false;
                } else if app.search_kb_idx + 1 < SEARCH_KEYS.len() {
                    app.search_kb_idx += 1;
                }
            }
            RemoteKey::Ok => {
                let ch = (SEARCH_KEYS[app.search_kb_idx] as char).to_ascii_lowercase();
                app.search_query.push(ch);
                app.refresh_search_bg();
            }
            RemoteKey::Back => {
                if app.text_input_focused {
                    app.text_input_focused = false;
                } else {
                    app.focus_nav_bar();
                }
            }
            _ => {}
        },
        2 => match key {
            RemoteKey::Up => app.search_zone = 1,
            RemoteKey::Left => app.search_act_idx = app.search_act_idx.saturating_sub(1),
            RemoteKey::Right => {
                if app.search_act_idx == 2 && !app.search_items.is_empty() {
                    app.search_zone = 3;
                    app.text_input_focused = false;
                } else {
                    app.search_act_idx = (app.search_act_idx + 1).min(2);
                }
            }
            RemoteKey::Ok => {
                match app.search_act_idx {
                    0 => app.search_query.push(' '),
                    1 => {
                        app.search_query.pop();
                    }
                    _ => app.search_query.clear(),
                }
                app.refresh_search_bg();
            }
            RemoteKey::Back => {
                app.text_input_focused = false;
                app.focus_nav_bar();
            }
            _ => {}
        },
        _ => match key {
            RemoteKey::Up => {
                if app.search_grid_idx < 4 {
                    app.focus_nav_bar();
                } else {
                    app.search_grid_idx -= 4;
                }
            }
            RemoteKey::Down => {
                if app.search_grid_idx + 4 < app.search_items.len() {
                    app.search_grid_idx += 4;
                }
            }
            RemoteKey::Left => {
                if app.search_grid_idx % 4 == 0 {
                    app.search_zone = 1;
                    app.text_input_focused = app.env.caps.direct_text_input;
                } else {
                    app.search_grid_idx -= 1;
                }
            }
            RemoteKey::Right => {
                if app.search_grid_idx + 1 < app.search_items.len() {
                    app.search_grid_idx += 1;
                }
            }
            RemoteKey::Ok => {
                if let Some(it) = app.search_items.get(app.search_grid_idx).cloned() {
                    app.open_detail(it);
                }
            }
            RemoteKey::Back => {
                app.search_zone = 1;
                app.text_input_focused = app.env.caps.direct_text_input;
            }
            _ => {}
        },
    }
}

pub fn handle_nav_bar_key(app: &mut App, key: RemoteKey) {
    match key {
        RemoteKey::Left => app.nav_idx = app.nav_idx.saturating_sub(1),
        RemoteKey::Right => app.nav_idx = (app.nav_idx + 1).min(4),
        RemoteKey::Down => app.nav_focused = false,
        RemoteKey::Ok => app.switch_nav_tab(app.nav_idx),
        RemoteKey::Back => {
            if app.screen != Screen::Home {
                app.switch_nav_tab(3);
            } else if app.env.caps.pointer_enabled {
                app.nav_focused = false;
            } else {
                app.running = false;
            }
        }
        _ => {}
    }
}
