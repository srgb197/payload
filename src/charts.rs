use crate::data::{CumulativePoint, DailyCell, HourlyPoint, MonthlyPoint, WeeklyPoint};
use egui::{Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Ui, Vec2};

pub const BG_COLOR: Color32 = Color32::from_rgb(0, 0, 0);
pub const SURFACE_COLOR: Color32 = Color32::from_rgb(7, 7, 9);
pub const MODAL_BG: Color32 = Color32::from_rgb(9, 9, 11);
pub const BORDER_COLOR: Color32 = Color32::from_rgb(38, 38, 41);
pub const BORDER_HOVER: Color32 = Color32::from_rgb(52, 52, 60);
pub const DIVIDER_COLOR: Color32 = Color32::from_rgb(29, 29, 32);
pub const TEXT_PRIMARY: Color32 = Color32::WHITE;
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(142, 142, 147);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122);
pub const AVATAR_BG: Color32 = Color32::from_rgb(127, 138, 146);
pub const CELL_EMPTY: Color32 = Color32::from_rgb(28, 28, 30);
pub const TOOLTIP_BG: Color32 = Color32::from_rgb(35, 35, 38);
pub const TOOLTIP_BORDER: Color32 = Color32::from_rgb(56, 56, 61);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppTheme {
    Emerald,
    Crimson,
    Amber,
    Cobalt,
    Violet,
    Mono,
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub l1: Color32,
    pub l2: Color32,
    pub l3: Color32,
    pub l4: Color32,
}

impl AppTheme {
    pub const ALL: [AppTheme; 6] = [
        AppTheme::Emerald,
        AppTheme::Crimson,
        AppTheme::Amber,
        AppTheme::Cobalt,
        AppTheme::Violet,
        AppTheme::Mono,
    ];

    pub fn id(self) -> &'static str {
        match self {
            AppTheme::Emerald => "emerald",
            AppTheme::Crimson => "crimson",
            AppTheme::Amber => "amber",
            AppTheme::Cobalt => "cobalt",
            AppTheme::Violet => "violet",
            AppTheme::Mono => "mono",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppTheme::Emerald => "Emerald",
            AppTheme::Crimson => "Crimson",
            AppTheme::Amber => "Amber",
            AppTheme::Cobalt => "Cobalt",
            AppTheme::Violet => "Violet",
            AppTheme::Mono => "Mono",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "crimson" => AppTheme::Crimson,
            "amber" => AppTheme::Amber,
            "cobalt" => AppTheme::Cobalt,
            "violet" => AppTheme::Violet,
            "mono" => AppTheme::Mono,
            _ => AppTheme::Emerald,
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            AppTheme::Emerald => ThemePalette {
                l1: Color32::from_rgb(19, 68, 50),
                l2: Color32::from_rgb(20, 116, 81),
                l3: Color32::from_rgb(16, 163, 127),
                l4: Color32::from_rgb(52, 211, 153),
            },
            AppTheme::Crimson => ThemePalette {
                l1: Color32::from_rgb(79, 20, 24),
                l2: Color32::from_rgb(138, 28, 34),
                l3: Color32::from_rgb(212, 46, 52),
                l4: Color32::from_rgb(248, 113, 113),
            },
            AppTheme::Amber => ThemePalette {
                l1: Color32::from_rgb(74, 42, 14),
                l2: Color32::from_rgb(138, 78, 16),
                l3: Color32::from_rgb(217, 119, 6),
                l4: Color32::from_rgb(251, 191, 36),
            },
            AppTheme::Cobalt => ThemePalette {
                l1: Color32::from_rgb(20, 44, 88),
                l2: Color32::from_rgb(29, 78, 166),
                l3: Color32::from_rgb(59, 130, 246),
                l4: Color32::from_rgb(96, 165, 250),
            },
            AppTheme::Violet => ThemePalette {
                l1: Color32::from_rgb(54, 28, 92),
                l2: Color32::from_rgb(98, 48, 168),
                l3: Color32::from_rgb(139, 92, 246),
                l4: Color32::from_rgb(167, 139, 250),
            },
            AppTheme::Mono => ThemePalette {
                l1: Color32::from_rgb(52, 52, 58),
                l2: Color32::from_rgb(92, 92, 102),
                l3: Color32::from_rgb(161, 161, 170),
                l4: Color32::from_rgb(244, 244, 245),
            },
        }
    }
}

