//! 点击任务栏天气条弹出的 Fluent 天气浮层卡片（第一版：实况 + 未来 24 小时温度曲线与逐时预报）。
use crate::{
    desktop,
    host::Layer,
    weather::{HourlyPoint, WeatherSnapshot, WeatherState, WeatherStatus, format_temp, wmo_text},
    weather_icons,
};
use cpui::{
    App, Color, ColorStop, Context, FillRule, Font, FontSet, FontSpec, Frame, GradientShape,
    LineCap, LineJoin, Offscreen, Path, Rect, Sizing, StrokeStyle, Theme, Ui,
};
use cpui_render::FontWeight;
use std::{ptr::null_mut, time::Instant};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

const PAD: f32 = 14.;
const CARD_W: f32 = 400.;
const CARD_H: f32 = 384.;
const WIN_W: f32 = CARD_W + PAD * 2.;
const WIN_H: f32 = CARD_H + PAD * 2.;
const WM_MOUSELEAVE: u32 = 0x02a3;
pub(crate) const CANCEL: u32 = WM_APP + 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Locate,
    Refresh,
    OpenSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Locate,
    Refresh,
    Settings,
    ActionPrimary,
}

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    border: Color,
    surface: Color,
    subcard: Color,
    subcard_border: Color,
    fg: Color,
    fg_sub: Color,
    fg_muted: Color,
    accent: Color,
    accent_fg: Color,
    curve_stroke: Color,
    curve_fill_top: Color,
    curve_fill_bot: Color,
    pill_hover: Color,
    pill_border: Color,
    press_bg: Color,
    guide_line: Color,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                border: Color::hex(0x3e3e44),
                surface: Color::hex(0x232327),
                subcard: Color::hex(0x2c2c32),
                subcard_border: Color::hex(0x3c3c44),
                fg: Color::hex(0xffffff),
                fg_sub: Color::hex(0xd2d2d8),
                fg_muted: Color::hex(0x9898a2),
                accent: Color::hex(0x60cdff),
                accent_fg: Color::hex(0x101216),
                curve_stroke: Color::hex(0x60cdff),
                curve_fill_top: Color::hex(0x38a5ff).alpha(0.42),
                curve_fill_bot: Color::hex(0x38a5ff).alpha(0.03),
                pill_hover: Color::hex(0x3a3a42),
                pill_border: Color::hex(0x46464f),
                press_bg: Color::hex(0xffffff).alpha(0.13),
                guide_line: Color::hex(0xffffff).alpha(0.16),
            }
        } else {
            Self {
                dark: false,
                border: Color::hex(0xdcdce0),
                surface: Color::hex(0xfaf9f8),
                subcard: Color::hex(0xffffff),
                subcard_border: Color::hex(0xe8e7ec),
                fg: Color::hex(0x1a1a1d),
                fg_sub: Color::hex(0x4a4a52),
                fg_muted: Color::hex(0x767680),
                accent: Color::hex(0x0067c0),
                accent_fg: Color::hex(0xffffff),
                curve_stroke: Color::hex(0x33a3ff),
                curve_fill_top: Color::hex(0x42a5ff).alpha(0.55),
                curve_fill_bot: Color::hex(0x64b5ff).alpha(0.05),
                pill_hover: Color::hex(0xf0f0f4),
                pill_border: Color::hex(0xdedee2),
                press_bg: Color::hex(0x000000).alpha(0.095),
                guide_line: Color::hex(0x000000).alpha(0.12),
            }
        }
    }
}

fn card_rect() -> Rect {
    Rect::new(PAD, PAD, CARD_W, CARD_H)
}
fn settings_rect() -> Rect {
    let c = card_rect();
    Rect::new(c.right() - 16. - 30., c.y + 14., 30., 30.)
}
fn refresh_rect() -> Rect {
    let s = settings_rect();
    Rect::new(s.x - 6. - 30., s.y, 30., 30.)
}
fn locate_rect() -> Rect {
    let r = refresh_rect();
    Rect::new(r.x - 6. - 30., r.y, 30., 30.)
}
fn forecast_card_rect() -> Rect {
    let c = card_rect();
    Rect::new(c.x + 16., c.y + 150., c.w - 32., 202.)
}
fn chart_rect() -> Rect {
    let fc = forecast_card_rect();
    Rect::new(fc.x + 16., fc.y + 42., fc.w - 32., 74.)
}
fn empty_action_rect() -> Rect {
    let c = card_rect();
    Rect::new(c.x + (c.w - 156.) * 0.5, c.y + 236., 156., 34.)
}

