//! 基于 CPUI 矢量路径绘制的 Fluent 风格昼夜天气图标，任务栏与天气浮层共用。
use crate::weather::{WeatherIconKind, wmo_kind};
use cpui::{
    Color, ColorStop, FillRule, Frame, GradientShape, LineCap, LineJoin, Path, Rect, StrokeStyle,
};
use std::f32::consts::PI;

fn circle_path(cx: f32, cy: f32, r: f32) -> Path {
    let mut p = Path::new();
    p.rounded_rect(Rect::new(cx - r, cy - r, r * 2., r * 2.), r);
    p
}

fn draw_sun(f: &mut Frame, cx: f32, cy: f32, r: f32, alpha: f32, clip: Rect) {
    let glow = Rect::new(cx - r * 1.65, cy - r * 1.65, r * 3.3, r * 3.3);
    f.fill_gradient(
        glow,
        glow.w * 0.5,
        GradientShape::Radial,
        &[
            ColorStop::new(Color::hex(0xffb830).alpha(0.24 * alpha), 0.),
            ColorStop::new(Color::hex(0xffb830).alpha(0.08 * alpha), 0.36),
            ColorStop::new(Color::hex(0xffb830).alpha(0.), 0.62),
            ColorStop::new(Color::hex(0xffb830).alpha(0.), 1.),
        ],
        clip,
    );
    // 温和的 12 齿太阳光晕环，在 18px~58px 下均保持柔和圆润。
    let rays = 12usize;
    let outer = r * 1.18;
    let inner = r * 0.96;
    let mut ring = Path::new();
    for i in 0..(rays * 2) {
        let a = (i as f32 / (rays * 2) as f32) * 2. * PI - PI * 0.5;
        let rad = if i % 2 == 0 { outer } else { inner };
        let px = cx + a.cos() * rad;
        let py = cy + a.sin() * rad;
        if i == 0 {
            ring.move_to(px, py);
        } else {
            ring.line_to(px, py);
        }
    }
    ring.close();
    f.fill_path_gradient(
        &ring,
        FillRule::NonZero,
        GradientShape::Linear(135.),
        &[
            ColorStop::new(Color::hex(0xffe066).alpha(0.95 * alpha), 0.),
            ColorStop::new(Color::hex(0xf59e0b).alpha(0.95 * alpha), 1.),
        ],
        Rect::new(cx - outer, cy - outer, outer * 2., outer * 2.),
        clip,
    );
    let body = circle_path(cx, cy, r * 0.94);
    f.fill_path_gradient(
        &body,
        FillRule::NonZero,
        GradientShape::Linear(135.),
        &[
            ColorStop::new(Color::hex(0xfff1a8).alpha(alpha), 0.),
            ColorStop::new(Color::hex(0xffca3a).alpha(alpha), 0.48),
            ColorStop::new(Color::hex(0xf59e0b).alpha(alpha), 1.),
        ],
        Rect::new(cx - r, cy - r, r * 2., r * 2.),
        clip,
    );
    f.stroke_path(
        &body,
        StrokeStyle::new((r * 0.09).max(0.6)),
        Color::hex(0xd97706).alpha(0.32 * alpha),
        clip,
    );
}

