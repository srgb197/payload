use crate::charts::{
    compute_cumulative_targets, compute_hourly_targets, compute_monthly_targets,
    compute_weekly_targets, draw_cumulative_chart, draw_daily_heatmap, draw_hourly_rhythm,
    draw_monthly_chart, draw_weekly_chart, format_compact_tokens, format_exact_tokens,
    format_full_date, format_hour_label, format_usd, metric_unit, paint_chevron,
    paint_floating_tooltip, AppTheme, ThemePalette, TooltipRequest, AVATAR_BG, BG_COLOR,
    BORDER_COLOR, BORDER_HOVER, DIVIDER_COLOR, MODAL_BG, SURFACE_COLOR, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use crate::data::{
    build_compare_result, build_stats_for_profile, compute_initials, get_session_detail,
    load_store, normalize_handle, normalize_model_family, resolve_root_session_id,
    save_snapshot_cache, save_store, scan_raw_sessions, short_model_label, AgentSource,
    CompareResult, ParsedTranscript, ProfileRecord, RawScan, SessionDetail, StatsPayload,
};
use base64::Engine;
use chrono::{DateTime, Local, Utc};
use egui::{
    Align, Align2, Color32, ColorImage, CursorIcon, FontId, Id, Layout, Pos2, Rect, Response,
    RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, TextureHandle, TextureOptions, Ui,
    Vec2,
};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityTab {
    Daily,
    Weekly,
    Monthly,
    Cumulative,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionFilter {
    All,
    Main,
    Subagents,
}

#[derive(Clone)]
pub struct AnimatedNumber {
    start_val: u64,
    target_val: u64,
    started_at: Instant,
    duration: Duration,
    initialized: bool,
}

impl Default for AnimatedNumber {
    fn default() -> Self {
        Self {
            start_val: 0,
            target_val: 0,
            started_at: Instant::now(),
            duration: Duration::from_millis(460),
            initialized: false,
        }
    }
}

impl AnimatedNumber {
    fn new_settled(val: u64) -> Self {
        let dur = Duration::from_millis(460);
        Self {
            start_val: val,
            target_val: val,
            started_at: Instant::now() - dur,
            duration: dur,
            initialized: true,
        }
    }

    fn set(&mut self, next: u64) {
        if !self.initialized {
            self.start_val = 0;
            self.target_val = next;
            self.started_at = Instant::now();
            self.initialized = true;
        } else if self.target_val != next {
            self.start_val = self.current();
            self.target_val = next;
            self.started_at = Instant::now();
        }
    }

    fn current(&self) -> u64 {
        let elapsed = self.started_at.elapsed().as_secs_f64();
        let dur = self.duration.as_secs_f64().max(0.01);
        let p = (elapsed / dur).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - p).powi(3);
        let v = self.start_val as f64 + (self.target_val as f64 - self.start_val as f64) * eased;
        v.round().max(0.0) as u64
    }

    pub fn is_animating(&self) -> bool {
        self.initialized && self.started_at.elapsed() < self.duration
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_f32(a.r() as f32, b.r() as f32, t).round() as u8,
        lerp_f32(a.g() as f32, b.g() as f32, t).round() as u8,
        lerp_f32(a.b() as f32, b.b() as f32, t).round() as u8,
        lerp_f32(a.a() as f32, b.a() as f32, t).round() as u8,
    )
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn anim_hover(ctx: &egui::Context, id: Id, hovered: bool) -> f32 {
    ctx.animate_bool_with_time(id, hovered, 0.16)
}

fn anim_press_scale(ctx: &egui::Context, id: Id, pressed: bool) -> f32 {
    let p = ctx.animate_bool_with_time(id, pressed, 0.11);
    1.0 - 0.038 * p
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProjectSort {
    Recent,
    Tokens,
    Cost,
    Chats,
}

pub enum ActiveModal {
    None,
    SessionDetail(SessionDetail),
    Settings {
        display_name: String,
        handle: String,
        pending_avatar: Option<Option<String>>,
        refresh_feedback: Option<(String, Instant)>,
    },
    NewProfile {
        display_name: String,
        handle: String,
    },
    Compare {
        a_id: String,
        b_id: String,
        data: CompareResult,
    },
    ProjectPicker {
        search: String,
        sort: ProjectSort,
        sort_anim: f32,
        draft: Vec<String>,
    },
}

pub struct PayloadApp {
    pub shared_cache: Arc<Mutex<HashMap<String, ParsedTranscript>>>,
    pub shared_scan: Arc<Mutex<Arc<RawScan>>>,
    pub rx: Receiver<StatsPayload>,
    pub stats: StatsPayload,
    pub active_profile_id: String,
    pub output_only: bool,
    pub mode_anim: f32,
    pub wide_mode: bool,
    pub wide_anim: f32,
    pub theme: AppTheme,
    pub palette: ThemePalette,
    pub watched_projects: Vec<String>,
    pub active_tab: ActivityTab,
    pub panel_anim_start: Instant,
    pub session_filter: SessionFilter,
    pub filter_anim: f32,
    pub search_query: String,
    pub selected_project: Option<String>,
    pub selected_model: Option<String>,
    pub source_filter: Option<AgentSource>,
    pub focus_search_next: bool,
    pub move_mode: bool,
    pub move_bar_anim: f32,
    pub selected_sessions: HashSet<String>,
    pub bulk_target_profile: String,
    pub profile_menu_open: bool,
    pub menu_anim: f32,
    pub modal: ActiveModal,
    pub modal_anim: f32,
    pub compare_anim: f32,
    pub open_dropdown: Option<String>,
    pub has_initial_data: bool,
    pub did_post_frame_trim: bool,
    // Kinetic smooth scroll state
    pub scroll_current_y: f32,
    pub scroll_target_y: f32,
    pub scroll_max_y: f32,
    // Persistent chart morphing state (no collapse-to-zero on Total/Output switch)
    pub hourly_norms: Vec<f32>,
    pub weekly_norms: Vec<f32>,
    pub monthly_norms: Vec<f32>,
    pub cumulative_norms: Vec<f32>,
    pub avatar_textures: HashMap<String, (String, TextureHandle)>,
    pub hover_tip_key: Option<String>,
    pub hover_tip_since: Instant,
    pub start_instant: Instant,
    // Animated numbers
    pub anim_lifetime: AnimatedNumber,
    pub anim_peak: AnimatedNumber,
    pub anim_longest: AnimatedNumber,
    pub anim_current: AnimatedNumber,
    pub anim_today: AnimatedNumber,
    pub anim_week: AnimatedNumber,
    pub anim_month: AnimatedNumber,
    pub anim_year: AnimatedNumber,
}

impl PayloadApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared_cache: Arc<Mutex<HashMap<String, ParsedTranscript>>>,
        shared_scan: Arc<Mutex<Arc<RawScan>>>,
        rx: Receiver<StatsPayload>,
        initial: StatsPayload,
        initial_wide: bool,
        initial_theme: AppTheme,
        initial_watched: Vec<String>,
        loaded_from_snapshot: bool,
    ) -> Self {
        let initial_palette = initial_theme.palette();
        configure_fonts_and_style(&cc.egui_ctx, initial_palette);
        let active_id = initial.active_profile_id.clone();
        let bulk_target = initial
            .profiles
            .iter()
            .find(|p| p.id != active_id)
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "main".to_string());

        let (
            hourly_norms,
            weekly_norms,
            monthly_norms,
            cumulative_norms,
            panel_anim_start,
            anim_lifetime,
            anim_peak,
            anim_longest,
            anim_current,
            anim_today,
            anim_week,
            anim_month,
            anim_year,
        ) = if loaded_from_snapshot {
            let s = &initial.summary;
            (
                compute_hourly_targets(&initial.hourly, false),
                compute_weekly_targets(&initial.weekly, false),
                compute_monthly_targets(&initial.monthly, false),
                compute_cumulative_targets(&initial.cumulative, false),
                Instant::now() - Duration::from_secs(2),
                AnimatedNumber::new_settled(s.lifetime_tokens),
                AnimatedNumber::new_settled(s.peak_tokens),
                AnimatedNumber::new_settled(s.longest_streak as u64),
                AnimatedNumber::new_settled(s.current_streak as u64),
                AnimatedNumber::new_settled(s.today_tokens),
                AnimatedNumber::new_settled(s.this_week_tokens),
                AnimatedNumber::new_settled(s.this_month_tokens),
                AnimatedNumber::new_settled(s.this_year_tokens),
            )
        } else {
            (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Instant::now(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
                AnimatedNumber::default(),
            )
        };

        let mut app = Self {
            shared_cache,
            shared_scan,
            rx,
            stats: initial,
            active_profile_id: active_id,
            output_only: false,
            mode_anim: 0.0,
            wide_mode: initial_wide,
            wide_anim: if initial_wide { 1.0 } else { 0.0 },
            theme: initial_theme,
            palette: initial_palette,
            watched_projects: initial_watched,
            active_tab: ActivityTab::Daily,
            panel_anim_start,
            session_filter: SessionFilter::All,
            filter_anim: 0.0,
            search_query: String::new(),
            selected_project: None,
            selected_model: None,
            source_filter: None,
            focus_search_next: false,
            move_mode: false,
            move_bar_anim: 0.0,
            selected_sessions: HashSet::new(),
            bulk_target_profile: bulk_target,
            profile_menu_open: false,
            menu_anim: 0.0,
            modal: ActiveModal::None,
            modal_anim: 0.0,
            compare_anim: 0.0,
            open_dropdown: None,
            has_initial_data: loaded_from_snapshot,
            did_post_frame_trim: false,
            scroll_current_y: 0.0,
            scroll_target_y: 0.0,
            scroll_max_y: 0.0,
            hourly_norms,
            weekly_norms,
            monthly_norms,
            cumulative_norms,
            avatar_textures: HashMap::new(),
            hover_tip_key: None,
            hover_tip_since: Instant::now(),
            start_instant: Instant::now(),
            anim_lifetime,
            anim_peak,
            anim_longest,
            anim_current,
            anim_today,
            anim_week,
            anim_month,
            anim_year,
        };
        if !loaded_from_snapshot {
            app.sync_animated_numbers();
        }
        app
    }

    fn sync_animated_numbers(&mut self) {
        let s = &self.stats.summary;
        let out = self.output_only;
        self.anim_lifetime
            .set(if out { s.output_tokens } else { s.lifetime_tokens });
        self.anim_peak
            .set(if out { s.output_peak_tokens } else { s.peak_tokens });
        self.anim_longest.set(s.longest_streak as u64);
        self.anim_current.set(s.current_streak as u64);
        self.anim_today
            .set(if out { s.output_today_tokens } else { s.today_tokens });
        self.anim_week.set(if out {
            s.output_this_week_tokens
        } else {
            s.this_week_tokens
        });
        self.anim_month.set(if out {
            s.output_this_month_tokens
        } else {
            s.this_month_tokens
        });
        self.anim_year.set(if out {
            s.output_this_year_tokens
        } else {
            s.this_year_tokens
        });
    }

    fn apply_stats(&mut self, next: StatsPayload, replay_charts: bool) {
        self.active_profile_id = next.active_profile_id.clone();
        if !next.profiles.iter().any(|p| p.id == self.bulk_target_profile)
            || self.bulk_target_profile == self.active_profile_id
        {
            self.bulk_target_profile = next
                .profiles
                .iter()
                .find(|p| p.id != self.active_profile_id)
                .map(|p| p.id.clone())
                .unwrap_or_else(|| "main".to_string());
        }
        self.stats = next;
        self.sync_animated_numbers();
        if replay_charts {
            self.panel_anim_start = Instant::now();
        }
    }

    fn rescan_now(&mut self, clear_cache: bool, replay_charts: bool) {
        let scan = {
            let mut cache = self.shared_cache.lock().unwrap();
            if clear_cache {
                cache.clear();
            }
            let scan = Arc::new(scan_raw_sessions(&mut cache));
            *self.shared_scan.lock().unwrap() = Arc::clone(&scan);
            scan
        };
        let store = load_store();
        let next = build_stats_for_profile(Some(&self.active_profile_id), &scan, &store);
        save_snapshot_cache(&next);
        self.apply_stats(next, replay_charts);
    }

    fn select_profile(&mut self, profile_id: &str) {
        let mut store = load_store();
        if !store.profiles.iter().any(|p| p.id == profile_id) {
            return;
        }
        store.active_profile_id = profile_id.to_string();
        let _ = save_store(&store);
        self.selected_sessions.clear();
        self.move_mode = false;
        let scan = Arc::clone(&*self.shared_scan.lock().unwrap());
        let next = build_stats_for_profile(Some(profile_id), &scan, &store);
        save_snapshot_cache(&next);
        self.apply_stats(next, true);
    }

    fn delete_profile(&mut self, profile_id: &str) {
        if profile_id == "main" {
            return;
        }
        let mut store = load_store();
        store.profiles.retain(|p| p.id != profile_id);
        store.assignments.retain(|_, v| v != profile_id);
        if store.active_profile_id == profile_id {
            store.active_profile_id = "main".to_string();
        }
        let _ = save_store(&store);
        let scan = Arc::clone(&*self.shared_scan.lock().unwrap());
        let next = build_stats_for_profile(Some(&store.active_profile_id), &scan, &store);
        save_snapshot_cache(&next);
        self.apply_stats(next, true);
    }

    fn assign_sessions(&mut self, session_ids: &[String], target_profile_id: &str) {
        let mut store = load_store();
        if !store.profiles.iter().any(|p| p.id == target_profile_id) {
            return;
        }
        let scan = Arc::clone(&*self.shared_scan.lock().unwrap());
        for sid in session_ids {
            let root_id = resolve_root_session_id(sid, &scan.meta_map);
            if target_profile_id == "main" {
                store.assignments.remove(&root_id);
                store.assignments.remove(sid);
            } else {
                store.assignments.insert(root_id, target_profile_id.to_string());
            }
        }
        let _ = save_store(&store);
        let next = build_stats_for_profile(Some(&self.active_profile_id), &scan, &store);
        save_snapshot_cache(&next);
        self.apply_stats(next, true);
    }

    fn set_wide_mode(&mut self, wide: bool) {
        if self.wide_mode != wide {
            self.wide_mode = wide;
            let mut store = load_store();
            store.wide_mode = wide;
            let _ = save_store(&store);
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, theme: AppTheme) {
        if self.theme != theme {
            self.theme = theme;
            let mut store = load_store();
            store.theme = theme.id().to_string();
            let _ = save_store(&store);
            let mut style = (*ctx.style()).clone();
            let p = theme.palette();
            style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.l3);
            style.visuals.selection.bg_fill =
                Color32::from_rgba_unmultiplied(p.l3.r(), p.l3.g(), p.l3.b(), 90);
            style.visuals.selection.stroke = Stroke::new(1.0, p.l4);
            ctx.set_style(style);
        }
    }

    fn resolved_watched_projects(&self) -> Vec<String> {
        let mut out = Vec::new();
        for w in &self.watched_projects {
            if self.stats.projects.iter().any(|p| &p.workspace == w) && !out.contains(w) {
                out.push(w.clone());
                if out.len() >= 4 {
                    return out;
                }
            }
        }
        // Fill remaining slots with top real named workspaces (skipping "Unassigned" unless nothing else)
        for p in &self.stats.projects {
            if p.workspace != "Unassigned" && !out.contains(&p.workspace) {
                out.push(p.workspace.clone());
                if out.len() >= 4 {
                    return out;
                }
            }
        }
        for p in &self.stats.projects {
            if !out.contains(&p.workspace) {
                out.push(p.workspace.clone());
                if out.len() >= 4 {
                    break;
                }
            }
        }
        out
    }

    fn set_watched_projects(&mut self, projects: Vec<String>) {
        let trimmed: Vec<String> = projects.into_iter().take(4).collect();
        self.watched_projects = trimmed.clone();
        let mut store = load_store();
        store.watched_projects = trimmed;
        let _ = save_store(&store);
    }

    fn get_or_load_avatar(
        &mut self,
        ctx: &egui::Context,
        profile_id: &str,
        data_url: Option<&str>,
    ) -> Option<TextureHandle> {
        get_or_load_avatar_cached(&mut self.avatar_textures, ctx, profile_id, data_url)
    }

    fn draw_avatar(
        &mut self,
        ui: &mut Ui,
        profile_id: &str,
        initials: &str,
        avatar_data_url: Option<&str>,
        diameter: f32,
        font_size: f32,
        clickable: bool,
    ) -> Response {
        let sense = if clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), sense);
        if clickable && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let tex = self.get_or_load_avatar(ui.ctx(), profile_id, avatar_data_url);
        let painter = ui.painter();

        let hover_t = if clickable {
            anim_hover(ui.ctx(), Id::new(("avatar_hover", profile_id, diameter as i32)), resp.hovered())
        } else {
            0.0
        };
        let scale = 1.0 + 0.032 * hover_t;
        let draw_diam = diameter * scale;
        let draw_rect = Rect::from_center_size(rect.center(), Vec2::splat(draw_diam));

        if clickable && hover_t > 0.01 {
            painter.circle_stroke(
                rect.center(),
                draw_diam * 0.5 + 1.5,
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(255, 255, 255, (44.0 * hover_t) as u8)),
            );
        }

        if let Some(t) = tex {
            painter.image(
                t.id(),
                draw_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.circle_filled(rect.center(), draw_diam * 0.5, AVATAR_BG);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                initials,
                FontId::proportional(font_size * scale),
                TEXT_PRIMARY,
            );
        }
        resp
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                if self.open_dropdown.is_some() {
                    self.open_dropdown = None;
                    return;
                }
                if !matches!(self.modal, ActiveModal::None) {
                    self.modal = ActiveModal::None;
                    return;
                }
                if self.profile_menu_open {
                    self.profile_menu_open = false;
                    return;
                }
                if self.move_mode {
                    self.move_mode = false;
                    self.selected_sessions.clear();
                }
                return;
            }
            if wants_kb || i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command {
                return;
            }
            if i.key_pressed(egui::Key::Slash) {
                self.focus_search_next = true;
            } else if i.key_pressed(egui::Key::Num1) {
                self.switch_tab(ActivityTab::Daily);
            } else if i.key_pressed(egui::Key::Num2) {
                self.switch_tab(ActivityTab::Weekly);
            } else if i.key_pressed(egui::Key::Num3) {
                self.switch_tab(ActivityTab::Monthly);
            } else if i.key_pressed(egui::Key::Num4) {
                self.switch_tab(ActivityTab::Cumulative);
            } else if i.key_pressed(egui::Key::T) {
                self.output_only = !self.output_only;
                self.sync_animated_numbers();
            } else if i.key_pressed(egui::Key::R) {
                self.rescan_now(true, true);
            }
        });
    }

    fn switch_tab(&mut self, tab: ActivityTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.panel_anim_start = Instant::now();
        }
    }
}