fn fit_ellipsis(f: &mut Frame, font: Font, s: &str, max_w: f32) -> String {
    if max_w <= 4. || s.is_empty() {
        return String::new();
    }
    if f.measure(font, s) <= max_w {
        return s.to_owned();
    }
    let dots = f.measure(font, "…");
    let limit = (max_w - dots).max(0.);
    let mut end = 0;
    for (i, ch) in s.char_indices() {
        let next = i + ch.len_utf8();
        if f.measure(font, &s[..next]) > limit {
            break;
        }
        end = next;
    }
    let mut out = s[..end].trim_end().to_owned();
    out.push('…');
    out
}

fn draw_icon(f: &mut Frame, glyph: &str, size: f32, at: (f32, f32), color: Color, clip: Rect) {
    let snapped = (size * f.scale() * 0.5).round() * 2. / f.scale();
    let font = Font::mono(snapped);
    let gx = at.0 - f.measure(font, glyph) * 0.5;
    f.text(font, (gx, at.1 + snapped * 0.5), glyph, color, clip);
}

fn ambient_tint(snap: Option<&WeatherSnapshot>, dark: bool) -> Color {
    match snap {
        Some(s) if s.weather_code <= 1 && s.is_day => {
            if dark {
                Color::hex(0xf59e0b)
            } else {
                Color::hex(0xf6c96c)
            }
        }
        Some(s) if s.weather_code <= 1 && !s.is_day => {
            if dark {
                Color::hex(0xd4a348)
            } else {
                Color::hex(0xe8d5a8)
            }
        }
        Some(s) if s.weather_code >= 51 => Color::hex(0x4b93d6),
        _ => {
            if dark {
                Color::hex(0x60a5fa)
            } else {
                Color::hex(0xc8d8e8)
            }
        }
    }
}

struct WeatherCard {
    dark: bool,
    state: WeatherState,
    hover: Option<Target>,
    pressed: Option<Target>,
    hover_hour: Option<usize>,
}