fn lerp_c32(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

impl ThemePalette {
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            l1: lerp_c32(self.l1, other.l1, t),
            l2: lerp_c32(self.l2, other.l2, t),
            l3: lerp_c32(self.l3, other.l3, t),
            l4: lerp_c32(self.l4, other.l4, t),
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Clone, Debug)]
pub struct TooltipRequest {
    pub anchor: Rect,
    pub title: String,
    pub subtitle: String,
}

pub fn format_compact_tokens(num: u64) -> String {
    if num >= 1_000_000_000 {
        let s = format!("{:.2}", num as f64 / 1_000_000_000.0);
        let s = s.strip_suffix(".00").unwrap_or(&s);
        format!("{s}B")
    } else if num >= 1_000_000 {
        let s = format!("{:.1}", num as f64 / 1_000_000.0);
        let s = s.strip_suffix(".0").unwrap_or(&s);
        format!("{s}M")
    } else if num >= 1_000 {
        let s = format!("{:.1}", num as f64 / 1_000.0);
        let s = s.strip_suffix(".0").unwrap_or(&s);
        format!("{s}K")
    } else {
        format_exact_tokens(num)
    }
}

pub fn format_exact_tokens(num: u64) -> String {
    let s = num.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub fn format_short_date(date_key: &str) -> String {
    let parts: Vec<&str> = date_key.split('-').collect();
    if parts.len() != 3 {
        return date_key.to_string();
    }
    let m: usize = parts[1].parse().unwrap_or(1);
    let d: usize = parts[2].parse().unwrap_or(1);
    format!("{} {}", MONTHS.get(m.saturating_sub(1)).unwrap_or(&""), d)
}

pub fn format_full_date(date_key: &str) -> String {
    let parts: Vec<&str> = date_key.split('-').collect();
    if parts.len() != 3 {
        return date_key.to_string();
    }
    let y = parts[0];
    let m: usize = parts[1].parse().unwrap_or(1);
    let d: usize = parts[2].parse().unwrap_or(1);
    format!("{} {}, {}", MONTHS.get(m.saturating_sub(1)).unwrap_or(&""), d, y)
}

pub fn format_hour_label(h: u32) -> String {
    match h {
        0 => "12 AM".to_string(),
        1..=11 => format!("{h} AM"),
        12 => "12 PM".to_string(),
        _ => format!("{} PM", h - 12),
    }
}

pub fn format_usd(val: f64) -> String {
    if val >= 100.0 {
        format!("${:.0}", val)
    } else if val >= 10.0 {
        format!("${:.1}", val)
    } else {
        format!("${:.2}", val)
    }
}

pub fn metric_unit(output_only: bool) -> &'static str {
    if output_only {
        "output tokens"
    } else {
        "tokens"
    }
}