impl eframe::App for PayloadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drain background watcher updates (replay entrance animation on initial load)
        while let Ok(next) = self.rx.try_recv() {
            if next.active_profile_id == self.active_profile_id {
                let first_load = !self.has_initial_data;
                self.has_initial_data = true;
                self.apply_stats(next, first_load);
            }
        }

        self.handle_keyboard_shortcuts(ctx);

        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let mode_target = if self.output_only { 1.0 } else { 0.0 };
        self.mode_anim += (mode_target - self.mode_anim) * (1.0 - (-dt * 16.0).exp());
        let wide_target = if self.wide_mode { 1.0 } else { 0.0 };
        self.wide_anim += (wide_target - self.wide_anim) * (1.0 - (-dt * 14.0).exp());
        if (wide_target - self.wide_anim).abs() < 0.001 {
            self.wide_anim = wide_target;
        }
        let target_palette = self.theme.palette();
        let theme_morphing = self.palette.l3 != target_palette.l3 || self.palette.l4 != target_palette.l4;
        if theme_morphing {
            self.palette = self.palette.lerp(target_palette, (1.0 - (-dt * 14.0).exp()).clamp(0.0, 1.0));
            if (self.palette.l3.r() as i16 - target_palette.l3.r() as i16).abs() <= 1
                && (self.palette.l3.g() as i16 - target_palette.l3.g() as i16).abs() <= 1
                && (self.palette.l3.b() as i16 - target_palette.l3.b() as i16).abs() <= 1
            {
                self.palette = target_palette;
            }
        }
        let filter_target = match self.session_filter {
            SessionFilter::All => 0.0,
            SessionFilter::Main => 1.0,
            SessionFilter::Subagents => 2.0,
        };
        self.filter_anim += (filter_target - self.filter_anim) * (1.0 - (-dt * 16.0).exp());
        let move_bar_target = if self.move_mode { 1.0 } else { 0.0 };
        self.move_bar_anim += (move_bar_target - self.move_bar_anim) * (1.0 - (-dt * 16.0).exp());
        let menu_target = if self.profile_menu_open { 1.0 } else { 0.0 };
        self.menu_anim += (menu_target - self.menu_anim) * (1.0 - (-dt * 16.0).exp());
        let modal_target = if matches!(self.modal, ActiveModal::None) {
            0.0
        } else {
            1.0
        };
        self.modal_anim += (modal_target - self.modal_anim) * (1.0 - (-dt * 16.0).exp());
        let cmp_target = if matches!(self.modal, ActiveModal::Compare { .. }) {
            1.0
        } else {
            0.0
        };
        self.compare_anim += (cmp_target - self.compare_anim) * (1.0 - (-dt * 11.0).exp());

        // Intercept vertical mouse-wheel deltas on the main dashboard for buttery kinetic smooth scroll
        let can_main_scroll = matches!(self.modal, ActiveModal::None)
            && !self.profile_menu_open
            && self.open_dropdown.is_none();
        if can_main_scroll {
            let wheel_px = ctx.input_mut(|i| {
                let mut dy = 0.0_f32;
                for ev in &mut i.events {
                    if let egui::Event::MouseWheel { delta, unit, .. } = ev {
                        let px = match unit {
                            egui::MouseWheelUnit::Point => delta.y,
                            egui::MouseWheelUnit::Line => delta.y * 42.0,
                            egui::MouseWheelUnit::Page => delta.y * 280.0,
                        };
                        dy += px;
                        delta.y = 0.0;
                    }
                }
                dy
            });
            if wheel_px.abs() > 0.001 {
                self.scroll_target_y = (self.scroll_target_y - wheel_px).clamp(0.0, self.scroll_max_y);
            }
        }
        let scroll_diff = self.scroll_target_y - self.scroll_current_y;
        let is_scrolling = scroll_diff.abs() > 0.25;
        if is_scrolling {
            let alpha = 1.0 - (-dt * 18.0).exp();
            self.scroll_current_y += scroll_diff * alpha;
            if (self.scroll_target_y - self.scroll_current_y).abs() <= 0.25 {
                self.scroll_current_y = self.scroll_target_y;
            }
        }
        let pre_scroll_y = self.scroll_current_y;

        let mut pending_tip: Option<TooltipRequest> = None;
        let mut hovered_tip_key: Option<(String, Rect, String)> = None;
        let mut charts_morphing = false;

        let panel_frame = egui::Frame::none().fill(BG_COLOR);
        egui::CentralPanel::default().frame(panel_frame).show(ctx, |ui| {
            let scroll_out = ScrollArea::vertical()
                .auto_shrink([false, false])
                .vertical_scroll_offset(self.scroll_current_y)
                .show(ui, |ui| {
                    ui.add_space(16.0);

                    // Topbar (Default max 1120px, Wide max 1240px)
                    let full_w = ui.available_width();
                    let top_cap = lerp_f32(1120.0, 1240.0, ease_out_cubic(self.wide_anim));
                    let top_w = full_w.min(top_cap);
                    ui.horizontal(|ui| {
                        let pad = ((full_w - top_w) * 0.5).max(16.0);
                        ui.add_space(pad);
                        ui.allocate_ui_with_layout(
                            Vec2::new((top_w - 32.0).max(300.0), 34.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let switcher_resp = draw_switcher_button(
                                    self,
                                    ui,
                                );
                                if switcher_resp.clicked() {
                                    self.profile_menu_open = !self.profile_menu_open;
                                }
                                if switcher_resp.hovered() {
                                    hovered_tip_key = Some((
                                        "switcher".into(),
                                        switcher_resp.rect,
                                        "Switch between local profiles or create a new one".into(),
                                    ));
                                }

                                ui.add_space(6.0);
                                let cmp_resp = draw_ghost_pill(ui, "Compare", false);
                                if cmp_resp.clicked() {
                                    let first_id = self.active_profile_id.clone();
                                    let second_id = self
                                        .stats
                                        .profiles
                                        .iter()
                                        .find(|p| p.id != first_id)
                                        .map(|p| p.id.clone())
                                        .unwrap_or_else(|| first_id.clone());
                                    let scan = Arc::clone(&*self.shared_scan.lock().unwrap());
                                    let store = load_store();
                                    let data = build_compare_result(&first_id, &second_id, &scan, &store);
                                    self.compare_anim = 0.0;
                                    self.open_dropdown = None;
                                    self.modal = ActiveModal::Compare {
                                        a_id: first_id,
                                        b_id: second_id,
                                        data,
                                    };
                                }
                                if cmp_resp.hovered() {
                                    hovered_tip_key = Some((
                                        "compare".into(),
                                        cmp_resp.rect,
                                        "Compare token usage between two profiles".into(),
                                    ));
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let settings_resp = draw_ghost_pill(ui, "Settings", false);
                                    if settings_resp.clicked() {
                                        self.open_settings_modal();
                                    }
                                    if settings_resp.hovered() {
                                        hovered_tip_key = Some((
                                            "settings".into(),
                                            settings_resp.rect,
                                            "Edit profile, avatar, or refresh token data".into(),
                                        ));
                                    }

                                    ui.add_space(6.0);
                                    let mode_resp = draw_mode_toggle(ui, self.output_only, self.mode_anim);
                                    if mode_resp.0.clicked() {
                                        self.output_only = false;
                                        self.sync_animated_numbers();
                                    }
                                    if mode_resp.1.clicked() {
                                        self.output_only = true;
                                        self.sync_animated_numbers();
                                    }
                                    let toggle_rect = mode_resp.0.rect.union(mode_resp.1.rect);
                                    if mode_resp.0.hovered() || mode_resp.1.hovered() {
                                        hovered_tip_key = Some((
                                            "mode_toggle".into(),
                                            toggle_rect,
                                            "Switch between total processed tokens and output tokens only".into(),
                                        ));
                                    }
                                });
                            },
                        );
                    });

                    ui.add_space(16.0);

                    // Main centered container (Default 772px, Wide 1060px centered — not full-bleed fill)
                    let target_cap = lerp_f32(772.0, 1060.0, ease_out_cubic(self.wide_anim));
                    let container_w = (full_w - 48.0).min(target_cap).max(320.0);
                    let side_pad = ((full_w - container_w) * 0.5).max(24.0);
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.allocate_ui_with_layout(
                            Vec2::new(container_w, 0.0),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.set_width(container_w);

                                // Profile Header
                                let prof = self.stats.profile.clone();
                                let av_resp = self.draw_avatar(
                                    ui,
                                    &prof.id,
                                    &prof.initials,
                                    prof.avatar_data_url.as_deref(),
                                    90.0,
                                    32.0,
                                    true,
                                );
                                if av_resp.clicked() {
                                    self.open_settings_modal();
                                }
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(&prof.display_name)
                                        .size(22.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(&prof.handle)
                                        .size(14.0)
                                        .color(TEXT_SECONDARY),
                                );

                                ui.add_space(26.0);

                                // 4-Column Summary Card
                                let lifetime_val = self.anim_lifetime.current();
                                let peak_val = self.anim_peak.current();
                                let longest_val = self.anim_longest.current();
                                let current_val = self.anim_current.current();
                                let peak_date = if self.output_only {
                                    self.stats.summary.output_peak_date.clone()
                                } else {
                                    self.stats.summary.peak_date.clone()
                                };
                                let unit = metric_unit(self.output_only);

                                let summary_items = [
                                    (
                                        format_compact_tokens(lifetime_val),
                                        "Lifetime tokens",
                                        format!("{} {}", format_exact_tokens(self.anim_lifetime.target_val), unit),
                                    ),
                                    (
                                        format_compact_tokens(peak_val),
                                        "Peak tokens",
                                        peak_date
                                            .as_deref()
                                            .map(|d| format!("{} {} on {}", format_exact_tokens(self.anim_peak.target_val), unit, format_full_date(d)))
                                            .unwrap_or_else(|| format!("0 {}", unit)),
                                    ),
                                    (
                                        format!("{} {}", longest_val, if longest_val == 1 { "day" } else { "days" }),
                                        "Longest streak",
                                        "Longest consecutive run of active coding days".to_string(),
                                    ),
                                    (
                                        format!("{} {}", current_val, if current_val == 1 { "day" } else { "days" }),
                                        "Current streak",
                                        "Current consecutive active days".to_string(),
                                    ),
                                ];
                                if let Some((idx, r, tip)) = draw_four_col_card(ui, container_w, &summary_items, self.palette) {
                                    hovered_tip_key = Some((format!("sum_{idx}"), r, tip));
                                }

                                ui.add_space(46.0);

                                // Token Activity Header + Tabs
                                ui.allocate_ui_with_layout(
                                    Vec2::new(container_w, 26.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new("Token activity")
                                                .size(15.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let tabs = [
                                                (ActivityTab::Cumulative, "Cumulative"),
                                                (ActivityTab::Monthly, "Monthly"),
                                                (ActivityTab::Weekly, "Weekly"),
                                                (ActivityTab::Daily, "Daily"),
                                            ];
                                            for (tab_id, label) in tabs {
                                                let active = self.active_tab == tab_id;
                                                let resp = draw_activity_tab(ui, label, active, self.palette);
                                                if resp.clicked() {
                                                    self.switch_tab(tab_id);
                                                }
                                                ui.add_space(16.0);
                                            }
                                        });
                                    },
                                );

                                ui.add_space(14.0);

                                // Active Chart (fixed stage height across all 4 tabs + smooth morphing)
                                let panel_elapsed = self.panel_anim_start.elapsed().as_secs_f32();
                                let panel_alpha = ease_out_cubic((panel_elapsed / 0.22).clamp(0.0, 1.0));
                                let now_secs = self.start_instant.elapsed().as_secs_f64();

                                let chart_tip = match self.active_tab {
                                    ActivityTab::Daily => draw_daily_heatmap(
                                        ui,
                                        &self.stats.daily,
                                        self.output_only,
                                        now_secs,
                                        panel_alpha,
                                        self.palette,
                                    ),
                                    ActivityTab::Weekly => {
                                        let (tip, moving) = draw_weekly_chart(
                                            ui,
                                            &self.stats.weekly,
                                            self.output_only,
                                            &mut self.weekly_norms,
                                            dt,
                                            panel_alpha,
                                            self.palette,
                                        );
                                        charts_morphing |= moving;
                                        tip
                                    }
                                    ActivityTab::Monthly => {
                                        let (tip, moving) = draw_monthly_chart(
                                            ui,
                                            &self.stats.monthly,
                                            self.output_only,
                                            &mut self.monthly_norms,
                                            dt,
                                            panel_alpha,
                                            self.palette,
                                        );
                                        charts_morphing |= moving;
                                        tip
                                    }
                                    ActivityTab::Cumulative => {
                                        let (tip, moving) = draw_cumulative_chart(
                                            ui,
                                            &self.stats.cumulative,
                                            self.output_only,
                                            &mut self.cumulative_norms,
                                            dt,
                                            panel_alpha,
                                            self.palette,
                                        );
                                        charts_morphing |= moving;
                                        tip
                                    }
                                };
                                if chart_tip.is_some() {
                                    pending_tip = chart_tip;
                                }

                                ui.add_space(34.0);

                                // 4-Column Period Card (Today / Week / Month / Year)
                                let period_items = [
                                    (
                                        format_compact_tokens(self.anim_today.current()),
                                        "Today",
                                        format!("{} {} today", format_exact_tokens(self.anim_today.target_val), unit),
                                    ),
                                    (
                                        format_compact_tokens(self.anim_week.current()),
                                        "This week",
                                        format!("{} {} this week", format_exact_tokens(self.anim_week.target_val), unit),
                                    ),
                                    (
                                        format_compact_tokens(self.anim_month.current()),
                                        "This month",
                                        format!("{} {} this month", format_exact_tokens(self.anim_month.target_val), unit),
                                    ),
                                    (
                                        format_compact_tokens(self.anim_year.current()),
                                        "This year",
                                        format!("{} {} this year", format_exact_tokens(self.anim_year.target_val), unit),
                                    ),
                                ];
                                if let Some((idx, r, tip)) = draw_four_col_card(ui, container_w, &period_items, self.palette) {
                                    hovered_tip_key = Some((format!("per_{idx}"), r, tip));
                                }

                                ui.add_space(34.0);

                                // Equal-height 2-Column Insights Grid (Activity rhythm & Models)
                                let col_gap = 16.0;
                                let col_w = (container_w - col_gap) * 0.5;
                                let card_h = 194.0;
                                ui.horizontal(|ui| {
                                    // Left: Activity rhythm
                                    let (l_rect, l_resp) = ui.allocate_exact_size(Vec2::new(col_w, card_h), Sense::hover());
                                    let lh = anim_hover(ui.ctx(), Id::new("card_rhythm_hover"), l_resp.hovered());
                                    let l_border = lerp_color(BORDER_COLOR, BORDER_HOVER, lh);
                                    ui.painter().rect(
                                        l_rect,
                                        Rounding::same(14.0),
                                        BG_COLOR,
                                        Stroke::new(1.0, l_border),
                                    );
                                    let mut l_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(l_rect.shrink2(Vec2::new(18.0, 16.0)))
                                            .layout(Layout::top_down(Align::LEFT)),
                                    );
                                    l_ui.horizontal(|ui| {
                                        let title_r = ui.label(
                                            RichText::new("Activity rhythm")
                                                .size(15.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        );
                                        if title_r.hovered() {
                                            hovered_tip_key = Some((
                                                "rhythm".into(),
                                                title_r.rect,
                                                "Token usage by hour of day + prompt cache hit rate".into(),
                                            ));
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let peak_h = if self.output_only {
                                                self.stats
                                                    .hourly
                                                    .iter()
                                                    .max_by_key(|h| h.output_tokens)
                                                    .map(|h| h.hour)
                                                    .unwrap_or(self.stats.summary.peak_hour)
                                            } else {
                                                self.stats.summary.peak_hour
                                            };
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}% cache · Peak {}",
                                                    self.stats.summary.cache_hit_rate,
                                                    format_hour_label(peak_h)
                                                ))
                                                .size(12.0)
                                                .color(TEXT_SECONDARY),
                                            );
                                        });
                                    });
                                    l_ui.add_space(12.0);
                                    let (htip, h_moving) = draw_hourly_rhythm(
                                        &mut l_ui,
                                        &self.stats.hourly,
                                        self.output_only,
                                        &mut self.hourly_norms,
                                        dt,
                                        self.palette,
                                    );
                                    charts_morphing |= h_moving;
                                    if let Some(htip) = htip {
                                        pending_tip = Some(htip);
                                    }
                                    l_ui.add_space(8.0);
                                    let (lbl_rect, _) = l_ui.allocate_exact_size(
                                        Vec2::new(l_ui.available_width(), 14.0),
                                        Sense::hover(),
                                    );
                                    let labels = [
                                        ("12 AM", 0.0_f32, Align2::LEFT_CENTER),
                                        ("6 AM", 0.25, Align2::CENTER_CENTER),
                                        ("12 PM", 0.5, Align2::CENTER_CENTER),
                                        ("6 PM", 0.75, Align2::CENTER_CENTER),
                                        ("11 PM", 1.0, Align2::RIGHT_CENTER),
                                    ];
                                    for (lbl, frac, align) in labels {
                                        l_ui.painter().text(
                                            Pos2::new(lbl_rect.left() + lbl_rect.width() * frac, lbl_rect.center().y),
                                            align,
                                            lbl,
                                            FontId::proportional(11.0),
                                            TEXT_SECONDARY,
                                        );
                                    }

                                    ui.add_space(col_gap);

                                    // Right: Models
                                    let (r_rect, r_resp) = ui.allocate_exact_size(Vec2::new(col_w, card_h), Sense::hover());
                                    let rh = anim_hover(ui.ctx(), Id::new("card_models_hover"), r_resp.hovered());
                                    let r_border = lerp_color(BORDER_COLOR, BORDER_HOVER, rh);
                                    ui.painter().rect(
                                        r_rect,
                                        Rounding::same(14.0),
                                        BG_COLOR,
                                        Stroke::new(1.0, r_border),
                                    );
                                    let mut r_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(r_rect.shrink2(Vec2::new(18.0, 16.0)))
                                            .layout(Layout::top_down(Align::LEFT)),
                                    );
                                    r_ui.horizontal(|ui| {
                                        let m_title = ui.label(
                                            RichText::new("Models")
                                                .size(15.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        );
                                        if m_title.hovered() {
                                            hovered_tip_key = Some((
                                                "models_hdr".into(),
                                                m_title.rect,
                                                "Top model families by estimated pay-as-you-go API value".into(),
                                            ));
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let cost_r = ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format_usd(self.stats.summary.estimated_cost_usd))
                                                        .size(12.5)
                                                        .strong()
                                                        .color(self.palette.l4),
                                                );
                                                ui.label(
                                                    RichText::new("Est.")
                                                        .size(12.0)
                                                        .color(TEXT_MUTED),
                                                );
                                            });
                                            if cost_r.response.hovered() {
                                                hovered_tip_key = Some((
                                                    "models_est".into(),
                                                    cost_r.response.rect,
                                                    "Estimated API value if billed pay-as-you-go".into(),
                                                ));
                                            }
                                        });
                                    });
                                    r_ui.add_space(12.0);
                                    let mut clicked_model: Option<String> = None;
                                    for m in self.stats.models.iter().take(4) {
                                        let val = if self.output_only {
                                            m.output_tokens
                                        } else {
                                            m.total_tokens
                                        };
                                        let is_mod_sel = self.selected_model.as_deref() == Some(m.model.as_str());
                                        let (row_rect, row_resp) = r_ui.allocate_exact_size(
                                            Vec2::new(r_ui.available_width(), 30.0),
                                            Sense::click(),
                                        );
                                        if row_resp.hovered() {
                                            r_ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        let mh = anim_hover(r_ui.ctx(), Id::new(("model_row_h", &m.model)), row_resp.hovered());
                                        if is_mod_sel {
                                            r_ui.painter().rect(
                                                row_rect,
                                                Rounding::same(8.0),
                                                Color32::from_rgba_unmultiplied(self.palette.l3.r(), self.palette.l3.g(), self.palette.l3.b(), 28),
                                                Stroke::new(1.0, Color32::from_rgba_unmultiplied(self.palette.l4.r(), self.palette.l4.g(), self.palette.l4.b(), 120)),
                                            );
                                        } else if mh > 0.01 {
                                            r_ui.painter().rect_filled(
                                                row_rect,
                                                Rounding::same(8.0),
                                                Color32::from_rgba_unmultiplied(16, 16, 20, (255.0 * mh) as u8),
                                            );
                                        }
                                        let mut row_ui = r_ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(row_rect.shrink2(Vec2::new(8.0, 0.0)))
                                                .layout(Layout::left_to_right(Align::Center)),
                                        );
                                        row_ui.label(
                                            RichText::new(&m.model)
                                                .size(13.0)
                                                .strong()
                                                .color(if is_mod_sel { self.palette.l4 } else { TEXT_PRIMARY }),
                                        );
                                        row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format_usd(m.estimated_cost_usd))
                                                    .size(13.0)
                                                    .color(lerp_color(self.palette.l3, self.palette.l4, mh)),
                                            );
                                            ui.add_space(14.0);
                                            ui.label(
                                                RichText::new(format_compact_tokens(val))
                                                    .size(13.0)
                                                    .color(TEXT_SECONDARY),
                                            );
                                        });
                                        if row_resp.clicked() {
                                            clicked_model = Some(m.model.clone());
                                        }
                                        if row_resp.hovered() {
                                            hovered_tip_key = Some((
                                                format!("mod_{}", m.model),
                                                row_rect,
                                                format!("{} turns · Click to filter chats", format_exact_tokens(m.turns as u64)),
                                            ));
                                        }
                                        r_ui.add_space(3.0);
                                    }
                                    if let Some(cm) = clicked_model {
                                        if self.selected_model.as_deref() == Some(cm.as_str()) {
                                            self.selected_model = None;
                                        } else {
                                            self.selected_model = Some(cm);
                                        }
                                    }
                                });

                                // Projects Watchlist (4-column card matching Payload summary aesthetic)
                                if !self.stats.projects.is_empty() {
                                    ui.add_space(34.0);
                                    let watched_names = self.resolved_watched_projects();
                                    let watched_items: Vec<_> = watched_names
                                        .iter()
                                        .filter_map(|name| {
                                            self.stats.projects.iter().find(|p| &p.workspace == name).cloned()
                                        })
                                        .collect();

                                    ui.allocate_ui_with_layout(
                                        Vec2::new(container_w, 28.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            let pt = ui.label(
                                                RichText::new("Projects")
                                                    .size(15.0)
                                                    .strong()
                                                    .color(TEXT_PRIMARY),
                                            );
                                            if pt.hovered() {
                                                hovered_tip_key = Some((
                                                    "proj_hdr".into(),
                                                    pt.rect,
                                                    "Your 4 pinned workspaces — click any card to filter chats, or Choose to customize".into(),
                                                ));
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let choose_resp = draw_ghost_pill(ui, "Choose", false);
                                                if choose_resp.clicked() {
                                                    self.open_dropdown = None;
                                                    self.modal = ActiveModal::ProjectPicker {
                                                        search: String::new(),
                                                        sort: ProjectSort::Recent,
                                                        sort_anim: 0.0,
                                                        draft: watched_names.clone(),
                                                    };
                                                }
                                                if choose_resp.hovered() {
                                                    hovered_tip_key = Some((
                                                        "proj_choose".into(),
                                                        choose_resp.rect,
                                                        format!(
                                                            "Pick up to 4 projects from {} workspaces",
                                                            self.stats.projects.len()
                                                        ),
                                                    ));
                                                }
                                            });
                                        },
                                    );
                                    ui.add_space(10.0);

                                    if !watched_items.is_empty() {
                                        let card_h = 88.0;
                                        let (rect, card_resp) = ui.allocate_exact_size(Vec2::new(container_w, card_h), Sense::hover());
                                        let ch = anim_hover(ui.ctx(), Id::new("projects_bento_h"), card_resp.hovered());
                                        let border = lerp_color(BORDER_COLOR, BORDER_HOVER, ch);
                                        ui.painter().rect(
                                            rect,
                                            Rounding::same(14.0),
                                            BG_COLOR,
                                            Stroke::new(1.0, border),
                                        );

                                        let cols_n = watched_items.len().max(1);
                                        let col_w = container_w / cols_n as f32;
                                        let mut clicked_proj: Option<String> = None;

                                        for (idx, proj) in watched_items.iter().enumerate() {
                                            let cell_rect = Rect::from_min_size(
                                                Pos2::new(rect.left() + idx as f32 * col_w, rect.top()),
                                                Vec2::new(col_w, card_h),
                                            );
                                            if idx + 1 < cols_n {
                                                ui.painter().line_segment(
                                                    [
                                                        Pos2::new(cell_rect.right(), rect.top() + 18.0),
                                                        Pos2::new(cell_rect.right(), rect.bottom() - 18.0),
                                                    ],
                                                    Stroke::new(1.0, DIVIDER_COLOR),
                                                );
                                            }
                                            let cell_resp = ui.interact(
                                                cell_rect,
                                                Id::new(("proj_col_cell", &proj.workspace, idx)),
                                                Sense::click(),
                                            );
                                            if cell_resp.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            }
                                            let is_sel = self.selected_project.as_deref() == Some(proj.workspace.as_str());
                                            let cell_h = anim_hover(
                                                ui.ctx(),
                                                Id::new(("proj_col_h", &proj.workspace, idx)),
                                                cell_resp.hovered() || is_sel,
                                            );
                                            if is_sel {
                                                ui.painter().rect_filled(
                                                    cell_rect.shrink(3.0),
                                                    Rounding::same(11.0),
                                                    Color32::from_rgba_unmultiplied(
                                                        self.palette.l3.r(),
                                                        self.palette.l3.g(),
                                                        self.palette.l3.b(),
                                                        22,
                                                    ),
                                                );
                                                ui.painter().line_segment(
                                                    [
                                                        Pos2::new(cell_rect.center().x - 20.0, cell_rect.bottom() - 2.0),
                                                        Pos2::new(cell_rect.center().x + 20.0, cell_rect.bottom() - 2.0),
                                                    ],
                                                    Stroke::new(2.0, self.palette.l4),
                                                );
                                            }

                                            let pval = if self.output_only { proj.output_tokens } else { proj.total_tokens };
                                            let val_col = lerp_color(TEXT_PRIMARY, self.palette.l4, cell_h);
                                            ui.painter().text(
                                                Pos2::new(cell_rect.center().x, cell_rect.center().y - 16.0),
                                                Align2::CENTER_CENTER,
                                                format_compact_tokens(pval),
                                                FontId::proportional(16.5),
                                                val_col,
                                            );
                                            let max_chars = ((col_w - 22.0) / 7.2).clamp(10.0, 24.0) as usize;
                                            ui.painter().text(
                                                Pos2::new(cell_rect.center().x, cell_rect.center().y + 5.0),
                                                Align2::CENTER_CENTER,
                                                truncate_chars(&proj.workspace, max_chars),
                                                FontId::proportional(12.5),
                                                if is_sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
                                            );
                                            ui.painter().text(
                                                Pos2::new(cell_rect.center().x, cell_rect.center().y + 23.0),
                                                Align2::CENTER_CENTER,
                                                format!(
                                                    "{} {} · {}",
                                                    proj.sessions,
                                                    if proj.sessions == 1 { "chat" } else { "chats" },
                                                    format_usd(proj.estimated_cost_usd)
                                                ),
                                                FontId::proportional(11.0),
                                                lerp_color(TEXT_MUTED, self.palette.l3, if is_sel { 0.85 } else { cell_h * 0.65 }),
                                            );

                                            if cell_resp.clicked() {
                                                clicked_proj = Some(proj.workspace.clone());
                                            }
                                            if cell_resp.hovered() {
                                                let rel = if proj.last_active_at.is_empty() {
                                                    String::new()
                                                } else {
                                                    format!(" · {}", format_relative_time(&proj.last_active_at))
                                                };
                                                hovered_tip_key = Some((
                                                    format!("proj_bento_{idx}"),
                                                    cell_rect,
                                                    format!(
                                                        "{} · {} {}{} — click to filter chats",
                                                        proj.workspace,
                                                        format_exact_tokens(pval),
                                                        metric_unit(self.output_only),
                                                        rel
                                                    ),
                                                ));
                                            }
                                        }

                                        if let Some(cp) = clicked_proj {
                                            if self.selected_project.as_deref() == Some(cp.as_str()) {
                                                self.selected_project = None;
                                            } else {
                                                self.selected_project = Some(cp);
                                            }
                                        }
                                    }
                                }

                                ui.add_space(36.0);

                                // Chats Header (Antigravity + optional Claude/Codex multi-agent)
                                let has_claude = self.stats.sessions.iter().any(|s| s.source == AgentSource::Claude);
                                let has_codex = self.stats.sessions.iter().any(|s| s.source == AgentSource::Codex);
                                let multi_source = has_claude || has_codex;
                                let chats_heading = if multi_source { "AI chats" } else { "Antigravity chats" };

                                ui.allocate_ui_with_layout(
                                    Vec2::new(container_w, 32.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(chats_heading)
                                                .size(15.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let move_resp = draw_ghost_pill(ui, "Move", self.move_mode);
                                            if move_resp.clicked() {
                                                self.move_mode = !self.move_mode;
                                                if !self.move_mode {
                                                    self.selected_sessions.clear();
                                                }
                                            }
                                            if move_resp.hovered() {
                                                hovered_tip_key = Some((
                                                    "move_btn".into(),
                                                    move_resp.rect,
                                                    "Select chats to move to another profile (subagents follow parent)".into(),
                                                ));
                                            }

                                            ui.add_space(8.0);
                                            draw_filter_pills(ui, &mut self.session_filter, self.filter_anim);

                                            if multi_source {
                                                ui.add_space(8.0);
                                                let mut src_sel = match self.source_filter {
                                                    None => "all".to_string(),
                                                    Some(AgentSource::Antigravity) => "antigravity".to_string(),
                                                    Some(AgentSource::Claude) => "claude".to_string(),
                                                    Some(AgentSource::Codex) => "codex".to_string(),
                                                };
                                                let src_opts = vec![
                                                    ("all".to_string(), "All agents".to_string()),
                                                    ("antigravity".to_string(), "Antigravity".to_string()),
                                                    ("claude".to_string(), "Claude Code".to_string()),
                                                    ("codex".to_string(), "Codex".to_string()),
                                                ];
                                                if draw_custom_dropdown(
                                                    ui,
                                                    ctx,
                                                    "source_filter_dd",
                                                    &mut src_sel,
                                                    &src_opts,
                                                    &mut self.open_dropdown,
                                                    116.0,
                                                    true,
                                                    self.palette,
                                                ) {
                                                    self.source_filter = match src_sel.as_str() {
                                                        "antigravity" => Some(AgentSource::Antigravity),
                                                        "claude" => Some(AgentSource::Claude),
                                                        "codex" => Some(AgentSource::Codex),
                                                        _ => None,
                                                    };
                                                }
                                            }

                                            ui.add_space(8.0);
                                            draw_animated_search_bar(ui, &mut self.search_query, &mut self.focus_search_next);
                                        });
                                    },
                                );

                                // Bulk Move Bar (smooth slide-down + fade)
                                if self.move_bar_anim > 0.02 {
                                    let mb_a = ease_out_cubic(self.move_bar_anim);
                                    ui.add_space(10.0 * mb_a);
                                    let bar_frame = egui::Frame::none()
                                        .fill(Color32::from_rgba_unmultiplied(
                                            SURFACE_COLOR.r(),
                                            SURFACE_COLOR.g(),
                                            SURFACE_COLOR.b(),
                                            (255.0 * mb_a) as u8,
                                        ))
                                        .stroke(Stroke::new(
                                            1.0,
                                            Color32::from_rgba_unmultiplied(
                                                BORDER_COLOR.r(),
                                                BORDER_COLOR.g(),
                                                BORDER_COLOR.b(),
                                                (255.0 * mb_a) as u8,
                                            ),
                                        ))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(Vec2::new(16.0, 10.0 * mb_a));
                                    bar_frame.show(ui, |ui| {
                                        ui.set_width(container_w - 32.0);
                                        ui.horizontal(|ui| {
                                            let count = self.selected_sessions.len();
                                            let msg = if count == 0 {
                                                "Select chats to move (subagents follow parent)".to_string()
                                            } else {
                                                format!(
                                                    "{} {} selected · subagents follow parent",
                                                    count,
                                                    if count == 1 { "chat" } else { "chats" }
                                                )
                                            };
                                            ui.label(RichText::new(msg).size(12.0).color(TEXT_SECONDARY));

                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if draw_ghost_pill(ui, "Done", false).clicked() {
                                                    self.move_mode = false;
                                                    self.selected_sessions.clear();
                                                }
                                                ui.add_space(6.0);
                                                let can_move = !self.selected_sessions.is_empty();
                                                if draw_primary_pill(ui, "Move", can_move).clicked() && can_move {
                                                    let ids: Vec<String> = self.selected_sessions.iter().cloned().collect();
                                                    let target = self.bulk_target_profile.clone();
                                                    self.assign_sessions(&ids, &target);
                                                    self.move_mode = false;
                                                    self.selected_sessions.clear();
                                                }
                                                ui.add_space(6.0);
                                                let opts: Vec<(String, String)> = self
                                                    .stats
                                                    .profiles
                                                    .iter()
                                                    .map(|p| {
                                                        let lbl = if p.is_main {
                                                            format!("{} (Main)", p.display_name)
                                                        } else {
                                                            p.display_name.clone()
                                                        };
                                                        (p.id.clone(), lbl)
                                                    })
                                                    .collect();
                                                draw_custom_dropdown(
                                                    ui,
                                                    ctx,
                                                    "bulk_target_dd",
                                                    &mut self.bulk_target_profile,
                                                    &opts,
                                                    &mut self.open_dropdown,
                                                    156.0,
                                                    true,
                                                    self.palette,
                                                );
                                            });
                                        });
                                    });
                                }

                                ui.add_space(12.0);

                                // Chats Card List (with active filter chips + subtotal + date breakers)
                                let q = self.search_query.trim().to_lowercase();
                                let all_matching: Vec<_> = self
                                    .stats
                                    .sessions
                                    .iter()
                                    .filter(|s| match self.source_filter {
                                        None => true,
                                        Some(src) => s.source == src,
                                    })
                                    .filter(|s| match self.session_filter {
                                        SessionFilter::All => true,
                                        SessionFilter::Main => !s.is_subagent,
                                        SessionFilter::Subagents => s.is_subagent,
                                    })
                                    .filter(|s| {
                                        if let Some(ref proj) = self.selected_project {
                                            let ws = if s.workspace.trim().is_empty() {
                                                "Unassigned"
                                            } else {
                                                s.workspace.trim()
                                            };
                                            if ws != proj {
                                                return false;
                                            }
                                        }
                                        if let Some(ref mod_fam) = self.selected_model {
                                            let fam = normalize_model_family(s.primary_model.as_deref());
                                            if &fam != mod_fam {
                                                return false;
                                            }
                                        }
                                        true
                                    })
                                    .filter(|s| {
                                        if q.is_empty() {
                                            true
                                        } else {
                                            s.title.to_lowercase().contains(&q)
                                                || s.workspace.to_lowercase().contains(&q)
                                                || s.primary_model
                                                    .as_deref()
                                                    .unwrap_or("")
                                                    .to_lowercase()
                                                    .contains(&q)
                                        }
                                    })
                                    .collect();

                                let has_active_filter = self.selected_project.is_some()
                                    || self.selected_model.is_some()
                                    || self.source_filter.is_some()
                                    || !q.is_empty();
                                if has_active_filter {
                                    let sub_tokens: u64 = all_matching
                                        .iter()
                                        .map(|s| if self.output_only { s.output_tokens } else { s.total_tokens })
                                        .sum();
                                    ui.add_space(6.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(container_w, 24.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            if let Some(proj) = self.selected_project.clone() {
                                                if draw_ghost_pill(ui, &format!("Project: {proj} ×"), true).clicked() {
                                                    self.selected_project = None;
                                                }
                                                ui.add_space(6.0);
                                            }
                                            if let Some(mod_name) = self.selected_model.clone() {
                                                if draw_ghost_pill(ui, &format!("Model: {mod_name} ×"), true).clicked() {
                                                    self.selected_model = None;
                                                }
                                                ui.add_space(6.0);
                                            }
                                            if let Some(src) = self.source_filter {
                                                if draw_ghost_pill(ui, &format!("{} ×", src.label()), true).clicked() {
                                                    self.source_filter = None;
                                                }
                                                ui.add_space(6.0);
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {} · {} {}",
                                                        all_matching.len(),
                                                        if all_matching.len() == 1 { "chat" } else { "chats" },
                                                        format_compact_tokens(sub_tokens),
                                                        metric_unit(self.output_only)
                                                    ))
                                                    .size(12.0)
                                                    .color(TEXT_SECONDARY),
                                                );
                                            });
                                        },
                                    );
                                }

                                let filtered: Vec<_> = all_matching.into_iter().take(60).cloned().collect();

                                let list_frame = egui::Frame::none()
                                    .fill(BG_COLOR)
                                    .stroke(Stroke::new(1.0, BORDER_COLOR))
                                    .rounding(Rounding::same(14.0));
                                list_frame.show(ui, |ui| {
                                    ui.set_width(container_w);
                                    if filtered.is_empty() {
                                        ui.add_space(28.0);
                                        ui.label(RichText::new("No matching chats found.").size(13.0).color(TEXT_MUTED));
                                        ui.add_space(28.0);
                                        return;
                                    }

                                    let mut last_dk: Option<String> = None;
                                    let mut clicked_session: Option<String> = None;

                                    for (idx, s) in filtered.iter().enumerate() {
                                        let dk = local_date_key_from_iso(&s.last_active_at);
                                        if last_dk.as_ref() != Some(&dk) {
                                            last_dk = Some(dk.clone());
                                            let (br_rect, _) = ui.allocate_exact_size(Vec2::new(container_w, 28.0), Sense::hover());
                                            ui.painter().rect_filled(br_rect, Rounding::ZERO, Color32::from_rgb(6, 6, 8));
                                            ui.painter().line_segment(
                                                [Pos2::new(br_rect.left(), br_rect.bottom()), Pos2::new(br_rect.right(), br_rect.bottom())],
                                                Stroke::new(1.0, DIVIDER_COLOR),
                                            );
                                            ui.painter().text(
                                                Pos2::new(br_rect.left() + 18.0, br_rect.center().y),
                                                Align2::LEFT_CENTER,
                                                format_date_breaker_label(&dk).to_uppercase(),
                                                FontId::proportional(10.5),
                                                TEXT_MUTED,
                                            );
                                        }

                                        let row_h = 56.0;
                                        let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(container_w, row_h), Sense::click());
                                        let rh = anim_hover(ui.ctx(), Id::new(("chat_row_h", &s.id)), row_resp.hovered());
                                        if row_resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if rh > 0.01 {
                                            ui.painter().rect_filled(
                                                row_rect,
                                                Rounding::ZERO,
                                                Color32::from_rgba_unmultiplied(15, 15, 19, (255.0 * rh) as u8),
                                            );
                                        }
                                        if idx + 1 < filtered.len() {
                                            ui.painter().line_segment(
                                                [Pos2::new(row_rect.left(), row_rect.bottom()), Pos2::new(row_rect.right(), row_rect.bottom())],
                                                Stroke::new(1.0, DIVIDER_COLOR),
                                            );
                                        }

                                        let mut row_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(row_rect.shrink2(Vec2::new(18.0, 8.0)))
                                                .layout(Layout::left_to_right(Align::Center)),
                                        );
                                        if self.move_mode {
                                            let mut checked = self.selected_sessions.contains(&s.id);
                                            if row_ui.checkbox(&mut checked, "").changed() {
                                                if checked {
                                                    self.selected_sessions.insert(s.id.clone());
                                                } else {
                                                    self.selected_sessions.remove(&s.id);
                                                }
                                            }
                                            row_ui.add_space(6.0);
                                        }

                                        let val = if self.output_only { s.output_tokens } else { s.total_tokens };
                                        let left_w = (row_ui.available_width() - 285.0).max(160.0);
                                        row_ui.allocate_ui_with_layout(
                                            Vec2::new(left_w, 40.0),
                                            Layout::top_down(Align::LEFT),
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    let title_max = ((left_w - 120.0) / 7.2).clamp(28.0, 82.0) as usize;
                                                    let title_text = truncate_chars(&s.title, title_max);
                                                    ui.label(RichText::new(title_text).size(13.5).strong().color(TEXT_PRIMARY));
                                                    if s.is_live {
                                                        draw_badge(ui, "Live", true, self.palette);
                                                    }
                                                    if s.source != AgentSource::Antigravity {
                                                        draw_badge(ui, s.source.label(), false, self.palette);
                                                    }
                                                    if !s.workspace.is_empty() {
                                                        draw_badge(ui, &s.workspace, false, self.palette);
                                                    }
                                                    if s.is_subagent {
                                                        draw_badge(ui, "Subagent", false, self.palette);
                                                    }
                                                    if s.subagent_count > 0 {
                                                        draw_badge(ui, &format!("+{} sub", s.subagent_count), false, self.palette);
                                                    }
                                                });
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {} steps",
                                                        format_relative_time(&s.last_active_at),
                                                        s.step_count
                                                    ))
                                                    .size(11.5)
                                                    .color(TEXT_MUTED),
                                                );
                                            },
                                        );

                                        row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format_compact_tokens(val))
                                                    .size(14.0)
                                                    .strong()
                                                    .color(lerp_color(TEXT_PRIMARY, self.palette.l4, rh)),
                                            );
                                            ui.add_space(18.0);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} in · {} cache · {} out",
                                                    format_compact_tokens(s.input_tokens),
                                                    format_compact_tokens(s.cache_read_tokens),
                                                    format_compact_tokens(s.output_tokens)
                                                ))
                                                .size(11.5)
                                                .color(TEXT_SECONDARY),
                                            );
                                        });

                                        if row_resp.clicked() {
                                            if self.move_mode {
                                                if self.selected_sessions.contains(&s.id) {
                                                    self.selected_sessions.remove(&s.id);
                                                } else {
                                                    self.selected_sessions.insert(s.id.clone());
                                                }
                                            } else {
                                                clicked_session = Some(s.id.clone());
                                            }
                                        }
                                    }

                                    if let Some(sid) = clicked_session {
                                        let scan = Arc::clone(&*self.shared_scan.lock().unwrap());
                                        let store = load_store();
                                        if let Some(detail) = get_session_detail(&sid, &scan, &store) {
                                            self.modal = ActiveModal::SessionDetail(detail);
                                        }
                                    }
                                });

                                ui.add_space(60.0);
                            },
                        );
                    });
                });

            self.scroll_max_y = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
            let actual_y = scroll_out.state.offset.y;
            if (actual_y - pre_scroll_y).abs() > 0.5 {
                // User dragged the scrollbar directly — sync 1:1 with zero lag
                self.scroll_current_y = actual_y.clamp(0.0, self.scroll_max_y);
                self.scroll_target_y = self.scroll_current_y;
            } else {
                self.scroll_target_y = self.scroll_target_y.clamp(0.0, self.scroll_max_y);
                self.scroll_current_y = self.scroll_current_y.clamp(0.0, self.scroll_max_y);
            }
        });

        // Profile Switcher Dropdown Overlay
        if self.menu_anim > 0.02 {
            draw_profile_switcher_menu(self, ctx);
        }

        // Modals
        if self.modal_anim > 0.02 && !matches!(self.modal, ActiveModal::None) {
            draw_active_modal(self, ctx);
        }

        // Floating Tooltip (either chart immediate tooltip or 180ms hover-intent UI tooltip)
        if let Some(tip) = pending_tip {
            paint_floating_tooltip(ctx, &tip, 1.0);
        } else if let Some((key, anchor, subtitle)) = hovered_tip_key {
            if self.hover_tip_key.as_ref() != Some(&key) {
                self.hover_tip_key = Some(key);
                self.hover_tip_since = Instant::now();
            }
            let elapsed = self.hover_tip_since.elapsed().as_secs_f32();
            if elapsed >= 0.18 {
                let alpha = ((elapsed - 0.18) / 0.12).clamp(0.0, 1.0);
                paint_floating_tooltip(
                    ctx,
                    &TooltipRequest {
                        anchor,
                        title: String::new(),
                        subtitle,
                    },
                    alpha,
                );
            }
        } else {
            self.hover_tip_key = None;
        }

        // One-time post-startup working-set trim once GPU textures & font atlas settle
        if !self.did_post_frame_trim && self.start_instant.elapsed() >= Duration::from_millis(1200) {
            self.did_post_frame_trim = true;
            crate::trim_working_set();
        }

        // Native VSync repaint during scrolling, hover/drag, or animations; low-power when completely idle
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if !minimized {
            let pointer_active = ctx.input(|i| i.pointer.is_moving() || i.pointer.any_down());
            let any_anim = is_scrolling
                || charts_morphing
                || theme_morphing
                || (self.mode_anim - mode_target).abs() > 0.005
                || (self.wide_anim - wide_target).abs() > 0.005
                || (self.filter_anim - filter_target).abs() > 0.005
                || (self.move_bar_anim - move_bar_target).abs() > 0.005
                || (self.menu_anim - menu_target).abs() > 0.005
                || (self.modal_anim - modal_target).abs() > 0.005
                || (self.compare_anim - cmp_target).abs() > 0.005
                || self.panel_anim_start.elapsed() < Duration::from_millis(300)
                || self.anim_lifetime.is_animating()
                || self.anim_peak.is_animating()
                || self.anim_today.is_animating()
                || self.anim_week.is_animating()
                || self.anim_month.is_animating()
                || self.anim_year.is_animating()
                || self.hover_tip_key.is_some();

            if any_anim || pointer_active {
                // Native monitor VSync (60/120/144/165Hz) — eliminates 30fps stutter completely
                ctx.request_repaint();
            } else if self.active_tab == ActivityTab::Daily {
                ctx.request_repaint_after(Duration::from_millis(33));
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }
}