impl WeatherCard {
    fn new(state: WeatherState, dark: bool) -> Self {
        Self {
            dark,
            state,
            hover: None,
            pressed: None,
            hover_hour: None,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Target> {
        if !card_rect().contains(x, y) {
            return None;
        }
        if settings_rect().contains(x, y) {
            return Some(Target::Settings);
        }
        if refresh_rect().contains(x, y) {
            return Some(Target::Refresh);
        }
        if locate_rect().contains(x, y) {
            return Some(Target::Locate);
        }
        if self.state.snapshot.is_none() && empty_action_rect().contains(x, y) {
            return Some(Target::ActionPrimary);
        }
        None
    }

    fn hit_chart_hour(&self, x: f32, y: f32) -> Option<usize> {
        let snap = self.state.snapshot.as_ref()?;
        if snap.hourly.len() < 2 {
            return None;
        }
        let cr = chart_rect();
        let hit_box = Rect::new(cr.x - 6., cr.y - 6., cr.w + 12., cr.h + 12.);
        if !hit_box.contains(x, y) {
            return None;
        }
        let ratio = ((x - cr.x) / cr.w.max(1.)).clamp(0., 1.);
        let idx = (ratio * (snap.hourly.len() - 1) as f32).round() as usize;
        Some(idx.min(snap.hourly.len() - 1))
    }

    fn paint_backdrop(&self, f: &mut Frame, p: &Palette) {
        let card = card_rect();
        let inner = card.inset(1., 1.);
        f.shadow(
            card,
            12.,
            12.,
            4.,
            Color::hex(0).alpha(if p.dark { 0.48 } else { 0.17 }),
            None,
        );
        f.rounded(card, 12., p.border);
        f.rounded(inner, 11., p.surface);

        let tint = ambient_tint(self.state.snapshot.as_ref(), p.dark);
        f.within_rounded(inner, 11., (0, 0), (0, 0, i32::MAX, i32::MAX), |f| {
            let peak = if p.dark { 0.14 } else { 0.22 };
            let mid = if p.dark { 0.05 } else { 0.08 };
            f.fill_gradient(
                inner,
                0.,
                GradientShape::Linear(205.),
                &[
                    ColorStop::new(tint.alpha(peak), 0.),
                    ColorStop::new(tint.alpha(mid), 0.28),
                    ColorStop::new(tint.alpha(0.), 0.62),
                    ColorStop::new(tint.alpha(0.), 1.),
                ],
                inner,
            );
            let hi = if p.dark {
                Color::hex(0xffffff).alpha(0.06)
            } else {
                Color::hex(0xffffff).alpha(0.80)
            };
            f.rect(Rect::new(inner.x, inner.y, inner.w, 1.), hi);
        });
    }

    fn paint_header_button(
        &self,
        f: &mut Frame,
        p: &Palette,
        rect: Rect,
        target: Target,
        glyph: &str,
        bordered: bool,
    ) {
        let hovered = self.hover == Some(target);
        let pressed = self.pressed == Some(target);
        let bg = if pressed {
            p.press_bg
        } else if hovered {
            p.pill_hover
        } else if bordered {
            if p.dark {
                Color::hex(0xffffff).alpha(0.05)
            } else {
                Color::hex(0xffffff).alpha(0.75)
            }
        } else {
            Color::hex(0).alpha(0.)
        };
        if bg.a > 0.001 {
            f.rounded(rect, 7., bg);
        }
        if hovered || (bordered && !p.dark) {
            f.stroke_rounded(
                rect,
                7.,
                StrokeStyle::new(1.),
                p.pill_border.alpha(if hovered { 1. } else { 0.72 }),
                card_rect(),
            );
        }
        let ink = if hovered { p.fg } else { p.fg_sub };
        draw_icon(
            f,
            glyph,
            14.5,
            (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
            ink,
            rect,
        );
    }

    fn paint_header(&self, f: &mut Frame, p: &Palette) {
        let c = card_rect();
        let loc_btn = locate_rect();
        let max_left_w = (loc_btn.x - c.x - 26.).max(80.);

        let city_title = self
            .state
            .snapshot
            .as_ref()
            .map(WeatherSnapshot::display_city)
            .unwrap_or("天气");
        let subtitle = match (&self.state.snapshot, &self.state.status) {
            (Some(s), WeatherStatus::Loading) => format!("{} · 刷新中…", s.subtitle()),
            (Some(s), WeatherStatus::Error(_)) => format!("{} · 离线缓存", s.subtitle()),
            (Some(s), _) => s.subtitle(),
            (None, WeatherStatus::Loading) => "正在定位并获取天气…".into(),
            (None, WeatherStatus::LocationDenied) => "未开启系统定位权限".into(),
            (None, WeatherStatus::NeedCity) => "尚未选择城市".into(),
            (None, WeatherStatus::Error(msg)) => msg.clone(),
            (None, _) => "等待天气数据".into(),
        };

        let title_font = Font::ui(20.).weight(FontWeight::SEMIBOLD);
        let sub_font = Font::ui(12.);
        let title_fit = fit_ellipsis(f, title_font, city_title, max_left_w);
        let sub_fit = fit_ellipsis(f, sub_font, &subtitle, max_left_w);
        f.text(title_font, (c.x + 18., c.y + 34.), &title_fit, p.fg, c);
        f.text(sub_font, (c.x + 18., c.y + 53.), &sub_fit, p.fg_muted, c);

        self.paint_header_button(f, p, locate_rect(), Target::Locate, "\u{e707}", false);
        self.paint_header_button(f, p, refresh_rect(), Target::Refresh, "\u{e72c}", false);
        self.paint_header_button(f, p, settings_rect(), Target::Settings, "\u{e713}", true);
    }

    fn paint_hero(&self, f: &mut Frame, p: &Palette, snap: &WeatherSnapshot) {
        let c = card_rect();
        let icon_rect = Rect::new(c.x + 20., c.y + 74., 56., 56.);
        weather_icons::draw(f, icon_rect, snap.weather_code, snap.is_day, p.dark, 1.);

        let temp_str = format_temp(snap.temp);
        let temp_font = Font::ui(44.);
        let temp_x = icon_rect.right() + 12.;
        let temp_y = c.y + 117.;
        f.text(temp_font, (temp_x, temp_y), &temp_str, p.fg, c);
        let temp_w = f.measure(temp_font, &temp_str);

        let info_x = temp_x + temp_w + 18.;
        let info_w = (c.right() - 18. - info_x).max(60.);
        let cond_font = Font::ui(16.).weight(FontWeight::SEMIBOLD);
        let meta_font = Font::ui(12.5);

        let cond = fit_ellipsis(f, cond_font, snap.condition(), info_w);
        let range_feels = fit_ellipsis(
            f,
            meta_font,
            &format!(
                "最高 {} 最低 {} · 体感 {}",
                format_temp(snap.high),
                format_temp(snap.low),
                format_temp(snap.apparent_temp)
            ),
            info_w,
        );
        let precip = fit_ellipsis(
            f,
            meta_font,
            &format!("降水概率 {}% · 湿度 {}%", snap.precip_prob, snap.humidity),
            info_w,
        );

        f.text(cond_font, (info_x, c.y + 87.), &cond, p.fg, c);
        f.text(meta_font, (info_x, c.y + 107.), &range_feels, p.fg_sub, c);
        f.text(meta_font, (info_x, c.y + 126.), &precip, p.fg_muted, c);
    }

    fn paint_hourly(&self, f: &mut Frame, p: &Palette, snap: &WeatherSnapshot) {
        let fc = forecast_card_rect();
        f.rounded(fc, 10., p.subcard);
        f.stroke_rounded(fc, 10., StrokeStyle::new(1.), p.subcard_border, card_rect());

        let header_font = Font::ui(13.5).weight(FontWeight::SEMIBOLD);
        let range_font = Font::ui(12.);
        f.text(
            header_font,
            (fc.x + 14., fc.y + 25.),
            "未来 24 小时",
            p.fg,
            fc,
        );

        let right_text = if let Some(idx) = self.hover_hour
            && let Some(pt) = snap.hourly.get(idx)
        {
            format!(
                "{} · {} {} · 降水 {}%",
                pt.label,
                format_temp(pt.temp),
                wmo_text(pt.weather_code),
                pt.precip_prob
            )
        } else if let Some((lo, hi)) = snap.hourly_range() {
            format!("{} 至 {}", format_temp(lo), format_temp(hi))
        } else {
            String::new()
        };
        if !right_text.is_empty() {
            let rw = f.measure(range_font, &right_text);
            let ink = if self.hover_hour.is_some() {
                p.accent
            } else {
                p.fg_muted
            };
            f.text(
                range_font,
                (fc.right() - 14. - rw, fc.y + 25.),
                &right_text,
                ink,
                fc,
            );
        }

        if snap.hourly.len() >= 2 {
            self.paint_curve(f, p, &snap.hourly);
        }
        self.paint_hourly_columns(f, p, &snap.hourly);
    }

    fn paint_curve(&self, f: &mut Frame, p: &Palette, hourly: &[HourlyPoint]) {
        let cr = chart_rect();
        let n = hourly.len();
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for pt in hourly {
            lo = lo.min(pt.temp);
            hi = hi.max(pt.temp);
        }
        let span = (hi - lo).max(3.0);
        let top_pad = 6.;
        let bot_pad = 10.;
        let usable_h = (cr.h - top_pad - bot_pad).max(12.);

        let pts: Vec<(f32, f32)> = hourly
            .iter()
            .enumerate()
            .map(|(i, pt)| {
                let x = cr.x + cr.w * (i as f32 / (n - 1) as f32);
                let norm = (pt.temp - lo) / span;
                let y = cr.y + top_pad + usable_h * (1. - norm);
                (x, y)
            })
            .collect();

        // Catmull-Rom 转为平滑三次贝塞尔曲线。
        let mut line = Path::new();
        let mut area = Path::new();
        line.move_to(pts[0].0, pts[0].1);
        area.move_to(pts[0].0, cr.bottom());
        area.line_to(pts[0].0, pts[0].1);
        for i in 0..(n - 1) {
            let p0 = pts[i.saturating_sub(1)];
            let p1 = pts[i];
            let p2 = pts[i + 1];
            let p3 = pts[(i + 2).min(n - 1)];
            let c1 = (
                p1.0 + (p2.0 - p0.0) / 6.,
                (p1.1 + (p2.1 - p0.1) / 6.).clamp(cr.y, cr.bottom()),
            );
            let c2 = (
                p2.0 - (p3.0 - p1.0) / 6.,
                (p2.1 - (p3.1 - p1.1) / 6.).clamp(cr.y, cr.bottom()),
            );
            line.cubic_to(c1.0, c1.1, c2.0, c2.1, p2.0, p2.1);
            area.cubic_to(c1.0, c1.1, c2.0, c2.1, p2.0, p2.1);
        }
        area.line_to(pts[n - 1].0, cr.bottom());
        area.close();

        f.fill_path_gradient(
            &area,
            FillRule::NonZero,
            GradientShape::Linear(180.),
            &[
                ColorStop::new(p.curve_fill_top, 0.),
                ColorStop::new(p.curve_fill_bot, 1.),
            ],
            cr,
            cr,
        );
        f.stroke_path(
            &line,
            StrokeStyle::new(2.2)
                .cap(LineCap::Round)
                .join(LineJoin::Round),
            p.curve_stroke,
            Rect::new(cr.x - 2., cr.y - 4., cr.w + 4., cr.h + 8.),
        );

        if let Some(idx) = self.hover_hour
            && let Some(&(hx, hy)) = pts.get(idx)
        {
            f.rect(Rect::new(hx - 0.5, cr.y, 1., cr.h), p.guide_line);
            f.rounded(Rect::new(hx - 4.5, hy - 4.5, 9., 9.), 4.5, p.subcard);
            f.rounded(Rect::new(hx - 3., hy - 3., 6., 6.), 3., p.curve_stroke);
        }
    }

    fn paint_hourly_columns(&self, f: &mut Frame, p: &Palette, hourly: &[HourlyPoint]) {
        if hourly.is_empty() {
            return;
        }
        let fc = forecast_card_rect();
        // 每隔 3 小时取 1 列，共 8 列，与目标效果图对齐。
        let slots: Vec<&HourlyPoint> = hourly.iter().step_by(3).take(8).collect();
        let count = slots.len().max(1);
        let pad_x = 8.;
        let col_w = (fc.w - pad_x * 2.) / count as f32;
        let label_font = Font::ui(11.);
        let temp_font = Font::ui(12.5).weight(FontWeight::SEMIBOLD);

        let label_y = fc.y + 134.;
        let icon_y = fc.y + 142.;
        let temp_y = fc.y + 184.;

        for (i, pt) in slots.iter().enumerate() {
            let cx = fc.x + pad_x + col_w * (i as f32 + 0.5);
            let lw = f.measure(label_font, &pt.label);
            f.text(
                label_font,
                (cx - lw * 0.5, label_y),
                &pt.label,
                p.fg_muted,
                fc,
            );

            weather_icons::draw(
                f,
                Rect::new(cx - 10., icon_y, 20., 20.),
                pt.weather_code,
                pt.is_day,
                p.dark,
                1.,
            );

            let ts = format_temp(pt.temp);
            let tw = f.measure(temp_font, &ts);
            f.text(temp_font, (cx - tw * 0.5, temp_y), &ts, p.fg, fc);
        }
    }

    fn paint_empty(&self, f: &mut Frame, p: &Palette) {
        let c = card_rect();
        let mid_x = c.x + c.w * 0.5;
        weather_icons::draw(
            f,
            Rect::new(mid_x - 28., c.y + 104., 56., 56.),
            2,
            true,
            p.dark,
            0.9,
        );
        let (title, hint) = match &self.state.status {
            WeatherStatus::Loading => ("正在获取天气信息", "首次定位可能需要几秒，请稍候"),
            WeatherStatus::LocationDenied => (
                "未开启 Windows 定位权限",
                "请在系统隐私设置开启定位，或前往设置手动指定城市",
            ),
            WeatherStatus::NeedCity => ("尚未设置天气城市", "请在设置中搜索并选择需要显示的城市"),
            WeatherStatus::Error(_) => ("暂时无法获取天气", "请检查网络连接，或点击右上角刷新重试"),
            _ => ("等待天气数据", "点击右上角刷新或前往设置配置城市"),
        };
        let t_font = Font::ui(15.5).weight(FontWeight::SEMIBOLD);
        let h_font = Font::ui(12.5);
        let tw = f.measure(t_font, title);
        let hw = f.measure(h_font, hint);
        f.text(t_font, (mid_x - tw * 0.5, c.y + 188.), title, p.fg, c);
        f.text(h_font, (mid_x - hw * 0.5, c.y + 210.), hint, p.fg_muted, c);

        let btn = empty_action_rect();
        let hov = self.hover == Some(Target::ActionPrimary);
        let prs = self.pressed == Some(Target::ActionPrimary);
        let fill = if prs {
            p.accent.alpha(0.82)
        } else if hov {
            p.accent.alpha(0.92)
        } else {
            p.accent
        };
        f.rounded(btn, 7., fill);
        let btn_font = Font::ui(13.).weight(FontWeight::SEMIBOLD);
        let label = "打开设置配置城市";
        let lw = f.measure(btn_font, label);
        f.text(
            btn_font,
            (btn.x + (btn.w - lw) * 0.5, btn.y + 21.5),
            label,
            p.accent_fg,
            btn,
        );
    }

    fn paint_footer(&self, f: &mut Frame, p: &Palette) {
        let c = card_rect();
        let font = Font::ui(11.);
        let y = c.bottom() - 11.;
        f.text(font, (c.x + 18., y), "数据来源 Open-Meteo", p.fg_muted, c);
        let hint = "滚轮可切换歌词 / 天气";
        let hw = f.measure(font, hint);
        f.text(font, (c.right() - 18. - hw, y), hint, p.fg_muted, c);
    }
}

impl App for WeatherCard {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.custom_area(0, Sizing::FILL, Sizing::FILL);
    }
    fn paint(&mut self, _: u32, f: &mut Frame<'_>, _: Rect) {
        let p = Palette::new(self.dark);
        self.paint_backdrop(f, &p);
        self.paint_header(f, &p);
        if let Some(snap) = &self.state.snapshot {
            self.paint_hero(f, &p, snap);
            self.paint_hourly(f, &p, snap);
        } else {
            self.paint_empty(f, &p);
        }
        self.paint_footer(f, &p);
    }
}

struct Canvas {
    target: Offscreen,
    context: Context,
}

impl Canvas {
    fn new(dark: bool, scale: f32) -> Option<Self> {
        let mut fonts = FontSet::default();
        fonts.ui = vec![FontSpec::Name("Microsoft YaHei UI".into())];
        fonts.mono = vec![
            FontSpec::Name("Segoe Fluent Icons".into()),
            FontSpec::Name("Segoe MDL2 Assets".into()),
        ];
        let target = Offscreen::with_fonts(WIN_W, WIN_H, scale, &fonts)
            .ok()?
            .transparent(true);
        Some(Self {
            target,
            context: Context::new(if dark { Theme::dark() } else { Theme::light() }),
        })
    }

    fn draw(&mut self, card: &mut WeatherCard) {
        self.context.frame(&mut self.target, card);
    }
}

pub unsafe extern "system" fn procedure(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_CLOSE || m == WM_ACTIVATE && a & 0xffff == WA_INACTIVE as usize {
            PostMessageW(h, CANCEL, 0, 0);
            return 0;
        }
        DefWindowProcW(h, m, a, b)
    }
}

pub struct Popup {
    layer: Layer,
    card: WeatherCard,
    canvas: Canvas,
    scale: f32,
    anchor_x: i32,
    anchor_y: i32,
    slide_from: i32,
    last_y: i32,
    started: Instant,
    alpha: u8,
    dirty: bool,
    state_rev: u64,
}

impl Popup {
    pub fn hwnd(&self) -> HWND {
        self.layer.hwnd
    }