pub fn paint_floating_tooltip(ctx: &egui::Context, tip: &TooltipRequest, alpha: f32) {
    if alpha <= 0.01 {
        return;
    }
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("payload_floating_tooltip"),
    ));

    let font_title = FontId::proportional(12.0);
    let font_sub = FontId::proportional(12.0);

    let galley_title = if tip.title.is_empty() {
        None
    } else {
        Some(painter.layout_no_wrap(
            tip.title.clone(),
            font_title,
            Color32::from_rgba_unmultiplied(228, 228, 231, (255.0 * alpha) as u8),
        ))
    };

    let wrap_width = 240.0;
    let galley_sub = if tip.subtitle.is_empty() {
        None
    } else {
        Some(painter.layout(
            tip.subtitle.clone(),
            font_sub,
            Color32::from_rgba_unmultiplied(161, 161, 170, (255.0 * alpha) as u8),
            wrap_width,
        ))
    };

    let title_sz = galley_title.as_ref().map(|g| g.size()).unwrap_or(Vec2::ZERO);
    let sub_sz = galley_sub.as_ref().map(|g| g.size()).unwrap_or(Vec2::ZERO);
    let gap = if galley_title.is_some() && galley_sub.is_some() {
        2.0
    } else {
        0.0
    };
    let pad = Vec2::new(11.0, 6.0);
    let box_sz = Vec2::new(
        title_sz.x.max(sub_sz.x) + pad.x * 2.0,
        title_sz.y + sub_sz.y + gap + pad.y * 2.0,
    );

    let place_below = tip.anchor.top() < box_sz.y + 20.0;
    let cx = tip
        .anchor
        .center()
        .x
        .clamp(screen.left() + box_sz.x * 0.5 + 10.0, screen.right() - box_sz.x * 0.5 - 10.0);
    let y_anim = (1.0 - alpha) * 4.0;
    let top_y = if place_below {
        tip.anchor.bottom() + 8.0 - y_anim
    } else {
        tip.anchor.top() - box_sz.y - 8.0 + y_anim
    };

    let box_rect = Rect::from_min_size(Pos2::new(cx - box_sz.x * 0.5, top_y), box_sz);
    let a_u8 = (255.0 * alpha) as u8;
    let bg = Color32::from_rgba_unmultiplied(TOOLTIP_BG.r(), TOOLTIP_BG.g(), TOOLTIP_BG.b(), a_u8);
    let border = Color32::from_rgba_unmultiplied(
        TOOLTIP_BORDER.r(),
        TOOLTIP_BORDER.g(),
        TOOLTIP_BORDER.b(),
        a_u8,
    );

    // Subtle shadow
    painter.rect_filled(
        box_rect.translate(Vec2::new(0.0, 4.0)),
        Rounding::same(10.0),
        Color32::from_rgba_unmultiplied(0, 0, 0, (140.0 * alpha) as u8),
    );
    painter.rect(
        box_rect,
        Rounding::same(10.0),
        bg,
        Stroke::new(1.0, border),
    );

    let mut cur_y = box_rect.top() + pad.y;
    if let Some(gt) = galley_title {
        painter.galley(Pos2::new(box_rect.left() + pad.x, cur_y), gt, Color32::WHITE);
        cur_y += title_sz.y + gap;
    }
    if let Some(gs) = galley_sub {
        painter.galley(Pos2::new(box_rect.left() + pad.x, cur_y), gs, Color32::WHITE);
    }
}

fn brighten(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        (c.r() as f32 * factor).min(255.0) as u8,
        (c.g() as f32 * factor).min(255.0) as u8,
        (c.b() as f32 * factor).min(255.0) as u8,
    )
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        ((c.a() as f32) * alpha.clamp(0.0, 1.0)).round() as u8,
    )
}

/// Crisp vector-painted chevron that smoothly rotates from down (`open_t = 0.0`)
/// to up (`open_t = 1.0`). Zero font-glyph dependency (never renders `?`).
pub fn paint_chevron(painter: &egui::Painter, center: Pos2, open_t: f32, color: Color32) {
    let dir = 1.0 - 2.0 * open_t.clamp(0.0, 1.0);
    let half_w = 3.6;
    let half_h = 2.0 * dir;
    let p_left = Pos2::new(center.x - half_w, center.y - half_h);
    let p_mid = Pos2::new(center.x, center.y + half_h);
    let p_right = Pos2::new(center.x + half_w, center.y - half_h);
    let stroke = Stroke::new(1.4, color);
    painter.line_segment([p_left, p_mid], stroke);
    painter.line_segment([p_mid, p_right], stroke);
}

/// Unified fixed height for all 4 Token Activity views (Daily / Weekly / Monthly / Cumulative)
/// so switching tabs never causes any vertical layout shift.
pub fn activity_stage_height(avail_w: f32) -> f32 {
    let gap = 3.0;
    let cell_sz = ((avail_w - gap * 52.0) / 53.0).max(6.0);
    let grid_h = cell_sz * 7.0 + gap * 6.0;
    let month_h = 22.0;
    (grid_h + month_h).max(134.0)
}