impl PayloadApp {
    fn open_settings_modal(&mut self) {
        self.open_dropdown = None;
        let p = &self.stats.profile;
        self.modal = ActiveModal::Settings {
            display_name: p.display_name.clone(),
            handle: p.handle.clone(),
            pending_avatar: None,
            refresh_feedback: None,
        };
    }
}

fn configure_fonts_and_style(ctx: &egui::Context, palette: ThemePalette) {
    let mut fonts = egui::FontDefinitions::empty();
    let font_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ];
    for path in font_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui_font".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("ui_font".into());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("ui_font".into());
            break;
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.interaction.selectable_labels = false;
    style.visuals.window_fill = MODAL_BG;
    style.visuals.panel_fill = BG_COLOR;
    style.visuals.extreme_bg_color = BG_COLOR;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, DIVIDER_COLOR);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(10, 10, 12);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_COLOR);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(18, 18, 22);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(63, 63, 70));
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(24, 24, 30);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.l3);
    style.visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), 90);
    style.visuals.selection.stroke = Stroke::new(1.0, palette.l4);
    ctx.set_style(style);
}

fn draw_switcher_button(app: &mut PayloadApp, ui: &mut Ui) -> Response {
    let prof = app.stats.profile.clone();
    let label = truncate_chars(&prof.display_name, 18);
    let galley = ui.painter().layout_no_wrap(label, FontId::proportional(12.0), TEXT_SECONDARY);
    let total_w = 5.0 + 22.0 + 8.0 + galley.size().x + 6.0 + 12.0 + 10.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 30.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let ht = anim_hover(ui.ctx(), Id::new("switcher_btn_h"), resp.hovered() || app.profile_menu_open);
    let ps = anim_press_scale(ui.ctx(), Id::new("switcher_btn_p"), resp.is_pointer_button_down_on());
    let draw_rect = Rect::from_center_size(rect.center(), rect.size() * ps);

    let bg = Color32::from_rgba_unmultiplied(255, 255, 255, (14.0 * ht) as u8);
    let border = lerp_color(DIVIDER_COLOR, Color32::from_rgb(63, 63, 70), ht);
    ui.painter().rect(
        draw_rect,
        Rounding::same(15.0),
        bg,
        Stroke::new(1.0, border),
    );

    let av_rect = Rect::from_min_size(Pos2::new(draw_rect.left() + 4.0, draw_rect.top() + 4.0), Vec2::splat(22.0));
    if let Some(t) = app.get_or_load_avatar(ui.ctx(), &prof.id, prof.avatar_data_url.as_deref()) {
        ui.painter().image(
            t.id(),
            av_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter().circle_filled(av_rect.center(), 11.0, AVATAR_BG);
        ui.painter().text(
            av_rect.center(),
            Align2::CENTER_CENTER,
            &prof.initials,
            FontId::proportional(9.5),
            TEXT_PRIMARY,
        );
    }

    let text_col = lerp_color(TEXT_SECONDARY, TEXT_PRIMARY, ht);
    ui.painter().galley(
        Pos2::new(av_rect.right() + 8.0, draw_rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );

    let caret_col = lerp_color(TEXT_MUTED, TEXT_PRIMARY, if app.profile_menu_open { 1.0 } else { ht * 0.6 });
    paint_chevron(
        ui.painter(),
        Pos2::new(draw_rect.right() - 12.0, draw_rect.center().y),
        app.menu_anim,
        caret_col,
    );
    resp
}

fn draw_ghost_pill(ui: &mut Ui, label: &str, active: bool) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(12.0), TEXT_SECONDARY);
    let w = galley.size().x + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let id = ui.id().with(("ghost_pill", label, rect.min.x as i32));
    let ht = anim_hover(ui.ctx(), id.with("h"), resp.hovered() || active);
    let ps = anim_press_scale(ui.ctx(), id.with("p"), resp.is_pointer_button_down_on());
    let draw_rect = Rect::from_center_size(rect.center(), rect.size() * ps);

    let bg = if active {
        lerp_color(Color32::from_rgb(24, 24, 29), Color32::from_rgb(32, 32, 38), if resp.hovered() { 1.0 } else { 0.0 })
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (14.0 * ht) as u8)
    };
    let border = lerp_color(DIVIDER_COLOR, Color32::from_rgb(63, 63, 70), ht);
    ui.painter().rect(
        draw_rect,
        Rounding::same(14.0),
        bg,
        Stroke::new(1.0, border),
    );
    let txt_col = lerp_color(TEXT_SECONDARY, TEXT_PRIMARY, ht);
    ui.painter().galley(
        Pos2::new(draw_rect.center().x - galley.size().x * 0.5, draw_rect.center().y - galley.size().y * 0.5),
        galley,
        txt_col,
    );
    resp
}