    pub fn open(anchor: RECT, state: WeatherState) -> Option<Self> {
        let dark = !desktop::apps_light();
        unsafe {
            let monitor = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let mut dx = 96;
            let mut dy = 96;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let mut popup = Self::build(
                WeatherCard::new(state, dark),
                anchor,
                info.rcWork,
                dx.max(96) as f32 / 96.,
            )?;
            popup.tick().ok()?;
            let h = popup.hwnd();
            if SetWindowPos(
                h,
                HWND_TOPMOST,
                popup.anchor_x,
                popup.last_y,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOSIZE,
            ) == 0
            {
                return None;
            }
            SetForegroundWindow(h);
            SetFocus(h);
            Some(popup)
        }
    }

    fn build(mut card: WeatherCard, anchor: RECT, work: RECT, dpi: f32) -> Option<Self> {
        let scale = dpi
            .min((work.right - work.left) as f32 / WIN_W)
            .min((work.bottom - work.top) as f32 / WIN_H);
        if scale <= 0. {
            return None;
        }
        let mut canvas = Canvas::new(card.dark, scale)?;
        canvas.draw(&mut card);
        let snap = canvas.target.snapshot();
        let (cx, cy) = (snap.width as i32, snap.height as i32);
        let px = |v: f32| (v * scale).round() as i32;
        let pad_px = px(PAD);
        let gap_px = px(8.);
        let edge_px = px(8.);

        let anchor_cx = (anchor.left + anchor.right) / 2;
        let min_x = work.left + edge_px - pad_px;
        let max_x = (work.right - edge_px + pad_px - cx).max(min_x);
        let x = (anchor_cx - cx / 2).clamp(min_x, max_x);

        let room_above = anchor.top.min(work.bottom) - work.top;
        let room_below = work.bottom - anchor.bottom.max(work.top);
        let place_above = room_above >= cy - pad_px * 2 + gap_px || room_above >= room_below;
        let min_y = work.top + edge_px - pad_px;
        let max_y = (work.bottom - edge_px + pad_px - cy).max(min_y);
        let target_y = if place_above {
            (anchor.top.min(work.bottom) - gap_px - cy + pad_px).clamp(min_y, max_y)
        } else {
            (anchor.bottom.max(work.top) + gap_px - pad_px).clamp(min_y, max_y)
        };
        let slide_delta = px(10.) * if place_above { 1 } else { -1 };
        let start_y = target_y + slide_delta;

        let layer = Layer::new_custom(
            null_mut(),
            false,
            x,
            start_y,
            cx,
            cy,
            w!("TaskbarLyricsWeatherFlyout"),
            procedure,
            true,
        )
        .ok()?;
        let state_rev = card.state.rev;
        Some(Self {
            layer,
            card,
            canvas,
            scale,
            anchor_x: x,
            anchor_y: target_y,
            slide_from: start_y,
            last_y: start_y,
            started: Instant::now(),
            alpha: 0,
            dirty: true,
            state_rev,
        })
    }