fn morph_slice(current: &mut Vec<f32>, targets: &[f32], dt: f32) -> bool {
    if current.len() != targets.len() {
        current.resize(targets.len(), 0.0);
    }
    let alpha = (1.0 - (-dt * 14.0).exp()).clamp(0.0, 1.0);
    let mut moving = false;
    for (c, &t) in current.iter_mut().zip(targets.iter()) {
        let diff = t - *c;
        if diff.abs() > 0.0015 {
            *c += diff * alpha;
            if (t - *c).abs() <= 0.0015 {
                *c = t;
            } else {
                moving = true;
            }
        } else {
            *c = t;
        }
    }
    moving
}

pub fn compute_weekly_targets(weekly: &[WeeklyPoint], output_only: bool) -> Vec<f32> {
    let max_val = weekly
        .iter()
        .map(|w| if output_only { w.output_tokens } else { w.total_tokens })
        .max()
        .unwrap_or(1)
        .max(1);
    weekly
        .iter()
        .map(|w| {
            let v = if output_only { w.output_tokens } else { w.total_tokens };
            if v == 0 {
                0.0
            } else {
                (v as f64 / max_val as f64) as f32
            }
        })
        .collect()
}

pub fn compute_monthly_targets(monthly: &[MonthlyPoint], output_only: bool) -> Vec<f32> {
    let max_val = monthly
        .iter()
        .map(|m| if output_only { m.output_tokens } else { m.total_tokens })
        .max()
        .unwrap_or(1)
        .max(1);
    monthly
        .iter()
        .map(|m| {
            let v = if output_only { m.output_tokens } else { m.total_tokens };
            if v == 0 {
                0.0
            } else {
                (v as f64 / max_val as f64) as f32
            }
        })
        .collect()
}

pub fn compute_cumulative_targets(cumulative: &[CumulativePoint], output_only: bool) -> Vec<f32> {
    if cumulative.len() < 2 {
        return Vec::new();
    }
    let get_val = |pt: &CumulativePoint| -> u64 {
        if output_only {
            pt.cumulative_output_tokens
        } else {
            pt.cumulative_tokens
        }
    };
    let min_val = get_val(&cumulative[0]);
    let max_val = get_val(cumulative.last().unwrap()).max(min_val + 1);
    let span = (max_val - min_val) as f64;
    cumulative
        .iter()
        .map(|pt| ((get_val(pt).saturating_sub(min_val)) as f64 / span) as f32)
        .collect()
}

pub fn compute_hourly_targets(hourly: &[HourlyPoint], output_only: bool) -> Vec<f32> {
    let max_val = hourly
        .iter()
        .map(|h| if output_only { h.output_tokens } else { h.total_tokens })
        .max()
        .unwrap_or(1)
        .max(1);
    hourly
        .iter()
        .map(|h| {
            let v = if output_only { h.output_tokens } else { h.total_tokens };
            if v == 0 {
                0.0
            } else {
                (v as f64 / max_val as f64) as f32
            }
        })
        .collect()
}