fn draw_primary_pill(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(12.5),
        Color32::BLACK,
    );
    let w = galley.size().x + 32.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let id = ui.id().with(("primary_pill", label));
    let ht = if enabled { anim_hover(ui.ctx(), id.with("h"), resp.hovered()) } else { 0.0 };
    let ps = if enabled { anim_press_scale(ui.ctx(), id.with("p"), resp.is_pointer_button_down_on()) } else { 1.0 };
    let draw_rect = Rect::from_center_size(rect.center(), rect.size() * ps);

    if enabled && ht > 0.01 {
        ui.painter().rect_filled(
            draw_rect.expand(3.0),
            Rounding::same(18.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, (28.0 * ht) as u8),
        );
    }
    let fill = if !enabled {
        Color32::from_rgb(76, 76, 82)
    } else {
        lerp_color(TEXT_PRIMARY, Color32::from_rgb(228, 228, 231), ht)
    };
    ui.painter().rect_filled(draw_rect, Rounding::same(15.0), fill);
    ui.painter().galley(
        Pos2::new(draw_rect.center().x - galley.size().x * 0.5, draw_rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::BLACK,
    );
    resp
}

fn draw_close_button(ui: &mut Ui, id_salt: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let id = ui.id().with(("close_x", id_salt));
    let ht = anim_hover(ui.ctx(), id.with("h"), resp.hovered());
    let ps = anim_press_scale(ui.ctx(), id.with("p"), resp.is_pointer_button_down_on());
    if ht > 0.01 {
        ui.painter().circle_filled(
            rect.center(),
            12.0 * ps,
            Color32::from_rgba_unmultiplied(255, 255, 255, (18.0 * ht) as u8),
        );
    }
    let col = lerp_color(TEXT_SECONDARY, TEXT_PRIMARY, ht);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(19.0 * (1.0 + 0.12 * ht) * ps),
        col,
    );
    resp
}