fn draw_moon(f: &mut Frame, cx: f32, cy: f32, r: f32, alpha: f32, clip: Rect) {
    // 计算两个圆的交点，构造平滑新月（开口朝左上，弧腹朝右下，与参考效果图一致）。
    let dx = -r * 0.42;
    let dy = -r * 0.40;
    let r2 = r * 0.88;
    let d = (dx * dx + dy * dy).sqrt();
    let a = (r * r - r2 * r2 + d * d) / (2. * d);
    let h = (r * r - a * a).max(0.).sqrt();
    let ux = dx / d;
    let uy = dy / d;
    let mx = cx + a * ux;
    let my = cy + a * uy;
    let p1 = (mx + h * (-uy), my + h * ux);
    let p2 = (mx - h * (-uy), my - h * ux);
    let c2 = (cx + dx, cy + dy);

    let norm = |mut ang: f32| {
        while ang < 0. {
            ang += 2. * PI;
        }
        while ang >= 2. * PI {
            ang -= 2. * PI;
        }
        ang
    };
    let ang1_a = norm((p1.1 - cy).atan2(p1.0 - cx));
    let ang1_b = norm((p2.1 - cy).atan2(p2.0 - cx));
    // 沿外圆顺时针走较长弧段（绕过右下腹）
    let mut sweep1 = ang1_b - ang1_a;
    if sweep1 <= 0. {
        sweep1 += 2. * PI;
    }
    let (start1, end1) = if sweep1 >= PI {
        (ang1_a, ang1_a + sweep1)
    } else {
        (ang1_b, ang1_b + (2. * PI - sweep1))
    };
    let tip_end = (cx + end1.cos() * r, cy + end1.sin() * r);
    let tip_start = (cx + start1.cos() * r, cy + start1.sin() * r);

    let ang2_from = norm((tip_end.1 - c2.1).atan2(tip_end.0 - c2.0));
    let ang2_to = norm((tip_start.1 - c2.1).atan2(tip_start.0 - c2.0));
    let mut sweep2 = ang2_to - ang2_from;
    if sweep2 > PI {
        sweep2 -= 2. * PI;
    } else if sweep2 < -PI {
        sweep2 += 2. * PI;
    }

    let mut path = Path::new();
    let steps_outer = 28;
    for i in 0..=steps_outer {
        let t = i as f32 / steps_outer as f32;
        let ang = start1 + (end1 - start1) * t;
        let x = cx + ang.cos() * r;
        let y = cy + ang.sin() * r;
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    let steps_inner = 22;
    for i in 1..steps_inner {
        let t = i as f32 / steps_inner as f32;
        let ang = ang2_from + sweep2 * t;
        let x = c2.0 + ang.cos() * r2;
        let y = c2.1 + ang.sin() * r2;
        path.line_to(x, y);
    }
    path.close();

    let glow = Rect::new(cx - r * 1.55, cy - r * 1.55, r * 3.1, r * 3.1);
    f.fill_gradient(
        glow,
        glow.w * 0.5,
        GradientShape::Radial,
        &[
            ColorStop::new(Color::hex(0xffc94d).alpha(0.18 * alpha), 0.),
            ColorStop::new(Color::hex(0xffc94d).alpha(0.06 * alpha), 0.34),
            ColorStop::new(Color::hex(0xffc94d).alpha(0.), 0.60),
            ColorStop::new(Color::hex(0xffc94d).alpha(0.), 1.),
        ],
        clip,
    );
    f.fill_path_gradient(
        &path,
        FillRule::NonZero,
        GradientShape::Linear(135.),
        &[
            ColorStop::new(Color::hex(0xffe588).alpha(alpha), 0.),
            ColorStop::new(Color::hex(0xffc642).alpha(alpha), 0.55),
            ColorStop::new(Color::hex(0xf59f0b).alpha(alpha), 1.),
        ],
        Rect::new(cx - r, cy - r, r * 2., r * 2.),
        clip,
    );
    f.stroke_path(
        &path,
        StrokeStyle::new((r * 0.085).max(0.6)).join(LineJoin::Round),
        Color::hex(0xd97706).alpha(0.45 * alpha),
        clip,
    );
}

fn draw_cloud(
    f: &mut Frame,
    rect: Rect,
    top_hex: u32,
    bottom_hex: u32,
    border_hex: u32,
    alpha: f32,
    clip: Rect,
) {
    let x = rect.x;
    let y = rect.y;
    let w = rect.w;
    let h = rect.h;
    let base_h = h * 0.52;
    let base = Rect::new(x, y + h - base_h, w, base_h);
    let mut p = Path::new();
    p.rounded_rect(base, base_h * 0.5);
    let left_r = h * 0.34;
    let main_r = h * 0.44;
    let right_r = h * 0.31;
    let lc = (x + w * 0.30, y + h - base_h * 0.84);
    let mc = (x + w * 0.54, y + main_r + h * 0.03);
    let rc = (x + w * 0.74, y + h - base_h * 0.80);
    p.rounded_rect(
        Rect::new(lc.0 - left_r, lc.1 - left_r, left_r * 2., left_r * 2.),
        left_r,
    );
    p.rounded_rect(
        Rect::new(mc.0 - main_r, mc.1 - main_r, main_r * 2., main_r * 2.),
        main_r,
    );
    p.rounded_rect(
        Rect::new(rc.0 - right_r, rc.1 - right_r, right_r * 2., right_r * 2.),
        right_r,
    );
    f.fill_path_gradient(
        &p,
        FillRule::NonZero,
        GradientShape::Linear(180.),
        &[
            ColorStop::new(Color::hex(top_hex).alpha(alpha), 0.),
            ColorStop::new(Color::hex(bottom_hex).alpha(alpha), 1.),
        ],
        rect,
        clip,
    );
    f.rounded(
        Rect::new(
            base.x + base_h * 0.25,
            base.bottom() - 1.2,
            base.w - base_h * 0.5,
            1.2,
        ),
        0.6,
        Color::hex(border_hex).alpha(0.28 * alpha),
    );
}

fn draw_rain_drops(f: &mut Frame, r: Rect, heavy: bool, alpha: f32, clip: Rect) {
    let stroke = StrokeStyle::new((r.w * 0.075).clamp(1.2, 3.2))
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    let cols: &[f32] = if heavy {
        &[0.24, 0.42, 0.60, 0.78]
    } else {
        &[0.30, 0.52, 0.74]
    };
    let top = r.y + r.h * 0.69;
    let bot = r.y + r.h * 0.92;
    let slant = r.w * 0.08;
    for (i, &frac) in cols.iter().enumerate() {
        let shift = if i % 2 == 1 { r.h * 0.04 } else { 0. };
        let x0 = r.x + r.w * frac;
        let mut p = Path::new();
        p.move_to(x0, top + shift)
            .line_to(x0 - slant, bot + shift * 0.5);
        f.stroke_path(&p, stroke, Color::hex(0x38bdf8).alpha(0.95 * alpha), clip);
    }
}

fn draw_snow_flakes(f: &mut Frame, r: Rect, heavy: bool, alpha: f32, _clip: Rect) {
    let dot_r = (r.w * 0.068).clamp(1.3, 3.2);
    let pts: &[(f32, f32)] = if heavy {
        &[
            (0.24, 0.75),
            (0.42, 0.85),
            (0.58, 0.74),
            (0.76, 0.84),
            (0.33, 0.92),
            (0.67, 0.92),
        ]
    } else {
        &[(0.30, 0.77), (0.52, 0.87), (0.72, 0.77)]
    };
    for &(fx, fy) in pts {
        let cx = r.x + r.w * fx;
        let cy = r.y + r.h * fy;
        f.rounded(
            Rect::new(cx - dot_r, cy - dot_r, dot_r * 2., dot_r * 2.),
            dot_r,
            Color::hex(0x7dd3fc).alpha(0.95 * alpha),
        );
    }
}

fn draw_lightning(f: &mut Frame, r: Rect, alpha: f32, clip: Rect) {
    let mut bolt = Path::new();
    bolt.move_to(r.x + r.w * 0.54, r.y + r.h * 0.56)
        .line_to(r.x + r.w * 0.39, r.y + r.h * 0.76)
        .line_to(r.x + r.w * 0.51, r.y + r.h * 0.76)
        .line_to(r.x + r.w * 0.43, r.y + r.h * 0.96)
        .line_to(r.x + r.w * 0.65, r.y + r.h * 0.70)
        .line_to(r.x + r.w * 0.52, r.y + r.h * 0.70)
        .close();
    f.fill_path_gradient(
        &bolt,
        FillRule::NonZero,
        GradientShape::Linear(180.),
        &[
            ColorStop::new(Color::hex(0xfef08a).alpha(alpha), 0.),
            ColorStop::new(Color::hex(0xf59e0b).alpha(alpha), 1.),
        ],
        r,
        clip,
    );
}

fn draw_fog_bars(f: &mut Frame, r: Rect, dark_bg: bool, alpha: f32, clip: Rect) {
    let bar_h = (r.h * 0.08).clamp(1.6, 3.6);
    let col = Color::hex(if dark_bg { 0xcbd5e1 } else { 0x94a3b8 }).alpha(0.85 * alpha);
    for (y_frac, x_frac, w_frac) in [(0.70, 0.16, 0.68), (0.83, 0.24, 0.56)] {
        let bar = Rect::new(r.x + r.w * x_frac, r.y + r.h * y_frac, r.w * w_frac, bar_h);
        if bar.right() > clip.x && bar.x < clip.right() {
            f.rounded(bar, bar_h * 0.5, col);
        }
    }
}

pub fn draw(f: &mut Frame, rect: Rect, code: u8, is_day: bool, dark_bg: bool, alpha: f32) {
    if alpha <= 0.005 || rect.w < 4. || rect.h < 4. {
        return;
    }
    let s = rect.w.min(rect.h);
    let r = Rect::new(
        rect.x + (rect.w - s) * 0.5,
        rect.y + (rect.h - s) * 0.5,
        s,
        s,
    );
    let clip = Rect::new(r.x - s * 0.3, r.y - s * 0.3, s * 1.6, s * 1.6);
    let (cloud_top, cloud_bot, cloud_edge) = if dark_bg {
        (0xf8fafc, 0xcbd5e1, 0x64748b)
    } else {
        (0xffffff, 0xdbe5f0, 0x64748b)
    };
    let (back_top, back_bot) = if dark_bg {
        (0xb8c7d9, 0x8ea2ba)
    } else {
        (0xcfdbe8, 0x9eb2c7)
    };

    match wmo_kind(code) {
        WeatherIconKind::Clear => {
            if is_day {
                draw_sun(f, r.x + s * 0.5, r.y + s * 0.5, s * 0.36, alpha, clip);
            } else {
                draw_moon(f, r.x + s * 0.51, r.y + s * 0.51, s * 0.39, alpha, clip);
            }
        }
        WeatherIconKind::MostlyClear | WeatherIconKind::PartlyCloudy => {
            if is_day {
                draw_sun(f, r.x + s * 0.62, r.y + s * 0.36, s * 0.25, alpha, clip);
            } else {
                draw_moon(f, r.x + s * 0.64, r.y + s * 0.35, s * 0.26, alpha, clip);
            }
            let cloud = Rect::new(r.x + s * 0.08, r.y + s * 0.32, s * 0.78, s * 0.50);
            draw_cloud(f, cloud, cloud_top, cloud_bot, cloud_edge, alpha, clip);
        }
        WeatherIconKind::Overcast => {
            let back = Rect::new(r.x + s * 0.24, r.y + s * 0.16, s * 0.68, s * 0.44);
            draw_cloud(f, back, back_top, back_bot, cloud_edge, alpha * 0.95, clip);
            let front = Rect::new(r.x + s * 0.06, r.y + s * 0.34, s * 0.80, s * 0.50);
            draw_cloud(f, front, cloud_top, cloud_bot, cloud_edge, alpha, clip);
        }
        WeatherIconKind::Fog => {
            let cloud = Rect::new(r.x + s * 0.10, r.y + s * 0.16, s * 0.80, s * 0.48);
            draw_cloud(f, cloud, cloud_top, cloud_bot, cloud_edge, alpha, clip);
            draw_fog_bars(f, r, dark_bg, alpha, clip);
        }
        WeatherIconKind::Drizzle | WeatherIconKind::Rain => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.12, s * 0.82, s * 0.50);
            draw_cloud(f, cloud, cloud_top, cloud_bot, cloud_edge, alpha, clip);
            draw_rain_drops(f, r, false, alpha, clip);
        }
        WeatherIconKind::HeavyRain => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.12, s * 0.82, s * 0.50);
            draw_cloud(f, cloud, back_top, back_bot, cloud_edge, alpha, clip);
            draw_rain_drops(f, r, true, alpha, clip);
        }
        WeatherIconKind::FreezingRain => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.12, s * 0.82, s * 0.50);
            draw_cloud(f, cloud, cloud_top, cloud_bot, cloud_edge, alpha, clip);
            draw_rain_drops(f, r, false, alpha, clip);
            draw_snow_flakes(f, r, false, alpha, clip);
        }
        WeatherIconKind::Snow => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.12, s * 0.82, s * 0.50);
            draw_cloud(f, cloud, cloud_top, cloud_bot, cloud_edge, alpha, clip);
            draw_snow_flakes(f, r, false, alpha, clip);
        }
        WeatherIconKind::HeavySnow => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.12, s * 0.82, s * 0.50);
            draw_cloud(f, cloud, back_top, back_bot, cloud_edge, alpha, clip);
            draw_snow_flakes(f, r, true, alpha, clip);
        }
        WeatherIconKind::Thunderstorm => {
            let cloud = Rect::new(r.x + s * 0.09, r.y + s * 0.10, s * 0.82, s * 0.48);
            draw_cloud(f, cloud, 0x94a3b8, 0x64748b, 0x475569, alpha, clip);
            draw_lightning(f, r, alpha, clip);
        }
    }
}