pub fn draw_daily_heatmap(
    ui: &mut Ui,
    daily: &[DailyCell],
    output_only: bool,
    now_secs: f64,
    panel_alpha: f32,
    palette: ThemePalette,
) -> Option<TooltipRequest> {
    let avail_w = ui.available_width();
    let gap = 3.0;
    let cell_sz = ((avail_w - gap * 52.0) / 53.0).max(6.0);
    let grid_h = cell_sz * 7.0 + gap * 6.0;
    let total_h = activity_stage_height(avail_w);
    let top_pad = ((total_h - (grid_h + 22.0)) * 0.5).max(0.0);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::hover());
    let painter = ui.painter_at(rect);
    let hover_pos = response.hover_pos();

    let mut non_zero: Vec<u64> = daily
        .iter()
        .filter(|c| !c.is_future)
        .map(|c| if output_only { c.output_tokens } else { c.total_tokens })
        .filter(|&v| v > 0)
        .collect();
    non_zero.sort_unstable();

    let q25 = non_zero
        .get(non_zero.len() / 4)
        .copied()
        .unwrap_or(1)
        .max(1);
    let q50 = non_zero
        .get(non_zero.len() / 2)
        .copied()
        .unwrap_or(1)
        .max(1);
    let q75 = non_zero
        .get((non_zero.len() * 3) / 4)
        .copied()
        .unwrap_or(1)
        .max(1);

    let mut tooltip: Option<TooltipRequest> = None;
    let mut hovered_draw: Option<(Rect, Color32)> = None;

    for cell in daily {
        if cell.is_future {
            continue;
        }
        let val = if output_only {
            cell.output_tokens
        } else {
            cell.total_tokens
        };
        let x = rect.left() + cell.week_index as f32 * (cell_sz + gap);
        let y = rect.top() + top_pad + cell.day_of_week as f32 * (cell_sz + gap);
        let base_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell_sz));

        let base_color = if val == 0 {
            CELL_EMPTY
        } else if val <= q25 {
            palette.l1
        } else if val <= q50 {
            palette.l2
        } else if val <= q75 {
            palette.l3
        } else {
            palette.l4
        };

        let is_hovered = hover_pos.map_or(false, |p| base_rect.expand(1.5).contains(p));
        if is_hovered {
            hovered_draw = Some((base_rect, base_color));
            tooltip = Some(TooltipRequest {
                anchor: base_rect,
                title: format_short_date(&cell.date),
                subtitle: format!("{} {}", format_exact_tokens(val), metric_unit(output_only)),
            });
            continue;
        }

        let mut draw_rect = base_rect;
        let mut draw_color = base_color;

        if val > 0 {
            // Varied randomized idle breathing shimmer matching CSS cellBreathe (5.2s-10s, 0%-62% calm rest)
            let seed = (cell.week_index as u64)
                .wrapping_mul(31)
                .wrapping_add((cell.day_of_week as u64).wrapping_mul(17))
                .wrapping_add(val)
                % 997;
            let dur_s = 5.2 + (seed % 48) as f64 * 0.1;
            let phase_s = ((seed * 73) % 1000) as f64 * 0.001 * dur_s;
            let t = ((now_secs + phase_s) % dur_s) / dur_s;
            let pulse = if t > 0.62 {
                let u = (t - 0.62) / 0.38;
                // Smooth bell curve peaking at u = 0.42
                (u * std::f64::consts::PI).sin() as f32
            } else {
                0.0
            };
            if pulse > 0.01 {
                let scale = 1.0 + 0.09 * pulse;
                draw_rect = Rect::from_center_size(base_rect.center(), Vec2::splat(cell_sz * scale));
                draw_color = brighten(base_color, 1.0 + 0.24 * pulse);
                // Soft accent ambient glow
                let glow_alpha = (38.0 * pulse * panel_alpha) as u8;
                painter.rect_filled(
                    draw_rect.expand(2.0),
                    Rounding::same(5.0),
                    Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), glow_alpha),
                );
            }
        }

        let c = Color32::from_rgba_unmultiplied(
            draw_color.r(),
            draw_color.g(),
            draw_color.b(),
            (255.0 * panel_alpha) as u8,
        );
        painter.rect_filled(draw_rect, Rounding::same(3.0), c);
    }

    if let Some((hrect, hcol)) = hovered_draw {
        let zoomed = Rect::from_center_size(hrect.center(), Vec2::splat(cell_sz * 1.24));
        painter.rect(
            zoomed,
            Rounding::same(4.0),
            brighten(hcol, 1.18),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 130)),
        );
    }

    // Month labels aligned to first week column of each month
    let mut last_month: Option<u32> = None;
    let label_y = rect.top() + top_pad + grid_h + 7.0;
    let text_col = Color32::from_rgba_unmultiplied(
        TEXT_SECONDARY.r(),
        TEXT_SECONDARY.g(),
        TEXT_SECONDARY.b(),
        (255.0 * panel_alpha) as u8,
    );
    for w in 0..53 {
        let week_cells: Vec<&DailyCell> = daily
            .iter()
            .filter(|c| c.week_index == w && !c.is_future)
            .collect();
        if week_cells.is_empty() {
            continue;
        }
        let first_of_month = week_cells
            .iter()
            .copied()
            .find(|c| c.date.get(8..10) == Some("01"));
        let rep = first_of_month.unwrap_or(week_cells[0]);
        let should_draw = if w == 0 {
            last_month = Some(rep.month);
            true
        } else if let Some(fm) = first_of_month {
            if Some(fm.month) != last_month {
                last_month = Some(fm.month);
                true
            } else {
                false
            }
        } else {
            false
        };
        if should_draw {
            let lx = rect.left() + w as f32 * (cell_sz + gap);
            painter.text(
                Pos2::new(lx, label_y),
                Align2::LEFT_TOP,
                MONTHS.get(rep.month as usize).unwrap_or(&""),
                FontId::proportional(11.5),
                text_col,
            );
        }
    }

    tooltip
}