fn draw_styled_text_input(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut String,
    hint: &str,
    palette: ThemePalette,
) {
    let id = ui.id().with(("styled_input", id_salt));
    let te_id = id.with("te");
    let has_focus = ui.ctx().memory(|m| m.has_focus(te_id));
    let avail_w = ui.available_width();
    let (outer, outer_resp) = ui.allocate_exact_size(Vec2::new(avail_w, 38.0), Sense::hover());

    let hover_t = anim_hover(ui.ctx(), id.with("h"), outer_resp.hovered());
    let focus_t = ui.ctx().animate_bool_with_time(id.with("f"), has_focus, 0.18);

    if focus_t > 0.01 {
        ui.painter().rect_filled(
            outer.expand(3.0),
            Rounding::same(13.0),
            Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), (42.0 * focus_t) as u8),
        );
    }
    let base_border = lerp_color(BORDER_COLOR, Color32::from_rgb(63, 63, 70), hover_t);
    let border = lerp_color(base_border, palette.l3, focus_t);
    ui.painter().rect(
        outer,
        Rounding::same(10.0),
        BG_COLOR,
        Stroke::new(1.0, border),
    );

    let mut inner_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(outer.shrink2(Vec2::new(12.0, 9.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    inner_ui.add(
        TextEdit::singleline(value)
            .id(te_id)
            .hint_text(RichText::new(hint).color(TEXT_MUTED).size(14.0))
            .font(FontId::proportional(14.0))
            .desired_width(f32::INFINITY)
            .frame(false)
            .text_color(TEXT_PRIMARY),
    );
}

fn draw_animated_search_bar(ui: &mut Ui, query: &mut String, focus_next: &mut bool) {
    let id = ui.id().with("sessions_search_bar");
    let te_id = id.with("te");
    let has_focus = ui.ctx().memory(|m| m.has_focus(te_id));
    let focus_t = ui.ctx().animate_bool_with_time(id.with("f"), has_focus, 0.22);
    let target_w = lerp_f32(204.0, 242.0, ease_out_cubic(focus_t));

    let (outer, outer_resp) = ui.allocate_exact_size(Vec2::new(target_w, 30.0), Sense::hover());
    let hover_t = anim_hover(ui.ctx(), id.with("h"), outer_resp.hovered());

    if focus_t > 0.01 {
        ui.painter().rect_filled(
            outer.expand(2.5),
            Rounding::same(18.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, (15.0 * focus_t) as u8),
        );
    }
    let base_border = lerp_color(BORDER_COLOR, Color32::from_rgb(63, 63, 70), hover_t);
    let border = lerp_color(base_border, Color32::from_rgb(82, 82, 91), focus_t);
    ui.painter().rect(
        outer,
        Rounding::same(15.0),
        Color32::from_rgb(10, 10, 12),
        Stroke::new(1.0, border),
    );

    let has_text = !query.is_empty();
    let right_pad = if has_text { 26.0 } else { 12.0 };
    let text_rect = Rect::from_min_max(
        Pos2::new(outer.left() + 13.0, outer.top() + 5.0),
        Pos2::new(outer.right() - right_pad, outer.bottom() - 5.0),
    );
    let mut inner_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let r = inner_ui.add(
        TextEdit::singleline(query)
            .id(te_id)
            .hint_text(RichText::new("Search chats or workspaces…").color(TEXT_MUTED).size(12.5))
            .font(FontId::proportional(12.5))
            .desired_width(f32::INFINITY)
            .frame(false)
            .text_color(TEXT_PRIMARY),
    );
    if *focus_next {
        r.request_focus();
        r.scroll_to_me(Some(Align::Center));
        *focus_next = false;
    }

    if has_text {
        let clear_rect = Rect::from_center_size(
            Pos2::new(outer.right() - 14.0, outer.center().y),
            Vec2::splat(18.0),
        );
        let clear_resp = ui.interact(clear_rect, id.with("clear"), Sense::click());
        let ch = anim_hover(ui.ctx(), id.with("clear_h"), clear_resp.hovered());
        if clear_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().text(
            clear_rect.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(14.0),
            lerp_color(TEXT_MUTED, TEXT_PRIMARY, ch),
        );
        if clear_resp.clicked() {
            query.clear();
        }
    }
}

fn draw_custom_dropdown(
    ui: &mut Ui,
    ctx: &egui::Context,
    dropdown_id: &str,
    selected: &mut String,
    options: &[(String, String)],
    open_dropdown: &mut Option<String>,
    width: f32,
    pill_shape: bool,
    palette: ThemePalette,
) -> bool {
    let is_open = open_dropdown.as_deref() == Some(dropdown_id);
    let open_t = ctx.animate_bool_with_time(Id::new(("dd_open", dropdown_id)), is_open, 0.16);
    let height = if pill_shape { 28.0 } else { 34.0 };
    let radius = if pill_shape { 14.0 } else { 10.0 };

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    let ht = anim_hover(ctx, Id::new(("dd_h", dropdown_id)), resp.hovered());

    if open_t > 0.01 {
        ui.painter().rect_filled(
            rect.expand(2.5),
            Rounding::same(radius + 2.5),
            Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), (36.0 * open_t) as u8),
        );
    }
    let bg = lerp_color(Color32::from_rgb(9, 9, 11), Color32::from_rgb(16, 16, 20), ht.max(open_t * 0.5));
    let base_b = lerp_color(BORDER_COLOR, Color32::from_rgb(63, 63, 70), ht);
    let border = lerp_color(base_b, palette.l3, open_t);
    ui.painter().rect(rect, Rounding::same(radius), bg, Stroke::new(1.0, border));

    let current_label = options
        .iter()
        .find(|(id, _)| id == selected)
        .map(|(_, lbl)| lbl.as_str())
        .unwrap_or("Select…");
    let max_chars = ((width - 36.0) / 7.0).max(8.0) as usize;
    let display_lbl = truncate_chars(current_label, max_chars);

    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        display_lbl,
        FontId::proportional(12.5),
        TEXT_PRIMARY,
    );
    let caret_col = lerp_color(TEXT_MUTED, TEXT_PRIMARY, ht.max(open_t));
    paint_chevron(
        ui.painter(),
        Pos2::new(rect.right() - 12.0, rect.center().y),
        open_t,
        caret_col,
    );

    if resp.clicked() {
        if is_open {
            *open_dropdown = None;
        } else {
            *open_dropdown = Some(dropdown_id.to_string());
        }
    }

    let mut changed = false;
    if open_t > 0.02 {
        let popup_pos = Pos2::new(rect.left(), rect.bottom() + 6.0 - (1.0 - open_t) * 5.0);
        let area_resp = egui::Area::new(Id::new(("dd_popup", dropdown_id)))
            .order(egui::Order::Tooltip)
            .fixed_pos(popup_pos)
            .show(ctx, |ui| {
                let frame = egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(
                        MODAL_BG.r(),
                        MODAL_BG.g(),
                        MODAL_BG.b(),
                        (250.0 * open_t) as u8,
                    ))
                    .stroke(Stroke::new(
                        1.0,
                        Color32::from_rgba_unmultiplied(
                            BORDER_COLOR.r(),
                            BORDER_COLOR.g(),
                            BORDER_COLOR.b(),
                            (255.0 * open_t) as u8,
                        ),
                    ))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Vec2::new(5.0, 5.0));
                frame.show(ui, |ui| {
                    let item_w = (width - 10.0).max(150.0);
                    for (opt_id, opt_lbl) in options {
                        let is_sel = opt_id == selected;
                        let (ir, iresp) = ui.allocate_exact_size(Vec2::new(item_w, 30.0), Sense::click());
                        let ih = anim_hover(ctx, Id::new(("dd_item", dropdown_id, opt_id)), iresp.hovered());
                        if iresp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                        }
                        let row_bg = if is_sel {
                            lerp_color(Color32::from_rgb(24, 24, 29), Color32::from_rgb(30, 30, 36), ih)
                        } else {
                            Color32::from_rgba_unmultiplied(22, 22, 27, (255.0 * ih * open_t) as u8)
                        };
                        ui.painter().rect_filled(ir, Rounding::same(7.0), row_bg);
                        ui.painter().text(
                            Pos2::new(ir.left() + 10.0, ir.center().y),
                            Align2::LEFT_CENTER,
                            truncate_chars(opt_lbl, max_chars + 4),
                            FontId::proportional(12.5),
                            lerp_color(TEXT_SECONDARY, TEXT_PRIMARY, if is_sel { 1.0 } else { ih }),
                        );
                        if is_sel {
                            ui.painter().circle_filled(
                                Pos2::new(ir.right() - 10.0, ir.center().y),
                                3.0,
                                palette.l4,
                            );
                        }
                        if iresp.clicked() {
                            if *selected != *opt_id {
                                *selected = opt_id.clone();
                                changed = true;
                            }
                            *open_dropdown = None;
                        }
                    }
                });
            });

        if is_open
            && ctx.input(|i| i.pointer.any_pressed())
            && !area_resp.response.contains_pointer()
            && !resp.hovered()
        {
            *open_dropdown = None;
        }
    }
    changed
}