    pub fn sync(&mut self, state: &WeatherState) {
        let dark = !desktop::apps_light();
        if dark != self.card.dark {
            self.card.dark = dark;
            self.dirty = true;
        }
        if state.rev != self.state_rev {
            self.state_rev = state.rev;
            self.card.state = state.clone();
            self.dirty = true;
        }
    }

    pub fn animating(&self) -> bool {
        self.alpha < 255 || self.last_y != self.anchor_y
    }

    pub fn tick(&mut self) -> std::io::Result<()> {
        let t = (self.started.elapsed().as_secs_f32() / 0.15).min(1.);
        let ease = 1. - (1. - t).powi(3);
        let alpha = (255. * ease).round().max(1.) as u8;
        let next_y = (self.slide_from as f32 + (self.anchor_y - self.slide_from) as f32 * ease)
            .round() as i32;
        if next_y != self.last_y {
            self.last_y = next_y;
            unsafe {
                SetWindowPos(
                    self.hwnd(),
                    HWND_TOPMOST,
                    self.anchor_x,
                    next_y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
        }
        if self.dirty {
            self.canvas.draw(&mut self.card);
        }
        if self.dirty || alpha != self.alpha {
            let image = self.canvas.target.snapshot();
            self.layer
                .present_alpha(&image.pixels, image.width as i32, alpha)?;
            self.alpha = alpha;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn event(&mut self, msg: &MSG) -> Option<Action> {
        let x = (msg.lParam as i16) as f32 / self.scale;
        let y = ((msg.lParam >> 16) as i16) as f32 / self.scale;
        match msg.message {
            CANCEL | WM_CLOSE => return Some(Action::Close),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if msg.wParam as u16 == VK_ESCAPE {
                    return Some(Action::Close);
                }
            }
            WM_MOUSEMOVE => {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd(),
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut tracking);
                }
                let hit = self.card.hit(x, y);
                let hour = self.card.hit_chart_hour(x, y);
                if hit != self.card.hover || hour != self.card.hover_hour {
                    self.card.hover = hit;
                    self.card.hover_hour = hour;
                    self.dirty = true;
                }
            }
            WM_MOUSELEAVE => {
                if self.card.hover.is_some()
                    || self.card.pressed.is_some()
                    || self.card.hover_hour.is_some()
                {
                    self.card.hover = None;
                    self.card.pressed = None;
                    self.card.hover_hour = None;
                    self.dirty = true;
                }
            }
            WM_LBUTTONDOWN => {
                let hit = self.card.hit(x, y);
                self.card.hover = hit;
                if hit.is_some() {
                    self.card.pressed = hit;
                    self.dirty = true;
                } else if !card_rect().contains(x, y) {
                    return Some(Action::Close);
                }
            }
            WM_LBUTTONUP => {
                let hit = self.card.hit(x, y);
                self.card.hover = hit;
                let clicked = self.card.pressed.take().filter(|&p| Some(p) == hit);
                self.dirty = true;
                if let Some(target) = clicked {
                    return match target {
                        Target::Locate => Some(Action::Locate),
                        Target::Refresh => Some(Action::Refresh),
                        Target::Settings | Target::ActionPrimary => Some(Action::OpenSettings),
                    };
                }
            }
            WM_RBUTTONUP => {
                if !card_rect().contains(x, y) {
                    return Some(Action::Close);
                }
            }
            _ => unsafe {
                TranslateMessage(msg);
                DispatchMessageW(msg);
            },
        }
        None
    }
}

pub fn check() {
    let state = WeatherState {
        snapshot: Some(crate::weather::fixture_snapshot()),
        status: WeatherStatus::Ready,
        rev: 1,
    };
    let mut card = WeatherCard::new(state, false);
    let mut canvas = Canvas::new(false, 1.).unwrap();
    canvas.draw(&mut card);

    let loc = locate_rect();
    assert_eq!(
        card.hit(loc.x + loc.w * 0.5, loc.y + loc.h * 0.5),
        Some(Target::Locate)
    );
    let rf = refresh_rect();
    assert_eq!(
        card.hit(rf.x + rf.w * 0.5, rf.y + rf.h * 0.5),
        Some(Target::Refresh)
    );
    let st = settings_rect();
    assert_eq!(
        card.hit(st.x + st.w * 0.5, st.y + st.h * 0.5),
        Some(Target::Settings)
    );
    let cr = chart_rect();
    assert_eq!(card.hit_chart_hour(cr.x, cr.y + cr.h * 0.5), Some(0));
    assert_eq!(card.hit_chart_hour(cr.right(), cr.y + cr.h * 0.5), Some(23));

    let p = Popup::build(
        card,
        RECT {
            left: 20,
            top: 1032,
            right: 200,
            bottom: 1080,
        },
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        },
        1.25,
    )
    .unwrap();
    let pad_px = (PAD * 1.25_f32).round() as i32;
    assert!(p.anchor_x + pad_px >= 0 && p.anchor_y >= 0);
}

pub fn samples(dir: &std::path::Path) {
    use std::fs;
    fs::create_dir_all(dir).unwrap();
    check();
    let ready = WeatherState {
        snapshot: Some(crate::weather::fixture_snapshot()),
        status: WeatherStatus::Ready,
        rev: 1,
    };
    let denied = WeatherState {
        snapshot: None,
        status: WeatherStatus::LocationDenied,
        rev: 1,
    };
    for (name, dark, state, hover_hour) in [
        ("weather-light", false, ready.clone(), None),
        ("weather-dark", true, ready.clone(), Some(15)),
        ("weather-denied-light", false, denied, None),
    ] {
        let mut card = WeatherCard::new(state, dark);
        card.hover_hour = hover_hour;
        let mut canvas = Canvas::new(dark, 1.5).unwrap();
        canvas.draw(&mut card);
        let snap = canvas.target.snapshot();
        let mut data = Vec::with_capacity((snap.width * snap.height * 4) as usize);
        let bg = if dark { 24u32 } else { 235u32 };
        for px in &snap.pixels {
            let [b, g, r, a] = px.to_le_bytes();
            let k = ((255 - a) as u32 * bg / 255) as u8;
            data.extend_from_slice(&[
                r.saturating_add(k),
                g.saturating_add(k),
                b.saturating_add(k),
                255,
            ]);
        }
        fs::write(
            dir.join(format!("{name}.png")),
            cpui_render::png::encode(snap.width, snap.height, &data),
        )
        .unwrap();
    }
    // 导出任务栏天气条样例（浅色/深色/悬停）及全部天气图标网格。
    for (name, light, hover) in [
        ("bar-light", true, true),
        ("bar-dark", false, false),
        ("bar-dark-hover", false, true),
    ] {
        let mut s = crate::view::Surface::new(360, 72, 1.5);
        s.app.light = light;
        s.app.cfg.fixed_width = false;
        s.app.cfg.shadow = !light;
        s.app.weather = Some(crate::weather::fixture_snapshot());
        s.app.weather_status = WeatherStatus::Ready;
        s.app.hover = hover;
        s.app.switch_slot(crate::view::Slot::Weather, 1.);
        s.draw_at(400);
        let px = s.pixels();
        let bg: u32 = if light { 238 } else { 32 };
        let mut data = Vec::with_capacity(px.len() * 4);
        for p in px {
            let [b, g, r, a] = p.to_le_bytes();
            let k = ((255 - a) as u32 * bg / 255) as u8;
            data.extend_from_slice(&[
                r.saturating_add(k),
                g.saturating_add(k),
                b.saturating_add(k),
                255,
            ]);
        }
        fs::write(
            dir.join(format!("{name}.png")),
            cpui_render::png::encode(360, 72, &data),
        )
        .unwrap();
    }
}