pub fn draw_weekly_chart(
    ui: &mut Ui,
    weekly: &[WeeklyPoint],
    output_only: bool,
    norms: &mut Vec<f32>,
    dt: f32,
    panel_alpha: f32,
    palette: ThemePalette,
) -> (Option<TooltipRequest>, bool) {
    let avail_w = ui.available_width();
    let box_h = activity_stage_height(avail_w);
    let (outer, response) = ui.allocate_exact_size(Vec2::new(avail_w, box_h), Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect(
        outer,
        Rounding::same(12.0),
        with_alpha(Color32::from_rgb(5, 5, 6), panel_alpha),
        Stroke::new(1.0, with_alpha(DIVIDER_COLOR, panel_alpha)),
    );

    if weekly.is_empty() {
        painter.text(
            outer.center(),
            Align2::CENTER_CENTER,
            "No weekly activity yet",
            FontId::proportional(13.0),
            with_alpha(TEXT_MUTED, panel_alpha),
        );
        return (None, false);
    }

    let inner = outer.shrink2(Vec2::new(14.0, 12.0));
    let targets = compute_weekly_targets(weekly, output_only);
    let morphing = morph_slice(norms, &targets, dt);

    let gap = 4.0;
    let n = weekly.len();
    let bar_w = ((inner.width() - gap * (n.saturating_sub(1) as f32)) / n as f32).max(2.0);
    let hover_pos = response.hover_pos();
    let mut tooltip = None;

    for (idx, w) in weekly.iter().enumerate() {
        let val = if output_only {
            w.output_tokens
        } else {
            w.total_tokens
        };
        let norm = norms.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let bar_h = if norm > 0.001 {
            (norm * (inner.height() - 6.0)).max(4.0)
        } else {
            2.0
        };
        let x = inner.left() + idx as f32 * (bar_w + gap);
        let bar_rect = Rect::from_min_max(
            Pos2::new(x, inner.bottom() - bar_h),
            Pos2::new(x + bar_w, inner.bottom()),
        );
        let hit_rect = Rect::from_min_max(
            Pos2::new(x - 1.5, inner.top()),
            Pos2::new(x + bar_w + 1.5, inner.bottom()),
        );
        let hovered = hover_pos.map_or(false, |p| hit_rect.contains(p));
        let fill = if val > 0 {
            if hovered { palette.l4 } else { palette.l3 }
        } else if hovered {
            Color32::from_rgb(42, 42, 46)
        } else {
            CELL_EMPTY
        };
        painter.rect_filled(bar_rect, Rounding::same(2.0), with_alpha(fill, panel_alpha));

        if hovered {
            tooltip = Some(TooltipRequest {
                anchor: bar_rect,
                title: format!(
                    "{} – {}",
                    format_short_date(&w.week_start),
                    format_short_date(&w.week_end)
                ),
                subtitle: format!("{} {}", format_exact_tokens(val), metric_unit(output_only)),
            });
        }
    }

    (tooltip, morphing)
}

pub fn draw_monthly_chart(
    ui: &mut Ui,
    monthly: &[MonthlyPoint],
    output_only: bool,
    norms: &mut Vec<f32>,
    dt: f32,
    panel_alpha: f32,
    palette: ThemePalette,
) -> (Option<TooltipRequest>, bool) {
    let avail_w = ui.available_width();
    let box_h = activity_stage_height(avail_w);
    let (outer, response) = ui.allocate_exact_size(Vec2::new(avail_w, box_h), Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect(
        outer,
        Rounding::same(12.0),
        with_alpha(Color32::from_rgb(5, 5, 6), panel_alpha),
        Stroke::new(1.0, with_alpha(DIVIDER_COLOR, panel_alpha)),
    );

    if monthly.is_empty() {
        return (None, false);
    }

    let inner = outer.shrink2(Vec2::new(16.0, 10.0));
    let label_h = 18.0;
    let chart_h = (inner.height() - label_h).max(40.0);
    let targets = compute_monthly_targets(monthly, output_only);
    let morphing = morph_slice(norms, &targets, dt);

    let gap = 14.0;
    let n = monthly.len();
    let bar_w = ((inner.width() - gap * (n.saturating_sub(1) as f32)) / n as f32).max(8.0);
    let hover_pos = response.hover_pos();
    let mut tooltip = None;

    for (idx, m) in monthly.iter().enumerate() {
        let val = if output_only {
            m.output_tokens
        } else {
            m.total_tokens
        };
        let norm = norms.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let bar_h = if norm > 0.001 {
            (norm * (chart_h - 6.0)).max(4.0)
        } else {
            2.0
        };
        let x = inner.left() + idx as f32 * (bar_w + gap);
        let bar_bottom = inner.top() + chart_h;
        let bar_rect = Rect::from_min_max(
            Pos2::new(x, bar_bottom - bar_h),
            Pos2::new(x + bar_w, bar_bottom),
        );
        let hit_rect = Rect::from_min_max(
            Pos2::new(x - 3.0, inner.top()),
            Pos2::new(x + bar_w + 3.0, bar_bottom),
        );
        let hovered = hover_pos.map_or(false, |p| hit_rect.contains(p));
        let fill = if val > 0 {
            if hovered { palette.l4 } else { palette.l3 }
        } else if hovered {
            Color32::from_rgb(42, 42, 46)
        } else {
            CELL_EMPTY
        };
        painter.rect_filled(bar_rect, Rounding::same(5.0), with_alpha(fill, panel_alpha));

        painter.text(
            Pos2::new(x + bar_w * 0.5, inner.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            &m.short_label,
            FontId::proportional(11.0),
            with_alpha(if hovered { TEXT_PRIMARY } else { TEXT_SECONDARY }, panel_alpha),
        );

        if hovered {
            let days_lbl = if m.active_days == 1 {
                "1 active day".to_string()
            } else {
                format!("{} active days", m.active_days)
            };
            tooltip = Some(TooltipRequest {
                anchor: bar_rect,
                title: m.label.clone(),
                subtitle: format!(
                    "{} {} · {}",
                    format_exact_tokens(val),
                    metric_unit(output_only),
                    days_lbl
                ),
            });
        }
    }

    (tooltip, morphing)
}

pub fn draw_cumulative_chart(
    ui: &mut Ui,
    cumulative: &[CumulativePoint],
    output_only: bool,
    norms: &mut Vec<f32>,
    dt: f32,
    panel_alpha: f32,
    palette: ThemePalette,
) -> (Option<TooltipRequest>, bool) {
    let avail_w = ui.available_width();
    let box_h = activity_stage_height(avail_w);
    let (outer, response) = ui.allocate_exact_size(Vec2::new(avail_w, box_h), Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect(
        outer,
        Rounding::same(12.0),
        with_alpha(Color32::from_rgb(5, 5, 6), panel_alpha),
        Stroke::new(1.0, with_alpha(DIVIDER_COLOR, panel_alpha)),
    );

    if cumulative.len() < 2 {
        return (None, false);
    }

    let inner = outer.shrink2(Vec2::new(14.0, 12.0));
    let get_val = |pt: &CumulativePoint| -> u64 {
        if output_only {
            pt.cumulative_output_tokens
        } else {
            pt.cumulative_tokens
        }
    };
    let targets = compute_cumulative_targets(cumulative, output_only);
    let morphing = morph_slice(norms, &targets, dt);

    let n = cumulative.len();
    let mut pts = Vec::with_capacity(n);
    for idx in 0..n {
        let x = inner.left() + (idx as f32 / (n - 1) as f32) * inner.width();
        let norm = norms.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let y = inner.bottom() - norm * (inner.height() - 6.0);
        pts.push(Pos2::new(x, y));
    }

    // Translucent area under curve
    let area_alpha = (52.0 * panel_alpha) as u8;
    let area_color = Color32::from_rgba_unmultiplied(palette.l3.r(), palette.l3.g(), palette.l3.b(), area_alpha);
    let mut mesh = egui::Mesh::default();
    for (i, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, area_color);
        mesh.colored_vertex(Pos2::new(p.x, inner.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            let base = (i * 2) as u32;
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(pts.clone(), Stroke::new(2.0, with_alpha(palette.l3, panel_alpha))));

    let mut tooltip = None;
    if let Some(pos) = response.hover_pos() {
        let rel_x = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
        let idx = ((rel_x * (n - 1) as f32).round() as usize).min(n - 1);
        let target_pt = &cumulative[idx];
        let dot_pos = pts[idx];
        painter.circle(dot_pos, 4.5, palette.l4, Stroke::new(2.0, BG_COLOR));
        tooltip = Some(TooltipRequest {
            anchor: Rect::from_center_size(dot_pos, Vec2::splat(10.0)),
            title: format_full_date(&target_pt.date),
            subtitle: format!(
                "{} cumulative {}",
                format_exact_tokens(get_val(target_pt)),
                metric_unit(output_only)
            ),
        });
    }

    (tooltip, morphing)
}

pub fn draw_hourly_rhythm(
    ui: &mut Ui,
    hourly: &[HourlyPoint],
    output_only: bool,
    norms: &mut Vec<f32>,
    dt: f32,
    palette: ThemePalette,
) -> (Option<TooltipRequest>, bool) {
    let avail_w = ui.available_width();
    let box_h = 108.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(avail_w, box_h), Sense::hover());
    let painter = ui.painter_at(rect);

    if hourly.is_empty() {
        return (None, false);
    }

    let targets = compute_hourly_targets(hourly, output_only);
    let morphing = morph_slice(norms, &targets, dt);

    let gap = 3.0;
    let bar_w = ((rect.width() - gap * 23.0) / 24.0).max(3.0);
    let hover_pos = response.hover_pos();
    let mut tooltip = None;

    for (idx, h) in hourly.iter().enumerate() {
        let val = if output_only {
            h.output_tokens
        } else {
            h.total_tokens
        };
        let norm = norms.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let bar_h = if norm > 0.001 {
            (norm * (rect.height() - 8.0)).max(4.0)
        } else {
            2.0
        };
        let x = rect.left() + idx as f32 * (bar_w + gap);
        let bar_rect = Rect::from_min_max(
            Pos2::new(x, rect.bottom() - bar_h),
            Pos2::new(x + bar_w, rect.bottom()),
        );
        let hit_rect = Rect::from_min_max(
            Pos2::new(x - 1.5, rect.top()),
            Pos2::new(x + bar_w + 1.5, rect.bottom()),
        );
        let hovered = hover_pos.map_or(false, |p| hit_rect.contains(p));
        let fill = if val > 0 {
            if hovered { palette.l4 } else { palette.l3 }
        } else if hovered {
            Color32::from_rgb(42, 42, 46)
        } else {
            CELL_EMPTY
        };
        painter.rect_filled(bar_rect, Rounding::same(2.0), fill);

        if hovered {
            let next_h = (h.hour + 1) % 24;
            tooltip = Some(TooltipRequest {
                anchor: bar_rect,
                title: format!("{} – {}", format_hour_label(h.hour), format_hour_label(next_h)),
                subtitle: format!("{} {}", format_exact_tokens(val), metric_unit(output_only)),
            });
        }
    }

    (tooltip, morphing)
}