fn draw_layout_mode_toggle(ui: &mut Ui, wide_mode: bool, wide_anim: f32) -> Option<bool> {
    let total_w = 148.0;
    let total_h = 30.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    ui.painter().rect(
        outer,
        Rounding::same(15.0),
        SURFACE_COLOR,
        Stroke::new(1.0, BORDER_COLOR),
    );

    let thumb_w = (total_w - 4.0) * 0.5;
    let thumb_x = outer.left() + 2.0 + thumb_w * wide_anim.clamp(0.0, 1.0);
    let thumb_rect = Rect::from_min_size(Pos2::new(thumb_x, outer.top() + 2.0), Vec2::new(thumb_w, total_h - 4.0));
    ui.painter().rect(
        thumb_rect,
        Rounding::same(13.0),
        Color32::from_rgb(28, 28, 33),
        Stroke::new(1.0, Color32::from_rgb(46, 46, 54)),
    );

    let left_rect = Rect::from_min_size(outer.min, Vec2::new(total_w * 0.5, total_h));
    let right_rect = Rect::from_min_size(Pos2::new(outer.left() + total_w * 0.5, outer.top()), Vec2::new(total_w * 0.5, total_h));
    let r1 = ui.interact(left_rect, Id::new("layout_default_btn"), Sense::click());
    let r2 = ui.interact(right_rect, Id::new("layout_wide_btn"), Sense::click());
    if r1.hovered() || r2.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    ui.painter().text(
        left_rect.center(),
        Align2::CENTER_CENTER,
        "Default",
        FontId::proportional(12.0),
        if !wide_mode || r1.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    ui.painter().text(
        right_rect.center(),
        Align2::CENTER_CENTER,
        "Wide",
        FontId::proportional(12.0),
        if wide_mode || r2.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    if r1.clicked() {
        Some(false)
    } else if r2.clicked() {
        Some(true)
    } else {
        None
    }
}

fn draw_mode_toggle(ui: &mut Ui, output_only: bool, mode_anim: f32) -> (Response, Response) {
    let total_w = 132.0;
    let total_h = 28.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    ui.painter().rect(
        outer,
        Rounding::same(14.0),
        SURFACE_COLOR,
        Stroke::new(1.0, BORDER_COLOR),
    );

    let thumb_w = (total_w - 4.0) * 0.5;
    let thumb_x = outer.left() + 2.0 + thumb_w * mode_anim;
    let thumb_rect = Rect::from_min_size(Pos2::new(thumb_x, outer.top() + 2.0), Vec2::new(thumb_w, total_h - 4.0));
    ui.painter().rect(
        thumb_rect,
        Rounding::same(12.0),
        Color32::from_rgb(28, 28, 33),
        Stroke::new(1.0, Color32::from_rgb(46, 46, 54)),
    );

    let left_rect = Rect::from_min_size(outer.min, Vec2::new(total_w * 0.5, total_h));
    let right_rect = Rect::from_min_size(Pos2::new(outer.left() + total_w * 0.5, outer.top()), Vec2::new(total_w * 0.5, total_h));
    let r1 = ui.interact(left_rect, Id::new("mode_total_btn"), Sense::click());
    let r2 = ui.interact(right_rect, Id::new("mode_output_btn"), Sense::click());
    if r1.hovered() || r2.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    ui.painter().text(
        left_rect.center(),
        Align2::CENTER_CENTER,
        "Total",
        FontId::proportional(12.0),
        if !output_only || r1.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    ui.painter().text(
        right_rect.center(),
        Align2::CENTER_CENTER,
        "Output",
        FontId::proportional(12.0),
        if output_only || r2.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    (r1, r2)
}

fn draw_four_col_card(
    ui: &mut Ui,
    width: f32,
    items: &[(String, &str, String); 4],
    palette: ThemePalette,
) -> Option<(usize, Rect, String)> {
    let (rect, card_resp) = ui.allocate_exact_size(Vec2::new(width, 74.0), Sense::hover());
    let ch = anim_hover(ui.ctx(), ui.id().with(("four_card_h", items[0].1)), card_resp.hovered());
    let border = lerp_color(BORDER_COLOR, BORDER_HOVER, ch);
    ui.painter().rect(
        rect,
        Rounding::same(14.0),
        BG_COLOR,
        Stroke::new(1.0, border),
    );

    let col_w = width / 4.0;
    let mut hovered = None;
    for (idx, (val, label, tip)) in items.iter().enumerate() {
        let cell_rect = Rect::from_min_size(
            Pos2::new(rect.left() + idx as f32 * col_w, rect.top()),
            Vec2::new(col_w, rect.height()),
        );
        if idx < 3 {
            ui.painter().line_segment(
                [
                    Pos2::new(cell_rect.right(), rect.top() + 18.0),
                    Pos2::new(cell_rect.right(), rect.bottom() - 18.0),
                ],
                Stroke::new(1.0, DIVIDER_COLOR),
            );
        }
        let cell_resp = ui.interact(cell_rect, Id::new(("four_cell", label, idx)), Sense::hover());
        let cell_h = anim_hover(ui.ctx(), Id::new(("four_cell_h", label, idx)), cell_resp.hovered());
        let val_col = lerp_color(TEXT_PRIMARY, palette.l4, cell_h);
        ui.painter().text(
            Pos2::new(cell_rect.center().x, cell_rect.center().y - 10.0),
            Align2::CENTER_CENTER,
            val,
            FontId::proportional(16.0),
            val_col,
        );
        ui.painter().text(
            Pos2::new(cell_rect.center().x, cell_rect.center().y + 12.0),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(12.5),
            TEXT_SECONDARY,
        );
        if cell_resp.hovered() {
            hovered = Some((idx, cell_rect, tip.clone()));
        }
    }
    hovered
}

fn draw_activity_tab(ui: &mut Ui, label: &str, active: bool, palette: ThemePalette) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(13.5),
        if active { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + 4.0, 24.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let ht = anim_hover(ui.ctx(), Id::new(("act_tab_h", label)), resp.hovered());
    let at = ui.ctx().animate_bool_with_time(Id::new(("act_tab_a", label)), active, 0.22);
    let base_col = lerp_color(TEXT_MUTED, Color32::from_rgb(212, 212, 216), ht);
    let col = lerp_color(base_col, TEXT_PRIMARY, at);

    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        col,
    );
    if at > 0.01 {
        let half_w = ((rect.width() - 4.0) * 0.5) * ease_out_cubic(at);
        let cx = rect.center().x;
        ui.painter().line_segment(
            [
                Pos2::new(cx - half_w, rect.bottom()),
                Pos2::new(cx + half_w, rect.bottom()),
            ],
            Stroke::new(1.5, palette.l3),
        );
    }
    resp
}

fn draw_filter_pills(ui: &mut Ui, current: &mut SessionFilter, filter_anim: f32) {
    let items = [
        (SessionFilter::All, "All", 40.0_f32),
        (SessionFilter::Main, "Main", 50.0_f32),
        (SessionFilter::Subagents, "Subagents", 78.0_f32),
    ];
    let pad = 2.0_f32;
    let total_w = items.iter().map(|(_, _, w)| *w).sum::<f32>() + pad * 2.0;
    let total_h = 28.0_f32;

    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    ui.painter().rect(
        outer,
        Rounding::same(14.0),
        Color32::from_rgb(5, 5, 6),
        Stroke::new(1.0, BORDER_COLOR),
    );

    // Precompute exact left-to-right rects for All | Main | Subagents
    let mut rects = [Rect::NOTHING; 3];
    let mut cur_x = outer.left() + pad;
    for (i, (_, _, w)) in items.iter().enumerate() {
        rects[i] = Rect::from_min_size(Pos2::new(cur_x, outer.top() + pad), Vec2::new(*w, total_h - pad * 2.0));
        cur_x += *w;
    }

    // Smooth sliding thumb interpolating both x and width between pills
    let seg_f = filter_anim.clamp(0.0, 2.0);
    let idx0 = (seg_f.floor() as usize).min(2);
    let idx1 = (idx0 + 1).min(2);
    let frac = seg_f - idx0 as f32;
    let thumb_left = lerp_f32(rects[idx0].left(), rects[idx1].left(), frac);
    let thumb_right = lerp_f32(rects[idx0].right(), rects[idx1].right(), frac);
    let thumb_rect = Rect::from_min_max(
        Pos2::new(thumb_left, outer.top() + pad),
        Pos2::new(thumb_right, outer.bottom() - pad),
    );
    ui.painter().rect(
        thumb_rect,
        Rounding::same(12.0),
        Color32::from_rgb(31, 31, 36),
        Stroke::new(1.0, Color32::from_rgb(46, 46, 54)),
    );

    for (i, (f, lbl, _)) in items.iter().enumerate() {
        let r = rects[i];
        let resp = ui.interact(r, Id::new(("filter_pill", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let active = *current == *f;
        let ht = anim_hover(ui.ctx(), Id::new(("filter_pill_h", i)), resp.hovered() || active);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *lbl,
            FontId::proportional(12.0),
            lerp_color(TEXT_MUTED, TEXT_PRIMARY, ht),
        );
        if resp.clicked() {
            *current = *f;
        }
    }
}

fn draw_project_sort_pills(ui: &mut Ui, current: &mut ProjectSort, sort_anim: f32) {
    let items = [
        (ProjectSort::Recent, "Recent", 56.0_f32),
        (ProjectSort::Tokens, "Tokens", 56.0_f32),
        (ProjectSort::Cost, "Cost", 44.0_f32),
        (ProjectSort::Chats, "Chats", 50.0_f32),
    ];
    let pad = 2.0_f32;
    let total_w = items.iter().map(|(_, _, w)| *w).sum::<f32>() + pad * 2.0;
    let total_h = 28.0_f32;

    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    ui.painter().rect(
        outer,
        Rounding::same(14.0),
        Color32::from_rgb(5, 5, 6),
        Stroke::new(1.0, BORDER_COLOR),
    );

    let mut rects = [Rect::NOTHING; 4];
    let mut cur_x = outer.left() + pad;
    for (i, (_, _, w)) in items.iter().enumerate() {
        rects[i] = Rect::from_min_size(Pos2::new(cur_x, outer.top() + pad), Vec2::new(*w, total_h - pad * 2.0));
        cur_x += *w;
    }

    let seg_f = sort_anim.clamp(0.0, 3.0);
    let idx0 = (seg_f.floor() as usize).min(3);
    let idx1 = (idx0 + 1).min(3);
    let frac = seg_f - idx0 as f32;
    let thumb_left = lerp_f32(rects[idx0].left(), rects[idx1].left(), frac);
    let thumb_right = lerp_f32(rects[idx0].right(), rects[idx1].right(), frac);
    let thumb_rect = Rect::from_min_max(
        Pos2::new(thumb_left, outer.top() + pad),
        Pos2::new(thumb_right, outer.bottom() - pad),
    );
    ui.painter().rect(
        thumb_rect,
        Rounding::same(12.0),
        Color32::from_rgb(31, 31, 36),
        Stroke::new(1.0, Color32::from_rgb(46, 46, 54)),
    );

    for (i, (s, lbl, _)) in items.iter().enumerate() {
        let r = rects[i];
        let resp = ui.interact(r, Id::new(("proj_sort_pill", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let active = *current == *s;
        let ht = anim_hover(ui.ctx(), Id::new(("proj_sort_pill_h", i)), resp.hovered() || active);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *lbl,
            FontId::proportional(12.0),
            lerp_color(TEXT_MUTED, TEXT_PRIMARY, ht),
        );
        if resp.clicked() {
            *current = *s;
        }
    }
}

fn draw_badge(ui: &mut Ui, text: &str, live: bool, palette: ThemePalette) {
    let col = if live { palette.l4 } else { TEXT_SECONDARY };
    let border = if live {
        Color32::from_rgba_unmultiplied(palette.l4.r(), palette.l4.g(), palette.l4.b(), 95)
    } else {
        DIVIDER_COLOR
    };
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(10.5), col);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 12.0, 17.0), Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(6.0),
        Color32::TRANSPARENT,
        Stroke::new(1.0, border),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - g.size().y * 0.5),
        g,
        col,
    );
}

fn draw_profile_switcher_menu(app: &mut PayloadApp, ctx: &egui::Context) {
    let alpha = app.menu_anim.clamp(0.0, 1.0);
    let screen = ctx.screen_rect();
    let top_cap = lerp_f32(1120.0, 1240.0, ease_out_cubic(app.wide_anim));
    let left_x = ((screen.width() - screen.width().min(top_cap)) * 0.5).max(16.0);
    let top_y = 52.0 - (1.0 - alpha) * 6.0;

    let area_resp = egui::Area::new(Id::new("profile_switcher_menu_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(left_x, top_y))
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(MODAL_BG)
                .stroke(Stroke::new(1.0, BORDER_COLOR))
                .rounding(Rounding::same(12.0))
                .inner_margin(Vec2::new(6.0, 6.0));
            frame.show(ui, |ui| {
                ui.set_min_width(225.0);
                let profiles = app.stats.profiles.clone();
                let mut switch_to: Option<String> = None;
                let mut delete_id: Option<String> = None;

                for p in &profiles {
                    let is_act = p.id == app.active_profile_id;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(225.0, 34.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let bg = if is_act {
                        Color32::from_rgb(24, 24, 29)
                    } else if resp.hovered() {
                        Color32::from_rgb(20, 20, 24)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, Rounding::same(8.0), bg);

                    let av_rect = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.center().y - 10.0), Vec2::splat(20.0));
                    if let Some(t) = app.get_or_load_avatar(ctx, &p.id, p.avatar_data_url.as_deref()) {
                        ui.painter().image(t.id(), av_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        ui.painter().circle_filled(av_rect.center(), 10.0, AVATAR_BG);
                        ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, &p.initials, FontId::proportional(9.0), TEXT_PRIMARY);
                    }

                    let name_lbl = if p.is_main {
                        format!("{} (Main)", p.display_name)
                    } else {
                        p.display_name.clone()
                    };
                    ui.painter().text(
                        Pos2::new(av_rect.right() + 9.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        truncate_chars(&name_lbl, 20),
                        FontId::proportional(13.0),
                        if is_act || resp.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    );

                    let right_offset = if p.is_main { 10.0 } else { 28.0 };
                    ui.painter().text(
                        Pos2::new(rect.right() - right_offset, rect.center().y),
                        Align2::RIGHT_CENTER,
                        p.chat_count.to_string(),
                        FontId::proportional(11.0),
                        TEXT_MUTED,
                    );

                    if !p.is_main {
                        let del_rect = Rect::from_center_size(Pos2::new(rect.right() - 14.0, rect.center().y), Vec2::splat(18.0));
                        let del_resp = ui.interact(del_rect, Id::new(("del_prof", &p.id)), Sense::click());
                        ui.painter().text(
                            del_rect.center(),
                            Align2::CENTER_CENTER,
                            "×",
                            FontId::proportional(14.0),
                            if del_resp.hovered() { Color32::from_rgb(248, 113, 113) } else { TEXT_MUTED },
                        );
                        if del_resp.clicked() {
                            delete_id = Some(p.id.clone());
                        } else if resp.clicked() {
                            switch_to = Some(p.id.clone());
                        }
                    } else if resp.clicked() {
                        switch_to = Some(p.id.clone());
                    }
                }

                ui.add_space(4.0);
                let (div_r, _) = ui.allocate_exact_size(Vec2::new(225.0, 1.0), Sense::hover());
                ui.painter().line_segment([div_r.left_center(), div_r.right_center()], Stroke::new(1.0, DIVIDER_COLOR));
                ui.add_space(4.0);

                let (new_rect, new_resp) = ui.allocate_exact_size(Vec2::new(225.0, 32.0), Sense::click());
                if new_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    ui.painter().rect_filled(new_rect, Rounding::same(8.0), Color32::from_rgb(20, 20, 24));
                }
                ui.painter().text(
                    Pos2::new(new_rect.left() + 10.0, new_rect.center().y),
                    Align2::LEFT_CENTER,
                    "+ New Profile",
                    FontId::proportional(13.0),
                    app.palette.l4,
                );
                if new_resp.clicked() {
                    app.profile_menu_open = false;
                    app.modal = ActiveModal::NewProfile {
                        display_name: String::new(),
                        handle: String::new(),
                    };
                }

                if let Some(id) = delete_id {
                    app.delete_profile(&id);
                } else if let Some(id) = switch_to {
                    app.profile_menu_open = false;
                    if id != app.active_profile_id {
                        app.select_profile(&id);
                    }
                }
            });
        });

    if app.profile_menu_open
        && ctx.input(|i| i.pointer.any_pressed())
        && !area_resp.response.contains_pointer()
    {
        if let Some(pos) = ctx.input(|i| i.pointer.press_origin()) {
            if pos.y > 50.0 {
                app.profile_menu_open = false;
            }
        }
    }
}

fn draw_active_modal(app: &mut PayloadApp, ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let alpha = app.modal_anim.clamp(0.0, 1.0);
    let backdrop_painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        Id::new("modal_backdrop_layer"),
    ));
    backdrop_painter.rect_filled(
        screen,
        Rounding::ZERO,
        Color32::from_rgba_unmultiplied(0, 0, 0, (195.0 * alpha) as u8),
    );

    let mut close_requested = false;
    let mut modal_action_assign: Option<(Vec<String>, String)> = None;
    let mut modal_action_save_profile: Option<(String, String, Option<Option<String>>)> = None;
    let mut modal_action_create_profile: Option<(String, String)> = None;
    let mut modal_action_refresh = false;
    let mut modal_action_compare_reload: Option<(String, String)> = None;
    let mut modal_action_wide_mode: Option<bool> = None;
    let mut modal_action_theme: Option<AppTheme> = None;
    let mut modal_action_watched_projects: Option<Vec<String>> = None;
    let palette = app.palette;

    let base_w = match app.modal {
        ActiveModal::Settings { .. } | ActiveModal::NewProfile { .. } => 400.0_f32,
        ActiveModal::ProjectPicker { .. } => 560.0_f32,
        _ => 680.0_f32,
    };
    let max_w = base_w.min(screen.width() - 48.0);
    let max_h = (screen.height() * 0.82).min(680.0);

    let y_offset = (1.0 - alpha) * 10.0;
    egui::Area::new(Id::new("payload_active_modal"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::new(0.0, y_offset))
        .show(ctx, |ui| {
            let card_frame = egui::Frame::none()
                .fill(MODAL_BG)
                .stroke(Stroke::new(1.0, BORDER_COLOR))
                .rounding(Rounding::same(16.0))
                .inner_margin(Vec2::new(20.0, 18.0));
            card_frame.show(ui, |ui| {
                ui.set_width(max_w);
                ui.set_max_height(max_h);

                match &mut app.modal {
                    ActiveModal::None => {}
                    ActiveModal::SessionDetail(detail) => {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&detail.title).size(16.0).strong().color(TEXT_PRIMARY));
                                let model_part = detail
                                    .primary_model
                                    .as_deref()
                                    .map(|m| format!(" · {}", short_model_label(m)))
                                    .unwrap_or_default();
                                let ws = if detail.workspace.is_empty() {
                                    "No workspace"
                                } else {
                                    detail.workspace.as_str()
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {} total steps{}{}",
                                        ws,
                                        detail.step_count,
                                        model_part,
                                        if detail.is_subagent { " · Subagent (follows parent chat)" } else { "" }
                                    ))
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_close_button(ui, "session_detail").clicked() {
                                    close_requested = true;
                                }
                                ui.add_space(6.0);
                                let mut chosen = detail.profile_id.clone();
                                let opts: Vec<(String, String)> = app
                                    .stats
                                    .profiles
                                    .iter()
                                    .map(|p| {
                                        let lbl = if p.is_main {
                                            format!("{} (Main)", p.display_name)
                                        } else {
                                            p.display_name.clone()
                                        };
                                        (p.id.clone(), lbl)
                                    })
                                    .collect();
                                if draw_custom_dropdown(
                                    ui,
                                    ctx,
                                    "modal_profile_dd",
                                    &mut chosen,
                                    &opts,
                                    &mut app.open_dropdown,
                                    150.0,
                                    true,
                                    palette,
                                ) {
                                    detail.profile_id = chosen.clone();
                                    modal_action_assign = Some((vec![detail.id.clone()], chosen));
                                }
                            });
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // 4 stat columns
                        ui.columns(4, |cols| {
                            let items = [
                                (format_exact_tokens(detail.total_tokens), "Total tokens"),
                                (format_exact_tokens(detail.input_tokens), "Input"),
                                (format_exact_tokens(detail.cache_read_tokens), "Cache read"),
                                (format_exact_tokens(detail.output_tokens), "Output"),
                            ];
                            for (i, (v, l)) in items.iter().enumerate() {
                                cols[i].label(RichText::new(v).size(14.0).strong().color(TEXT_PRIMARY));
                                cols[i].label(RichText::new(*l).size(11.0).color(TEXT_SECONDARY));
                            }
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ScrollArea::vertical().max_height(max_h - 190.0).show(ui, |ui| {
                            if detail.events.is_empty() {
                                ui.label(RichText::new("No model token turns recorded in this chat.").size(13.0).color(TEXT_MUTED));
                                return;
                            }
                            let mut last_dk: Option<String> = None;
                            // Precompute day subtotals
                            let mut day_totals: HashMap<String, (usize, u64)> = HashMap::new();
                            for ev in &detail.events {
                                let dk = ev.date_key.clone().unwrap_or_else(|| local_date_key_from_iso(&ev.created_at));
                                let v = if app.output_only { ev.output_tokens } else { ev.total_tokens };
                                let entry = day_totals.entry(dk).or_insert((0, 0));
                                entry.0 += 1;
                                entry.1 += v;
                            }

                            for ev in detail.events.iter().rev() {
                                let dk = ev.date_key.clone().unwrap_or_else(|| local_date_key_from_iso(&ev.created_at));
                                if last_dk.as_ref() != Some(&dk) {
                                    last_dk = Some(dk.clone());
                                    let (cnt, sum) = day_totals.get(&dk).copied().unwrap_or((0, 0));
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(format_date_breaker_label(&dk)).size(12.0).strong().color(Color32::from_rgb(228, 228, 231)));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let turns_lbl = if cnt == 1 { "1 turn".to_string() } else { format!("{cnt} turns") };
                                            ui.label(RichText::new(format!("{turns_lbl} · {}", format_compact_tokens(sum))).size(11.5).color(TEXT_MUTED));
                                        });
                                    });
                                    ui.separator();
                                }

                                let time_str = format_clock_time(&ev.created_at);
                                let model_prefix = ev
                                    .model
                                    .as_deref()
                                    .map(|m| format!("{} · ", short_model_label(m)))
                                    .unwrap_or_default();
                                let ev_val = if app.output_only { ev.output_tokens } else { ev.total_tokens };
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("Step {} {}", ev.step_index, time_str)).size(12.0).color(TEXT_SECONDARY));
                                    ui.label(
                                        RichText::new(format!(
                                            "{model_prefix}{} in · {} cache · {} out",
                                            format_exact_tokens(ev.input_tokens),
                                            format_exact_tokens(ev.cache_read_tokens),
                                            format_exact_tokens(ev.output_tokens)
                                        ))
                                        .size(12.0)
                                        .color(Color32::from_rgb(161, 161, 170)),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(format_exact_tokens(ev_val)).size(12.0).strong().color(TEXT_PRIMARY));
                                    });
                                });
                                ui.add_space(3.0);
                            }
                        });
                    }

                    ActiveModal::Settings {
                        display_name,
                        handle,
                        pending_avatar,
                        refresh_feedback,
                    } => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Settings").size(16.0).strong().color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_close_button(ui, "settings").clicked() {
                                    close_requested = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(14.0);

                        // Avatar preview + Upload / Remove
                        let preview_url = match pending_avatar {
                            Some(Some(ref u)) => Some(u.as_str()),
                            Some(None) => None,
                            None => app.stats.profile.avatar_data_url.as_deref(),
                        };
                        let preview_initials = compute_initials(display_name);
                        let mut uploaded_url: Option<String> = None;
                        let mut remove_clicked = false;

                        ui.horizontal(|ui| {
                            let (av_rect, _) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::hover());
                            if let Some(u) = preview_url {
                                if let Some(tex) = get_or_load_avatar_cached(
                                    &mut app.avatar_textures,
                                    ctx,
                                    "settings_preview",
                                    Some(u),
                                ) {
                                    ui.painter().image(
                                        tex.id(),
                                        av_rect,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }
                            } else {
                                ui.painter().circle_filled(av_rect.center(), 30.0, AVATAR_BG);
                                ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, preview_initials, FontId::proportional(20.0), TEXT_PRIMARY);
                            }
                            ui.add_space(14.0);
                            if draw_ghost_pill(ui, "Upload Photo", false).clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                    .pick_file()
                                {
                                    if let Some(data_url) = encode_avatar_data_url(&path) {
                                        uploaded_url = Some(data_url);
                                    }
                                }
                            }
                            if preview_url.is_some() && draw_ghost_pill(ui, "Remove", false).clicked() {
                                remove_clicked = true;
                            }
                        });
                        if let Some(u) = uploaded_url {
                            *pending_avatar = Some(Some(u));
                        } else if remove_clicked {
                            *pending_avatar = Some(None);
                        }

                        ui.add_space(16.0);
                        ui.label(RichText::new("Display name").size(12.0).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        draw_styled_text_input(ui, "settings_dn", display_name, "Your display name", palette);
                        ui.add_space(14.0);
                        ui.label(RichText::new("Handle").size(12.0).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        draw_styled_text_input(ui, "settings_handle", handle, "@handle", palette);
                        ui.add_space(16.0);

                        // Theme picker
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Theme").size(12.5).strong().color(TEXT_PRIMARY));
                                ui.label(RichText::new(app.theme.label()).size(11.5).color(TEXT_MUTED));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                for theme_opt in AppTheme::ALL.iter().rev().copied() {
                                    let tp = theme_opt.palette();
                                    let selected = app.theme == theme_opt;
                                    let (sw_rect, sw_resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    if sw_resp.hovered() {
                                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    let sh = anim_hover(ctx, Id::new(("theme_sw_h", theme_opt.id())), sw_resp.hovered());
                                    let sa = ctx.animate_bool_with_time(Id::new(("theme_sw_a", theme_opt.id())), selected, 0.16);
                                    if sa > 0.01 || sh > 0.01 {
                                        let ring_col = lerp_color(
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 90),
                                            TEXT_PRIMARY,
                                            sa,
                                        );
                                        ui.painter().circle_stroke(
                                            sw_rect.center(),
                                            10.5 + 0.8 * sh,
                                            Stroke::new(1.5 * sa.max(sh * 0.6), ring_col),
                                        );
                                    }
                                    ui.painter().circle_filled(
                                        sw_rect.center(),
                                        7.5 + 0.7 * sh,
                                        tp.l3,
                                    );
                                    if sw_resp.clicked() {
                                        modal_action_theme = Some(theme_opt);
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });
                        ui.add_space(14.0);

                        // Layout width toggle (Default vs Wide centered)
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Layout width").size(12.5).strong().color(TEXT_PRIMARY));
                                ui.label(
                                    RichText::new(if app.wide_mode {
                                        "Wide centered view (1060px)"
                                    } else {
                                        "Classic centered view (772px)"
                                    })
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(next_wide) = draw_layout_mode_toggle(ui, app.wide_mode, app.wide_anim) {
                                    modal_action_wide_mode = Some(next_wide);
                                }
                            });
                        });
                        ui.add_space(20.0);

                        ui.horizontal(|ui| {
                            let refresh_lbl = refresh_feedback
                                .as_ref()
                                .filter(|(_, t)| t.elapsed() < Duration::from_millis(1400))
                                .map(|(s, _)| s.as_str())
                                .unwrap_or("Refresh Tokens");
                            if draw_ghost_pill(ui, refresh_lbl, false).clicked() {
                                *refresh_feedback = Some(("Refreshed!".to_string(), Instant::now()));
                                modal_action_refresh = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_primary_pill(ui, "Save", !display_name.trim().is_empty()).clicked() {
                                    modal_action_save_profile = Some((
                                        display_name.trim().to_string(),
                                        handle.trim().to_string(),
                                        pending_avatar.clone(),
                                    ));
                                    close_requested = true;
                                }
                                ui.add_space(8.0);
                                if draw_ghost_pill(ui, "Cancel", false).clicked() {
                                    close_requested = true;
                                }
                            });
                        });
                    }

                    ActiveModal::NewProfile { display_name, handle } => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("New Profile").size(16.0).strong().color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_close_button(ui, "new_profile").clicked() {
                                    close_requested = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(16.0);

                        ui.label(RichText::new("Display name").size(12.0).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        draw_styled_text_input(ui, "new_prof_dn", display_name, "e.g. Omar", palette);
                        ui.add_space(14.0);
                        ui.label(RichText::new("Handle").size(12.0).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        draw_styled_text_input(ui, "new_prof_handle", handle, "@omar", palette);
                        ui.add_space(20.0);

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let valid = !display_name.trim().is_empty();
                            if draw_primary_pill(ui, "Create", valid).clicked() && valid {
                                modal_action_create_profile = Some((
                                    display_name.trim().to_string(),
                                    handle.trim().to_string(),
                                ));
                                close_requested = true;
                            }
                            ui.add_space(8.0);
                            if draw_ghost_pill(ui, "Cancel", false).clicked() {
                                close_requested = true;
                            }
                        });
                    }

                    ActiveModal::Compare { a_id, b_id, data } => {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Compare Profiles").size(16.0).strong().color(TEXT_PRIMARY));
                                ui.label(
                                    RichText::new(if app.output_only {
                                        "Side-by-side output tokens"
                                    } else {
                                        "Side-by-side total tokens"
                                    })
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_close_button(ui, "compare").clicked() {
                                    close_requested = true;
                                }
                            });
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(14.0);

                        let old_a = a_id.clone();
                        let old_b = b_id.clone();
                        let opts: Vec<(String, String)> = app
                            .stats
                            .profiles
                            .iter()
                            .map(|p| {
                                let lbl = if p.is_main {
                                    format!("{} (Main)", p.display_name)
                                } else {
                                    p.display_name.clone()
                                };
                                (p.id.clone(), lbl)
                            })
                            .collect();
                        let side_w = ((max_w - 48.0) * 0.5).max(160.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(side_w, 78.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    draw_custom_dropdown(
                                        ui,
                                        ctx,
                                        "cmp_a_dd",
                                        a_id,
                                        &opts,
                                        &mut app.open_dropdown,
                                        side_w,
                                        false,
                                        palette,
                                    );
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        let (av_r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                                        if let Some(u) = data.a.profile.avatar_data_url.as_deref() {
                                            if let Some(tex) = get_or_load_avatar_cached(
                                                &mut app.avatar_textures,
                                                ctx,
                                                &data.a.profile.id,
                                                Some(u),
                                            ) {
                                                ui.painter().image(tex.id(), av_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                            }
                                        } else {
                                            ui.painter().circle_filled(av_r.center(), 13.0, AVATAR_BG);
                                            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, &data.a.profile.initials, FontId::proportional(10.5), TEXT_PRIMARY);
                                        }
                                        ui.add_space(6.0);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&data.a.profile.display_name).size(13.0).strong().color(TEXT_PRIMARY));
                                            ui.label(RichText::new(&data.a.profile.handle).size(11.0).color(TEXT_MUTED));
                                        });
                                    });
                                },
                            );

                            ui.allocate_ui_with_layout(
                                Vec2::new(40.0, 78.0),
                                Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    ui.label(RichText::new("VS").size(11.5).strong().color(TEXT_MUTED));
                                },
                            );

                            ui.allocate_ui_with_layout(
                                Vec2::new(side_w, 78.0),
                                Layout::top_down(Align::RIGHT),
                                |ui| {
                                    draw_custom_dropdown(
                                        ui,
                                        ctx,
                                        "cmp_b_dd",
                                        b_id,
                                        &opts,
                                        &mut app.open_dropdown,
                                        side_w,
                                        false,
                                        palette,
                                    );
                                    ui.add_space(10.0);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (av_r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                                        if let Some(u) = data.b.profile.avatar_data_url.as_deref() {
                                            if let Some(tex) = get_or_load_avatar_cached(
                                                &mut app.avatar_textures,
                                                ctx,
                                                &data.b.profile.id,
                                                Some(u),
                                            ) {
                                                ui.painter().image(tex.id(), av_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                            }
                                        } else {
                                            ui.painter().circle_filled(av_r.center(), 13.0, AVATAR_BG);
                                            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, &data.b.profile.initials, FontId::proportional(10.5), TEXT_PRIMARY);
                                        }
                                        ui.add_space(6.0);
                                        ui.with_layout(Layout::top_down(Align::RIGHT), |ui| {
                                            ui.label(RichText::new(&data.b.profile.display_name).size(13.0).strong().color(TEXT_PRIMARY));
                                            ui.label(RichText::new(&data.b.profile.handle).size(11.0).color(TEXT_MUTED));
                                        });
                                    });
                                },
                            );
                        });
                        if *a_id != old_a || *b_id != old_b {
                            modal_action_compare_reload = Some((a_id.clone(), b_id.clone()));
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(14.0);

                        let is_out = app.output_only;
                        let sa = &data.a.summary;
                        let sb = &data.b.summary;
                        let rows = [
                            (
                                if is_out { "Lifetime output" } else { "Lifetime tokens" },
                                if is_out { sa.output_tokens } else { sa.lifetime_tokens },
                                if is_out { sb.output_tokens } else { sb.lifetime_tokens },
                                false,
                            ),
                            (
                                "Today",
                                if is_out { sa.output_today_tokens } else { sa.today_tokens },
                                if is_out { sb.output_today_tokens } else { sb.today_tokens },
                                false,
                            ),
                            (
                                "This week",
                                if is_out { sa.output_this_week_tokens } else { sa.this_week_tokens },
                                if is_out { sb.output_this_week_tokens } else { sb.this_week_tokens },
                                false,
                            ),
                            (
                                "This month",
                                if is_out { sa.output_this_month_tokens } else { sa.this_month_tokens },
                                if is_out { sb.output_this_month_tokens } else { sb.this_month_tokens },
                                false,
                            ),
                            (
                                "Peak day",
                                if is_out { sa.output_peak_tokens } else { sa.peak_tokens },
                                if is_out { sb.output_peak_tokens } else { sb.peak_tokens },
                                false,
                            ),
                            ("Longest streak", sa.longest_streak as u64, sb.longest_streak as u64, true),
                            ("Tracked chats", sa.total_sessions as u64, sb.total_sessions as u64, false),
                        ];

                        let bar_ease = ease_out_cubic(app.compare_anim);
                        for (lbl, va, vb, is_days) in rows {
                            let fmt = |v: u64| {
                                if is_days {
                                    format!("{v}d")
                                } else if lbl == "Tracked chats" {
                                    format_exact_tokens(v)
                                } else {
                                    format_compact_tokens(v)
                                }
                            };
                            let win_a = va > vb;
                            let win_b = vb > va;

                            let (top_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
                            ui.painter().text(
                                Pos2::new(top_r.left(), top_r.center().y),
                                Align2::LEFT_CENTER,
                                fmt(va),
                                FontId::proportional(13.0),
                                if win_a { palette.l4 } else { TEXT_PRIMARY },
                            );
                            ui.painter().text(
                                top_r.center(),
                                Align2::CENTER_CENTER,
                                lbl,
                                FontId::proportional(12.0),
                                TEXT_SECONDARY,
                            );
                            ui.painter().text(
                                Pos2::new(top_r.right(), top_r.center().y),
                                Align2::RIGHT_CENTER,
                                fmt(vb),
                                FontId::proportional(13.0),
                                if win_b { palette.l4 } else { TEXT_PRIMARY },
                            );

                            ui.add_space(4.0);
                            let max_v = va.max(vb).max(1) as f32;
                            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
                            let half_w = (bar_rect.width() - 6.0) * 0.5;
                            let left_track = Rect::from_min_size(bar_rect.min, Vec2::new(half_w, 5.0));
                            let right_track = Rect::from_min_size(Pos2::new(bar_rect.left() + half_w + 6.0, bar_rect.top()), Vec2::new(half_w, 5.0));
                            ui.painter().rect_filled(left_track, Rounding::same(3.0), Color32::from_rgb(24, 24, 27));
                            ui.painter().rect_filled(right_track, Rounding::same(3.0), Color32::from_rgb(24, 24, 27));

                            let fill_a_w = (va as f32 / max_v) * half_w * bar_ease;
                            if fill_a_w > 0.5 {
                                let fa = Rect::from_min_size(Pos2::new(left_track.right() - fill_a_w, left_track.top()), Vec2::new(fill_a_w, 5.0));
                                ui.painter().rect_filled(fa, Rounding::same(3.0), if win_a { palette.l3 } else { Color32::from_rgb(63, 63, 70) });
                            }
                            let fill_b_w = (vb as f32 / max_v) * half_w * bar_ease;
                            if fill_b_w > 0.5 {
                                let fb = Rect::from_min_size(right_track.min, Vec2::new(fill_b_w, 5.0));
                                ui.painter().rect_filled(fb, Rounding::same(3.0), if win_b { palette.l3 } else { Color32::from_rgb(63, 63, 70) });
                            }
                            ui.add_space(12.0);
                        }
                    }

                    ActiveModal::ProjectPicker {
                        search,
                        sort,
                        sort_anim,
                        draft,
                    } => {
                        let dt = ctx.input(|i| i.stable_dt).min(0.05);
                        let sort_target = match *sort {
                            ProjectSort::Recent => 0.0,
                            ProjectSort::Tokens => 1.0,
                            ProjectSort::Cost => 2.0,
                            ProjectSort::Chats => 3.0,
                        };
                        *sort_anim += (sort_target - *sort_anim) * (1.0 - (-dt * 16.0).exp());

                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Watched Projects").size(16.0).strong().color(TEXT_PRIMARY));
                                ui.label(
                                    RichText::new(format!(
                                        "Choose up to 4 workspaces to pin on your dashboard ({}/4 selected)",
                                        draft.len()
                                    ))
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_close_button(ui, "project_picker").clicked() {
                                    close_requested = true;
                                }
                            });
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(12.0);

                        // Search + Sort pills row
                        ui.horizontal(|ui| {
                            draw_styled_text_input(ui, "proj_pick_search", search, "Search projects…", palette);
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Sort by").size(12.0).color(TEXT_MUTED));
                            ui.add_space(6.0);
                            draw_project_sort_pills(ui, sort, *sort_anim);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if draw_ghost_pill(ui, "Auto Top 4", false).clicked() {
                                    *draft = app
                                        .stats
                                        .projects
                                        .iter()
                                        .filter(|p| p.workspace != "Unassigned")
                                        .take(4)
                                        .map(|p| p.workspace.clone())
                                        .collect();
                                }
                            });
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);

                        let pq = search.trim().to_lowercase();
                        let mut sorted_projects: Vec<_> = app
                            .stats
                            .projects
                            .iter()
                            .filter(|p| pq.is_empty() || p.workspace.to_lowercase().contains(&pq))
                            .cloned()
                            .collect();
                        match *sort {
                            ProjectSort::Recent => sorted_projects.sort_by(|a, b| {
                                b.last_active_at
                                    .cmp(&a.last_active_at)
                                    .then_with(|| b.total_tokens.cmp(&a.total_tokens))
                            }),
                            ProjectSort::Tokens => sorted_projects.sort_by(|a, b| {
                                let av = if app.output_only { a.output_tokens } else { a.total_tokens };
                                let bv = if app.output_only { b.output_tokens } else { b.total_tokens };
                                bv.cmp(&av)
                            }),
                            ProjectSort::Cost => sorted_projects.sort_by(|a, b| {
                                b.estimated_cost_usd
                                    .partial_cmp(&a.estimated_cost_usd)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            }),
                            ProjectSort::Chats => sorted_projects.sort_by(|a, b| {
                                b.sessions
                                    .cmp(&a.sessions)
                                    .then_with(|| b.total_tokens.cmp(&a.total_tokens))
                            }),
                        }

                        ScrollArea::vertical()
                            .max_height((max_h - 235.0).max(160.0))
                            .show(ui, |ui| {
                                if sorted_projects.is_empty() {
                                    ui.add_space(20.0);
                                    ui.label(RichText::new("No matching projects.").size(13.0).color(TEXT_MUTED));
                                    return;
                                }
                                let at_limit = draft.len() >= 4;
                                for proj in &sorted_projects {
                                    let is_checked = draft.contains(&proj.workspace);
                                    let can_toggle = is_checked || !at_limit;
                                    let row_w = ui.available_width();
                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, 42.0),
                                        if can_toggle { Sense::click() } else { Sense::hover() },
                                    );
                                    if can_toggle && row_resp.hovered() {
                                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    let rh = anim_hover(ctx, Id::new(("pp_row_h", &proj.workspace)), row_resp.hovered() && can_toggle);
                                    if is_checked {
                                        ui.painter().rect(
                                            row_rect,
                                            Rounding::same(9.0),
                                            Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), 22),
                                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(palette.l4.r(), palette.l4.g(), palette.l4.b(), 100)),
                                        );
                                    } else if rh > 0.01 {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            Rounding::same(9.0),
                                            Color32::from_rgba_unmultiplied(22, 22, 27, (255.0 * rh) as u8),
                                        );
                                    }

                                    // Custom rounded checkbox
                                    let cb_rect = Rect::from_center_size(
                                        Pos2::new(row_rect.left() + 18.0, row_rect.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    if is_checked {
                                        ui.painter().rect_filled(cb_rect, Rounding::same(5.0), palette.l3);
                                        // Crisp vector checkmark
                                        let p1 = Pos2::new(cb_rect.left() + 4.0, cb_rect.center().y);
                                        let p2 = Pos2::new(cb_rect.left() + 6.8, cb_rect.bottom() - 4.2);
                                        let p3 = Pos2::new(cb_rect.right() - 3.6, cb_rect.top() + 4.5);
                                        ui.painter().line_segment([p1, p2], Stroke::new(1.7, Color32::BLACK));
                                        ui.painter().line_segment([p2, p3], Stroke::new(1.7, Color32::BLACK));
                                    } else {
                                        ui.painter().rect(
                                            cb_rect,
                                            Rounding::same(5.0),
                                            Color32::from_rgb(14, 14, 17),
                                            Stroke::new(1.0, if can_toggle { BORDER_HOVER } else { DIVIDER_COLOR }),
                                        );
                                    }

                                    let alpha_txt = if can_toggle { 1.0 } else { 0.45 };
                                    let name_col = Color32::from_rgba_unmultiplied(
                                        255,
                                        255,
                                        255,
                                        (255.0 * alpha_txt) as u8,
                                    );
                                    ui.painter().text(
                                        Pos2::new(cb_rect.right() + 12.0, row_rect.center().y - 7.0),
                                        Align2::LEFT_CENTER,
                                        truncate_chars(&proj.workspace, 34),
                                        FontId::proportional(13.0),
                                        name_col,
                                    );
                                    let rel = if proj.last_active_at.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" · {}", format_relative_time(&proj.last_active_at))
                                    };
                                    ui.painter().text(
                                        Pos2::new(cb_rect.right() + 12.0, row_rect.center().y + 9.0),
                                        Align2::LEFT_CENTER,
                                        format!(
                                            "{} {}{}",
                                            proj.sessions,
                                            if proj.sessions == 1 { "chat" } else { "chats" },
                                            rel
                                        ),
                                        FontId::proportional(11.0),
                                        TEXT_MUTED,
                                    );

                                    let pval = if app.output_only { proj.output_tokens } else { proj.total_tokens };
                                    ui.painter().text(
                                        Pos2::new(row_rect.right() - 72.0, row_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        format_compact_tokens(pval),
                                        FontId::proportional(13.0),
                                        if can_toggle { TEXT_SECONDARY } else { TEXT_MUTED },
                                    );
                                    ui.painter().text(
                                        Pos2::new(row_rect.right() - 12.0, row_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        format_usd(proj.estimated_cost_usd),
                                        FontId::proportional(13.0),
                                        if is_checked { palette.l4 } else { palette.l3 },
                                    );

                                    if can_toggle && row_resp.clicked() {
                                        if is_checked {
                                            draft.retain(|w| w != &proj.workspace);
                                        } else {
                                            draft.push(proj.workspace.clone());
                                        }
                                    }
                                    ui.add_space(4.0);
                                }
                            });

                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if draw_primary_pill(ui, "Save", !draft.is_empty()).clicked() && !draft.is_empty() {
                                modal_action_watched_projects = Some(draft.clone());
                                close_requested = true;
                            }
                            ui.add_space(8.0);
                            if draw_ghost_pill(ui, "Cancel", false).clicked() {
                                close_requested = true;
                            }
                        });
                    }
                }
            });
        });

    if let Some(next_watched) = modal_action_watched_projects {
        app.set_watched_projects(next_watched);
    }

    if let Some(next_theme) = modal_action_theme {
        app.set_theme(ctx, next_theme);
    }
    if let Some(next_wide) = modal_action_wide_mode {
        app.set_wide_mode(next_wide);
    }
    if let Some((ids, target)) = modal_action_assign {
        app.assign_sessions(&ids, &target);
    }
    if modal_action_refresh {
        app.rescan_now(true, true);
    }
    if let Some((dn, hd, pend_av)) = modal_action_save_profile {
        let mut store = load_store();
        if let Some(p) = store.profiles.iter_mut().find(|p| p.id == app.active_profile_id) {
            if !dn.is_empty() {
                p.display_name = dn;
            }
            p.handle = normalize_handle(Some(&hd), &p.display_name);
            p.initials = compute_initials(&p.display_name);
            if let Some(av) = pend_av {
                p.avatar_data_url = av;
            }
        }
        store.wide_mode = app.wide_mode;
        let _ = save_store(&store);
        let scan = Arc::clone(&*app.shared_scan.lock().unwrap());
        let next = build_stats_for_profile(Some(&app.active_profile_id), &scan, &store);
        save_snapshot_cache(&next);
        app.apply_stats(next, false);
    }
    if let Some((dn, hd)) = modal_action_create_profile {
        let mut store = load_store();
        let clean_handle = normalize_handle(Some(&hd), &dn);
        let initials = compute_initials(&dn);
        let slug: String = dn
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let slug = if slug.is_empty() { "profile".to_string() } else { slug };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let new_id = format!("{slug}-{ts:x}");
        store.profiles.push(ProfileRecord {
            id: new_id.clone(),
            is_main: false,
            display_name: dn,
            handle: clean_handle,
            initials,
            avatar_data_url: None,
        });
        store.active_profile_id = new_id.clone();
        let _ = save_store(&store);
        let scan = Arc::clone(&*app.shared_scan.lock().unwrap());
        let next = build_stats_for_profile(Some(&new_id), &scan, &store);
        save_snapshot_cache(&next);
        app.apply_stats(next, true);
    }
    if let Some((a, b)) = modal_action_compare_reload {
        let scan = Arc::clone(&*app.shared_scan.lock().unwrap());
        let store = load_store();
        let new_data = build_compare_result(&a, &b, &scan, &store);
        if let ActiveModal::Compare { data, .. } = &mut app.modal {
            *data = new_data;
        }
        app.compare_anim = 0.0;
    }
    if close_requested {
        app.open_dropdown = None;
        app.modal = ActiveModal::None;
    }
}

fn get_or_load_avatar_cached(
    cache: &mut HashMap<String, (String, TextureHandle)>,
    ctx: &egui::Context,
    key: &str,
    data_url: Option<&str>,
) -> Option<TextureHandle> {
    let url = data_url?;
    if let Some((cached_url, handle)) = cache.get(key) {
        if cached_url == url {
            return Some(handle.clone());
        }
    }
    let tex = decode_circular_avatar_texture(ctx, key, url)?;
    cache.insert(key.to_string(), (url.to_string(), tex.clone()));
    Some(tex)
}

fn decode_circular_avatar_texture(
    ctx: &egui::Context,
    key: &str,
    data_url: &str,
) -> Option<TextureHandle> {
    let (_, b64) = data_url.split_once("base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let rgba = img.resize_exact(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let mut pixels = rgba.into_raw();
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let r = cx.min(cy);

    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * w + x) * 4 + 3;
            if dist > r {
                pixels[idx] = 0;
            } else if dist > r - 1.2 {
                let coverage = ((r - dist) / 1.2).clamp(0.0, 1.0);
                pixels[idx] = (pixels[idx] as f32 * coverage) as u8;
            }
        }
    }

    let color_image = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
    Some(ctx.load_texture(format!("avatar_{key}"), color_image, TextureOptions::LINEAR))
}

fn encode_avatar_data_url(path: &std::path::Path) -> Option<String> {
    let img = image::open(path).ok()?;
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    let x = (w - side) / 2;
    let y = (h - side) / 2;
    let cropped = img.crop_imm(x, y, side, side).resize_exact(
        256,
        256,
        image::imageops::FilterType::Lanczos3,
    );
    let mut buf = Cursor::new(Vec::new());
    cropped
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Some(format!("data:image/jpeg;base64,{b64}"))
}

fn local_date_key_from_iso(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

fn format_date_breaker_label(date_key: &str) -> String {
    if date_key == "unknown" {
        return "Unknown date".to_string();
    }
    let today = Local::now().date_naive();
    let today_key = today.format("%Y-%m-%d").to_string();
    let yest_key = (today - chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    if date_key == today_key {
        "Today".to_string()
    } else if date_key == yest_key {
        "Yesterday".to_string()
    } else {
        format_full_date(date_key)
    }
}

fn format_clock_time(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.with_timezone(&Local).format("%-I:%M %p").to_string())
        .unwrap_or_default()
}

fn format_relative_time(iso: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    let mins = (Utc::now() - dt.with_timezone(&Utc)).num_minutes();
    if mins < 1 {
        "Just now".to_string()
    } else if mins < 60 {
        format!("{mins}m ago")
    } else if mins < 24 * 60 {
        format!("{}h ago", mins / 60)
    } else if mins < 30 * 24 * 60 {
        format!("{}d ago", mins / (24 * 60))
    } else {
        dt.with_timezone(&Local).format("%m/%d/%Y").to_string()
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        format!("{}…", chars[..max_chars].iter().collect::<String>())
    }
}
