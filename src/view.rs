use crate::{
    motion::*,
    weather::{WeatherSnapshot, WeatherStatus, format_temp},
    weather_icons,
};
use cpui::{
    App, Color, Context, Font, FontSet, FontSpec, Frame, Offscreen, Rect, Sizing, Theme, Ui,
};

pub const TOP: &str = "晚风穿过长街灯火慢慢亮起来";
pub const NEXT: &str = "沿着星光走向下一个站台";
pub const LINE_MS: u64 = 3250;
const SLOT_MS: f32 = 320.;
const INFO_TICKER_DELAY: f32 = 700.;
const INFO_TICKER_GAP: f32 = 40.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    #[default]
    Lyrics,
    Weather,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayerMode {
    Steady,
    Entering,
    Leaving,
}

struct LyricsLayout {
    size: f32,
    small: f32,
    font: Font,
    tw: f32,
    sw: f32,
    title_w: f32,
    artist_w: f32,
    align: f32,
    right: bool,
    cover: f32,
    inset: f32,
    end: f32,
    line_inset: f32,
    btn_count: usize,
    btn_w: f32,
    strip_full: f32,
    controls: bool,
    art_w: f32,
    line_w: f32,
    info_w: f32,
    info: bool,
    target: f32,
}

impl LyricsLayout {
    fn steady_width(&self, hover_active: bool, max_r_w: f32) -> f32 {
        self.target
            .max(if hover_active { self.line_w } else { 0. })
            .min(max_r_w)
    }
}

#[derive(Default)]
pub struct Lyrics {
    pub cover: Option<Vec<u8>>,
    pub cfg: crate::config::Config,
    pub light: bool,
    pub limit: f32,
    pub visible: f32,
    pub buttons: Option<(f32, usize)>,
    pub fill: bool,
    pub text: String,
    pub sub: String,
    pub title: String,
    pub artist: String,
    pub hover: bool,
    pub paused: bool,
    pub favorite_enabled: bool,
    pub favorite: Option<bool>,
    pub panel: bool,
    pub button: Option<usize>,
    pub elapsed: u64,
    pub duration: u64,
    pub song_position: u64,
    pub song_duration: u64,
    pub progress_rail: Option<Rect>,
    pub progress_hover: Option<f32>,
    // 每个词的起止时间和末尾 UTF-8 偏移，换句时更新。
    pub words: Vec<(u64, u64, usize)>,
    pub slot: Slot,
    pub weather: Option<WeatherSnapshot>,
    pub weather_status: WeatherStatus,
    stops: Vec<f32>,
    motion: Motion,
    pause_since: Option<u64>,
    info_mode: bool,
    info_space: f32,
    info_active: bool,
    info_controls: bool,
    info_start: u64,
    info_pan: f32,
    info_sub_pan: f32,
    info_title: String,
    info_artist: String,
    slot_from: Slot,
    slot_start: u64,
    slot_dir: f32,
    slot_moving: bool,
    slot_from_width: f32,
    slot_from_mask: f32,
    slot_from_pill_w: f32,
    slot_snap_display: bool,
    last_pill_mask: f32,
    last_pill_w: f32,
    weather_hover_mask: f32,
    weather_hover_from: f32,
    weather_hover_start: u64,
    weather_hover_prev: bool,
    weather_hover_moving: bool,
}
impl Lyrics {
    pub fn set(&mut self, text: &str, sub: &str, duration: u64, words: Vec<(u64, u64, usize)>) {
        self.motion.change(&mut self.text, &mut self.sub, text);
        self.elapsed = 0;
        self.text = text.into();
        self.sub = sub.into();
        self.duration = duration;
        self.words = words;
        if self.words.is_empty() && duration > 0 {
            let n = text.chars().count() as u64;
            self.words
                .extend(text.char_indices().enumerate().map(|(i, (b, c))| {
                    (
                        duration * i as u64 / n,
                        duration * (i as u64 + 1) / n,
                        b + c.len_utf8(),
                    )
                }));
        }
        self.stops.clear();
    }
    pub fn demo(&mut self, ms: u64) {
        let lines = [TOP, NEXT, "风吹过海面，把远方的光送到你身旁", "在清晨相遇"];
        let i = (ms / LINE_MS) as usize % lines.len();
        if self.text != lines[i] {
            self.set(lines[i], lines[(i + 1) % lines.len()], LINE_MS, vec![]);
        }
        self.elapsed = ms % LINE_MS;
        let total = LINE_MS * lines.len() as u64;
        self.song_duration = total;
        self.song_position = ms % total;
    }
    pub fn animating(&self) -> bool {
        let lyrics_moving =
            (self.slot == Slot::Lyrics || self.slot_moving) && self.motion.moving();
        lyrics_moving || self.slot_moving || self.weather_hover_moving
    }
    pub fn is_weather(&self) -> bool {
        self.slot == Slot::Weather
    }
    pub fn switch_slot(&mut self, next: Slot, dir: f32) -> bool {
        self.switch_slot_at(next, dir, self.motion.now)
    }
    pub fn switch_slot_at(&mut self, next: Slot, dir: f32, now: u64) -> bool {
        if self.slot == next {
            return false;
        }
        self.motion.now = now;
        let prev_pill = self.last_pill_mask;
        let prev_pill_w = if self.last_pill_w > 1. {
            self.last_pill_w
        } else {
            self.visible
        };
        self.slot_from = self.slot;
        self.slot = next;
        self.slot_start = now;
        self.slot_dir = if dir >= 0. { 1. } else { -1. };
        self.slot_from_width = self.visible;
        self.slot_from_mask = prev_pill;
        self.slot_from_pill_w = prev_pill_w;
        self.slot_moving = true;
        if next == Slot::Weather {
            // 承接离开音乐槽位时的悬停底色，鼠标悬停切换时不闪烁。
            self.weather_hover_mask = prev_pill;
            self.weather_hover_from = prev_pill;
            self.weather_hover_start = now;
            self.weather_hover_prev = self.hover;
            self.weather_hover_moving = (prev_pill - self.hover as u8 as f32).abs() > 0.001;
        } else {
            self.weather_hover_moving = false;
            self.slot_snap_display = true;
        }
        true
    }
    fn weather_content(&self) -> (String, String, String, u8, bool) {
        if let Some(s) = &self.weather {
            (
                format_temp(s.temp),
                s.condition().into(),
                s.display_city().into(),
                s.weather_code,
                s.is_day,
            )
        } else {
            let status = match &self.weather_status {
                WeatherStatus::Loading => "获取天气中…",
                WeatherStatus::LocationDenied => "未开启定位",
                WeatherStatus::NeedCity => "请设置城市",
                WeatherStatus::Error(_) => "天气离线",
                _ => "点击查看天气",
            };
            ("--°".into(), "天气".into(), status.into(), 2, true)
        }
    }
    fn weather_target_width(&self, f: &mut Frame, r: Rect) -> f32 {
        let max_w =
            r.w.min(self.cfg.width as f32 + if self.cfg.show_cover { r.h } else { 0. });
        if self.fill || self.cfg.fixed_width {
            return max_w;
        }
        let (temp, cond, city, _, _) = self.weather_content();
        let icon_s = (r.h - 18.).clamp(20., 28.);
        let temp_size = (r.h * 0.40).clamp(16., 21.);
        let cond_size = (self.cfg.font_size as f32 * 4. / 3.).clamp(12., 15.);
        let city_size = (cond_size - 2.5).clamp(10., 12.5);
        let tw = f.measure(Font::ui(temp_size), &temp);
        let cw = f
            .measure(Font::ui(cond_size), &cond)
            .max(f.measure(Font::ui(city_size), &city));
        let natural = 10. + icon_s + 8. + tw + 10. + cw + 12.;
        (((natural / 8.).ceil() * 8.).max(112.)).min(max_w)
    }
    fn draw_weather_slot(
        &self,
        f: &mut Frame,
        r: Rect,
        width: f32,
        mask_w: f32,
        dy: f32,
        alpha: f32,
        hover_mask: f32,
        colors: (Color, Color),
    ) {
        if alpha <= 0.005 {
            return;
        }
        let dock = self.dock();
        let pill = Rect::new((width - mask_w) * dock, 0., mask_w, r.h);
        if hover_mask * alpha > 0.005 {
            f.rounded(
                Rect::new(
                    pill.x + 2.,
                    4.,
                    (pill.w - 4.).max(0.),
                    (pill.h - 8.).max(0.),
                ),
                6.,
                self.overlay(0x17, 0x14, hover_mask * alpha),
            );
        }
        let (temp, cond, city, code, is_day) = self.weather_content();
        let icon_s = (r.h - 18.).clamp(20., 28.);
        let temp_size = (r.h * 0.40).clamp(16., 21.);
        let cond_size = (self.cfg.font_size as f32 * 4. / 3.).clamp(12., 15.);
        let city_size = (cond_size - 2.5).clamp(10., 12.5);
        let temp_font = Font::ui(temp_size);
        let cond_font = self.main_font(cond_size);
        let city_font = Font::ui(city_size);

        let tw = f.measure(temp_font, &temp);
        let cw = f.measure(cond_font, &cond).max(f.measure(city_font, &city));
        let inner_w = (pill.w - 20.).max(1.);
        let content_w = (icon_s + 7. + tw + 10. + cw).min(inner_w);
        let align = self.align();
        let start_x = pill.x + 10. + (inner_w - content_w).max(0.) * align;

        let clip = Rect::new(pill.x + 4., 0., (pill.w - 8.).max(1.), r.h);
        let icon_rect = Rect::new(start_x, (r.h - icon_s) * 0.5 + dy, icon_s, icon_s);
        f.within(clip, |f| {
            weather_icons::draw(f, icon_rect, code, is_day, !self.light_surface(), alpha);

            let temp_x = icon_rect.right() + 7.;
            let temp_y = r.h * 0.5 + temp_size * 0.36 + dy;
            if self.cfg.shadow {
                Self::text_shadow(
                    f,
                    temp_font,
                    (temp_x, temp_y),
                    &temp,
                    colors.0,
                    0.5 * alpha,
                    clip,
                    1.2,
                );
            }
            f.text(
                temp_font,
                (temp_x, temp_y),
                &temp,
                colors.0.alpha(alpha),
                clip,
            );

            let text_x = temp_x + tw + 10.;
            let text_w = (clip.right() - text_x - 2.).max(1.);
            if text_w > 12. {
                let text_clip = Rect::new(text_x, 0., text_w, r.h);
                let line_h = (cond_size * 1.25).ceil();
                let sub_h = (city_size * 1.25).ceil();
                let total_h = line_h + sub_h + 2.5;
                let top_y = ((r.h - total_h) * 0.5).round() + dy;
                let cond_y = top_y + line_h * 0.5 + cond_size * 0.36;
                let city_y = top_y + line_h + 2.5 + sub_h * 0.5 + city_size * 0.34;
                if self.cfg.shadow {
                    Self::text_shadow(
                        f,
                        cond_font,
                        (text_x, cond_y),
                        &cond,
                        colors.0,
                        0.5 * alpha,
                        text_clip,
                        1.1,
                    );
                    Self::text_shadow(
                        f,
                        city_font,
                        (text_x, city_y),
                        &city,
                        colors.1,
                        0.45 * alpha,
                        text_clip,
                        0.9,
                    );
                }
                Self::label(
                    f,
                    cond_font,
                    &cond,
                    text_clip,
                    0.,
                    cond_y,
                    colors.0.alpha(alpha),
                );
                Self::label(
                    f,
                    city_font,
                    &city,
                    text_clip,
                    0.,
                    city_y,
                    colors.1.alpha(alpha),
                );
            }
        });
    }
    fn lyrics_layout(&self, f: &mut Frame<'_>, r: Rect, hover_active: bool) -> LyricsLayout {
        let size = self.cfg.font_size as f32 * 4. / 3.;
        let small = (size - 16. / 3.).max(28. / 3.);
        let font = self.main_font(size);
        let tw = f.measure(font, &self.text);
        let sw = f.measure(Font::ui(small), &self.sub);
        let align = self.align();
        let right = align == 1.;
        let margin = if align == 0.5 { 28. } else { 16. };
        let cover = if self.cfg.show_cover && r.w >= 160. + r.h {
            r.h
        } else {
            0.
        };
        let max_w = r.w.min(self.cfg.width as f32 + cover);
        let fixed = self.fill || self.cfg.fixed_width;
        let line_w = if fixed {
            max_w
        } else {
            (cover + (((tw.max(sw) + margin) / 8.).ceil() * 8.).max(80.)).min(max_w)
        };
        let info = hover_active || self.info_mode;
        let title_w = f.measure(font, &self.title);
        let artist_w = f.measure(Font::ui(small), &self.artist);
        let label_w = title_w.max(artist_w);
        // 无封面时给文字留出左边距。右边距始终在圆角背景以内。
        let inset = if cover == 0. { 8. } else { 0. };
        let end = 8.;
        // 无底色的左对齐歌词沿用原版起点。悬停信息和浮窗需要给圆角留边。
        let line_inset = if !self.panel && align == 0. {
            0.
        } else {
            inset
        };
        // 除按钮外至少能容下短标题，或两个全角字和省略号。
        let btn_count = if self.favorite_enabled { 4 } else { 3 };
        let btn_w = 26. * btn_count as f32;
        let strip_full = btn_w + 18.;
        let controls = hover_active
            && self.cfg.show_controls
            && !self.title.is_empty()
            && max_w - cover >= strip_full + end + label_w.clamp(24., size * 3.);
        let art_w = if controls { strip_full } else { 0. };
        let info_w = if fixed {
            max_w
        } else {
            let compact = right && (controls || cover > 0.);
            let preferred = label_w + if compact { end } else { margin };
            let label = preferred.clamp(if compact { 32. } else { 80. }, self.cfg.width as f32);
            (label + cover + art_w).min(max_w)
        };
        let target = if info { info_w } else { line_w };
        LyricsLayout {
            size,
            small,
            font,
            tw,
            sw,
            title_w,
            artist_w,
            align,
            right,
            cover,
            inset,
            end,
            line_inset,
            btn_count,
            btn_w,
            strip_full,
            controls,
            art_w,
            line_w,
            info_w,
            info,
            target,
        }
    }
    fn prepare_lyrics_layer(
        &mut self,
        f: &mut Frame<'_>,
        r: Rect,
        mode: LayerMode,
    ) -> (LyricsLayout, Layers) {
        let hover_active = self.hover;
        let layout = self.lyrics_layout(f, r, hover_active);
        let layers = match mode {
            LayerMode::Leaving => {
                if self.motion.display.initialized() {
                    self.motion.display.current
                } else {
                    self.motion.display.snap(
                        self.motion.now,
                        hover_active,
                        layout.info,
                        layout.controls,
                        layout.target,
                    )
                }
            }
            LayerMode::Steady | LayerMode::Entering => {
                if self.slot_snap_display {
                    self.slot_snap_display = false;
                    self.motion.display.snap(
                        self.motion.now,
                        hover_active,
                        layout.info,
                        layout.controls,
                        layout.target,
                    )
                } else {
                    self.motion.display.update(
                        self.motion.now,
                        hover_active,
                        layout.info,
                        layout.controls,
                        layout.target,
                    )
                }
            }
        };
        (layout, layers)
    }
    fn paint_lyrics_layer(
        &mut self,
        f: &mut Frame<'_>,
        r: Rect,
        layout: LyricsLayout,
        layers: Layers,
        forced_width: Option<f32>,
        dy: f32,
        slot_alpha: f32,
        mode: LayerMode,
    ) {
        let (t, age, follow) = self.motion.tick();
        let LyricsLayout {
            size,
            small,
            font,
            tw,
            sw,
            title_w,
            artist_w,
            align,
            right,
            cover,
            inset,
            end,
            line_inset,
            btn_count,
            btn_w,
            strip_full,
            controls,
            art_w,
            line_w,
            info_w,
            info,
            target,
        } = layout;
        let interactive = mode == LayerMode::Steady;
        let hover_active = mode != LayerMode::Leaving && self.hover;
        let hold = self.motion.old.as_ref().map_or(0., |v| v.pose.width);
        let width = forced_width.unwrap_or_else(|| {
            target
                .max(self.motion.display.hold)
                .max(if layers.lyrics > 0. { hold } else { 0. })
                .max(if hover_active { line_w } else { 0. })
                .min(r.w)
        });
        if forced_width.is_none() {
            self.visible = width;
        }
        let dock = self.dock();
        let mask_w = layers.width.min(width);
        let mask = Rect::new((width - mask_w) * dock, 0., mask_w, r.h);
        // 原版透明任务栏只在悬停时着色。浮动窗底色是独立的一层。
        if forced_width.is_none() && self.panel {
            f.rounded(
                Rect::new(1., 1., width - 2., r.h - 2.),
                8.,
                Color::hex(0x222226).alpha(179. / 255.),
            );
        }
        if mode == LayerMode::Steady {
            self.last_pill_mask = layers.mask;
            self.last_pill_w = mask_w;
            if layers.mask * slot_alpha > 0. {
                f.rounded(
                    Rect::new(mask.x + 2., 4., mask.w - 4., mask.h - 8.),
                    6.,
                    self.overlay(0x17, 0x14, layers.mask * slot_alpha),
                );
            }
        }
        // 右对齐时把封面固定在文字这一端，短句也不与封面分离。
        // 展开方向随之反转，播放按钮的排列与点击顺序不变。
        let edge = if right {
            mask.x + mask.w - cover
        } else {
            mask.x + cover
        };
        let outer_clip = Rect::new(0., 0., width, r.h);
        if cover > 0. && slot_alpha > 0.005 {
            let x = if right { edge } else { mask.x };
            if dy.abs() < 0.01 && slot_alpha >= 0.999 {
                self.cover_zone(f, Rect::new(x, 0., cover, r.h));
            } else {
                f.within(outer_clip, |f| {
                    let side = (r.h - 12.).max(1.);
                    let rect = Rect::new(x + 6., 6. + dy, side, side);
                    if let Some(pixels) = &self.cover {
                        f.within_rounded(rect, 4., (0, 0), (0, 0, i32::MAX, i32::MAX), |f| {
                            f.pixels_scaled(
                                rect,
                                crate::art::SIZE,
                                crate::art::SIZE,
                                pixels,
                                outer_clip,
                            )
                        });
                    } else {
                        f.rounded(rect, 4., self.overlay(0x2e, 0x24, slot_alpha));
                        let icon_f = Font::mono(13.);
                        let ix = rect.x + (side - f.measure(icon_f, "\u{e189}")) * 0.5 + 1.;
                        f.text(
                            icon_f,
                            (ix, r.h * 0.5 + 7. + dy),
                            "\u{e189}",
                            self.overlay(0x99, 0x99, slot_alpha),
                            outer_clip,
                        );
                    }
                });
            }
        }
        let reveal = strip_full * layers.slide;
        let gap = if cover == 0. { 6. } else { 0. };
        let buttons_x = if right {
            edge - gap - btn_w
        } else {
            edge + gap
        };
        let text_shift = reveal + inset * (1. - layers.slide);
        self.buttons =
            (interactive && controls && reveal >= btn_w).then_some((buttons_x, btn_count));
        let colors = self.colors();
        let line_h = (size * 1.3).ceil();
        let sub_h = (small * 1.3).ceil();
        let block_h = |single: bool| line_h + if single { 0. } else { sub_h + 3. };
        let baseline = |single: bool| {
            ((r.h - block_h(single)) * 0.5).round() + line_h * 0.5 + size * 0.39 + dy
        };
        let secondary_y =
            ((r.h - block_h(false)) * 0.5).round() + line_h + 3. + sub_h * 0.5 + small * 0.29 + dy;
        self.motion.scrolling = false;
        // 宽度只在进场时确定。动画期间整体平移，不让字形随遮罩重排。
        if mode != LayerMode::Leaving {
            if info {
                self.info_space =
                    (info_w - cover - art_w - end - if controls { 0. } else { inset }).max(1.)
            }
        } else if self.info_space <= 0. && layers.info > 0. {
            let had_controls = layers.slide > 0.5;
            let frozen_art_w = if had_controls { strip_full } else { 0. };
            self.info_space = (layers.width
                - cover
                - frozen_art_w
                - end
                - if had_controls { 0. } else { inset })
            .max(1.);
        }
        if hover_active && slot_alpha > 0.005 {
            if !self.info_active
                || self.info_controls != controls
                || self.info_title != self.title
                || self.info_artist != self.artist
            {
                self.info_start = self.motion.now;
                self.info_pan = 0.;
                self.info_sub_pan = 0.;
                self.info_title.clone_from(&self.title);
                self.info_artist.clone_from(&self.artist);
            }
            self.info_active = true;
            self.info_controls = controls;
            let title_over = title_w > self.info_space;
            let artist_over = !self.artist.is_empty() && artist_w > self.info_space;
            let info_age =
                (self.motion.now.saturating_sub(self.info_start) as f32 - INFO_TICKER_DELAY)
                    .max(0.);
            self.info_pan = if title_over {
                ticker(info_age, title_w, INFO_TICKER_GAP)
            } else {
                0.
            };
            self.info_sub_pan = if artist_over {
                ticker(info_age, artist_w, INFO_TICKER_GAP)
            } else {
                0.
            };
            self.motion.scrolling |= title_over || artist_over;
        } else {
            self.info_active = false;
        }
        if layers.info * slot_alpha > 0. {
            let slot_x = if right {
                edge - text_shift - self.info_space
            } else {
                edge + text_shift
            };
            let slot = Rect::new(slot_x, 0., self.info_space, r.h);
            let scroll_info = if mode == LayerMode::Leaving {
                layers.mask > 0.01 || !self.info_mode
            } else {
                hover_active || !self.info_mode
            };
            f.within(outer_clip, |f| {
                if scroll_info {
                    Self::scroll_label(
                        f,
                        font,
                        &self.title,
                        slot,
                        align,
                        baseline(self.artist.is_empty()),
                        colors.0.alpha(layers.info * slot_alpha),
                        self.info_pan,
                        INFO_TICKER_GAP,
                    );
                    if !self.artist.is_empty() {
                        Self::scroll_label(
                            f,
                            Font::ui(small),
                            &self.artist,
                            slot,
                            align,
                            secondary_y,
                            colors.1.alpha(layers.info * slot_alpha),
                            self.info_sub_pan,
                            INFO_TICKER_GAP,
                        );
                    }
                } else {
                    Self::label(
                        f,
                        font,
                        &self.title,
                        slot,
                        align,
                        baseline(self.artist.is_empty()),
                        colors.0.alpha(layers.info * slot_alpha),
                    );
                    if !self.artist.is_empty() {
                        Self::label(
                            f,
                            Font::ui(small),
                            &self.artist,
                            slot,
                            align,
                            secondary_y,
                            colors.1.alpha(layers.info * slot_alpha),
                        );
                    }
                }
            });
        }
        if reveal * slot_alpha > 0.005 {
            let strip_x = if right {
                buttons_x + btn_w - reveal
            } else {
                buttons_x
            };
            let clip_x0 = strip_x.max(outer_clip.x);
            let clip_x1 = (strip_x + reveal).min(outer_clip.right());
            if clip_x1 > clip_x0 {
                let strip = Rect::new(clip_x0, 0., clip_x1 - clip_x0, r.h);
                f.within(strip, |f| {
                    self.controls(
                        f,
                        r,
                        strip,
                        buttons_x,
                        dy,
                        layers.slide * slot_alpha,
                        interactive,
                    )
                });
            }
        }
        if layers.lyrics <= 0. || slot_alpha <= 0.005 {
            self.motion.pose = Pose::default();
            self.progress_bar(f, r, mask, outer_clip, colors, dy, slot_alpha, interactive);
            return;
        }
        let sung = self.sung(f, font);
        let area = (line_w - cover - line_inset - end).max(1.);
        let overflow = |w: f32| if w > area { w - area + 4. } else { 0. };
        let (long, sub_long) = (overflow(tw), overflow(sw));
        let timed = !self.words.is_empty();
        let pan = if timed {
            (sung - (area - 4.) * 0.35).clamp(0., long)
        } else {
            marquee(age, long)
        };
        let sub_pan = if timed {
            if long > 0. {
                sub_long * pan / long
            } else {
                sub_long * sung / tw.max(1.)
            }
        } else {
            marquee(age, sub_long)
        };
        let m = &mut self.motion;
        if timed {
            m.pan = mix(m.pan, pan, follow).min(long);
            m.sub_pan = mix(m.sub_pan, sub_pan, follow).min(sub_long);
            m.scrolling |= (m.pan - pan).abs() > 0.05 || (m.sub_pan - sub_pan).abs() > 0.05;
        } else {
            m.pan = pan;
            m.sub_pan = sub_pan;
            m.scrolling |= long > 0. || sub_long > 0.;
        }
        let base = if right { end } else { cover + line_inset };
        let mut p = Pose {
            width: line_w,
            size,
            timed,
            sung,
            opacity: 1.,
            secondary: 1.,
            base: if timed { 0.55 } else { 1. },
            x: base + align * (area - tw).max(0.) - m.pan,
            sx: base + align * (area - sw).max(0.) - m.sub_pan,
            y: baseline(self.sub.is_empty()),
            sy: secondary_y - 1.,
        };
        let place = |mut pose: Pose| {
            let dx = if layers.info > 0. || layers.slide > 0. {
                if right {
                    mask.x + mask.w - pose.width - reveal
                } else {
                    mask.x + reveal
                }
            } else {
                (width - pose.width) * dock
            };
            pose.x += dx;
            pose.sx += dx;
            pose
        };
        let clip_h = block_h(self.sub.is_empty())
            .max(
                self.motion
                    .old
                    .as_ref()
                    .map_or(0., |o| block_h(o.sub.is_empty())),
            )
            .min(r.h);
        let shift = reveal + line_inset * (1. - layers.slide);
        let (clip_start, clip_end) = if right {
            (end, edge - shift)
        } else {
            (edge + shift, width - end)
        };
        let clip = if dy.abs() < 0.01 {
            Rect::new(
                clip_start,
                ((r.h - clip_h) * 0.5).round(),
                (clip_end - clip_start).max(1.),
                clip_h,
            )
        } else {
            Rect::new(clip_start, 0., (clip_end - clip_start).max(1.), r.h)
        };
        if let Some(old) = &self.motion.old {
            let q = sine(t);
            let mut prev = old.pose;
            let incoming = 1. - (1. - q) * (1. - q);
            let leaving = 1. - q * q;
            // 下行预告就是下一句时，连续调整共享文字的基线、字号与亮度。
            // 旧行的横向偏移和逐字高亮保持在最后渲染的位置。
            if old.sub == self.text && !old.sub.is_empty() {
                let pitch = line_h + 3. + prev.sy - (secondary_y - 1.);
                let shared_y = prev.sy;
                prev.y -= pitch * q;
                prev.secondary = 0.;
                p.x = mix(prev.sx + (p.width - prev.width) * dock, p.x, q);
                p.y = mix(shared_y, p.y, q) + q * (1. - q) * 3.;
                p.sy += pitch * (1. - q);
                p.size = mix(small, size, q);
                p.sung *= p.size / size;
                // 共享句先由新字覆盖，再撤旧字，沿用原版的两个独立淡变区间。
                let from = Pose {
                    base: 1.,
                    timed: false,
                    opacity: old.pose.secondary * (1. - window(t, 0.2, 0.45)),
                    ..p
                };
                self.draw_line(
                    f,
                    clip,
                    &self.text,
                    "",
                    place(from),
                    (colors.1, colors.1),
                    layers.lyrics * slot_alpha,
                );
                p.opacity = window(t, 0., 0.35);
            } else {
                let height = |sub: &str| block_h(sub.is_empty());
                let dist = (height(&old.sub) + height(&self.sub)) * 0.5 + 6.;
                let offset = prev.y - (baseline(old.sub.is_empty()) - dy);
                let travel = (dist + offset).max(0.);
                prev.y = prev.y - travel * q + dy;
                prev.sy = prev.sy - travel * q + dy;
                prev.secondary *= leaving;
                p.y += travel * (1. - q);
                p.sy += travel * (1. - q);
                p.opacity = incoming;
            }
            p.secondary = incoming;
            prev.opacity *= leaving;
            self.draw_line(
                f,
                clip,
                &old.text,
                &old.sub,
                place(prev),
                colors,
                layers.lyrics * slot_alpha,
            );
        }
        if dy.abs() < 0.01 {
            self.motion.pose = p;
        }
        self.draw_line(
            f,
            clip,
            &self.text,
            &self.sub,
            place(p),
            colors,
            layers.lyrics * slot_alpha,
        );
        self.progress_bar(f, r, mask, outer_clip, colors, dy, slot_alpha, interactive);
    }
    fn align(&self) -> f32 {
        if self.cfg.text_align == "right" {
            1.
        } else if self.cfg.text_align == "center" {
            0.5
        } else {
            0.
        }
    }
    fn dock(&self) -> f32 {
        let name = if self.fill {
            &self.cfg.auto_align
        } else if self.panel {
            if self.cfg.float_x.is_none()
                || (self.cfg.text_align == "center" && self.cfg.float_cx.is_some())
            {
                return 0.5;
            }
            return 0.;
        } else if self.cfg.position == "custom" {
            if self.cfg.x_offset.is_none() && self.cfg.x_center.is_none() {
                return 1.;
            }
            if self.cfg.x_offset.is_none()
                || (self.cfg.text_align == "center" && self.cfg.x_center.is_some())
            {
                return 0.5;
            }
            return 0.;
        } else {
            &self.cfg.position
        };
        match name.as_str() {
            "right" | "tray_left" => 1.,
            "center" => 0.5,
            _ => 0.,
        }
    }
    fn light_surface(&self) -> bool {
        self.light && !self.panel
    }
    fn colors(&self) -> (Color, Color) {
        let pick = |code: &str, base, day| {
            Color::hex(if self.cfg.text_color_mode == "custom" {
                u32::from_str_radix(code.trim_start_matches('#'), 16).unwrap_or(base) & 0xffffff
            } else if self.light_surface() {
                day
            } else {
                base
            })
        };
        (
            pick(&self.cfg.text_color, 0xffffff, 0x1a1a1a),
            pick(&self.cfg.trans_color, 0xc8c8c8, 0x5a5a5a),
        )
    }
    fn overlay(&self, dark: u8, light: u8, opacity: f32) -> Color {
        let (rgb, a) = if self.light_surface() {
            (0, light)
        } else {
            (0xffffff, dark)
        };
        Color::hex(rgb).alpha(a as f32 / 255. * opacity)
    }
    fn controls(
        &self,
        f: &mut Frame,
        r: Rect,
        clip: Rect,
        x: f32,
        dy: f32,
        amount: f32,
        interactive: bool,
    ) {
        let color = Color::hex(if self.light_surface() {
            0x1a1a1a
        } else {
            0xffffff
        })
        .alpha(amount);
        let liked = self.favorite == Some(true);
        let heart = Color::hex(if self.light_surface() {
            0xe83a4f
        } else {
            0xf55666
        })
        .alpha(amount);
        // MDL2 的图标占一个方格，基线取整时保持上下对称。
        let size = (14.67 * f.scale() * 0.5).round() * 2. / f.scale();
        let font = Font::mono(size);
        let cy = r.h * 0.5 + dy;
        let play = if self.paused {
            ("\u{e768}", 0.67, color)
        } else {
            ("\u{e769}", 0., color)
        };
        let mut items: Vec<(&str, f32, Color)> = Vec::with_capacity(4);
        if self.favorite_enabled {
            items.push(if liked {
                ("\u{eb52}", 0., heart)
            } else {
                ("\u{eb51}", 0., color)
            });
        }
        // 按三角形与竖线的笔画重心微调，暂停图标自身对称。
        items.push(("\u{e892}", -0.5, color));
        items.push(play);
        items.push(("\u{e893}", 0.5, color));
        for (i, (glyph, optical, ink)) in items.into_iter().enumerate() {
            let cx = x + 26. * (i as f32 + 0.5);
            if interactive && self.button == Some(i) {
                let side = (r.h - 8.).clamp(0., 24.);
                f.rounded(
                    Rect::new(cx - side * 0.5, cy - side * 0.5, side, side),
                    5.,
                    self.overlay(0x22, 0x18, amount),
                )
            }
            let gx = cx - f.measure(font, glyph) * 0.5 + optical;
            f.text(font, (gx, cy + size * 0.5), glyph, ink, clip);
        }
    }
    fn cover_zone(&self, f: &mut Frame, mask: Rect) {
        let side = (mask.h - 12.).max(1.);
        let rect = Rect::new(mask.x + 6., 6., side, side);
        if let Some(pixels) = &self.cover {
            f.within_rounded(rect, 4., (0, 0), (0, 0, i32::MAX, i32::MAX), |f| {
                f.pixels_scaled(rect, crate::art::SIZE, crate::art::SIZE, pixels, rect)
            });
        } else {
            f.rounded(rect, 4., self.overlay(0x2e, 0x24, 1.));
            let font = Font::mono(13.);
            let x = rect.x + (side - f.measure(font, "\u{e189}")) * 0.5 + 1.;
            f.text(
                font,
                (x, mask.h * 0.5 + 7.),
                "\u{e189}",
                self.overlay(0x99, 0x99, 1.),
                rect,
            );
        }
    }
    fn scroll_label(
        f: &mut Frame,
        font: Font,
        s: &str,
        clip: Rect,
        align: f32,
        y: f32,
        color: Color,
        pan: f32,
        gap: f32,
    ) {
        let w = f.measure(font, s);
        if w <= clip.w {
            f.text(font, (clip.x + (clip.w - w) * align, y), s, color, clip);
            return;
        }
        let span = w + gap;
        let offset = pan.rem_euclid(span);
        let x1 = clip.x - offset;
        if x1 + w > clip.x {
            f.text(font, (x1, y), s, color, clip);
        }
        let x2 = x1 + span;
        if x2 < clip.right() {
            f.text(font, (x2, y), s, color, clip);
        }
    }
    fn label(f: &mut Frame, font: Font, s: &str, clip: Rect, align: f32, y: f32, color: Color) {
        let w = f.measure(font, s);
        if w <= clip.w {
            f.text(font, (clip.x + (clip.w - w) * align, y), s, color, clip);
        } else {
            // 截断歌名或歌手时保留完整字符；与原版 TextTrimming 一致。
            let dots = f.measure(font, "…");
            let limit = clip.w - dots;
            let mut end = 0;
            for (i, c) in s.char_indices() {
                let n = i + c.len_utf8();
                if f.measure(font, &s[..n]) > limit {
                    break;
                }
                end = n;
            }
            let part = &s[..end];
            let width = f.measure(font, part);
            let x = clip.x + (limit - width).max(0.) * align;
            f.text(font, (x, y), part, color, clip);
            f.text(font, (x + width, y), "…", color, clip);
        }
    }
    pub fn sync_pause(&mut self, now: u64) -> bool {
        let before = self.info_mode;
        if self.paused && !self.title.is_empty() {
            self.info_mode = now.saturating_sub(*self.pause_since.get_or_insert(now)) > 5000;
        } else {
            self.pause_since = None;
            self.info_mode = false;
        }
        before != self.info_mode
    }
    fn main_font(&self, size: f32) -> Font {
        if self.cfg.font_bold {
            Font::ui(size).bold()
        } else {
            Font::ui(size)
        }
    }
    // 用对称的软阴影保持文字中心不偏移。深字用白影，浅字用黑影。
    fn text_shadow(
        f: &mut Frame,
        font: Font,
        at: (f32, f32),
        text: &str,
        ink: Color,
        alpha: f32,
        clip: Rect,
        spread: f32,
    ) {
        let luma = 0.299 * ink.r + 0.587 * ink.g + 0.114 * ink.b;
        let color = Color::hex(if luma >= 0.5 { 0 } else { 0xffffff }).alpha(alpha / 8.);
        for (dx, dy) in [
            (-1., 0.),
            (1., 0.),
            (0., -1.),
            (0., 1.),
            (-0.7, -0.7),
            (-0.7, 0.7),
            (0.7, -0.7),
            (0.7, 0.7),
        ] {
            f.text(
                font,
                (at.0 + dx * spread, at.1 + dy * spread),
                text,
                color,
                clip,
            );
        }
    }
    fn draw_line(
        &self,
        f: &mut Frame,
        clip: Rect,
        text: &str,
        sub: &str,
        p: Pose,
        colors: (Color, Color),
        alpha: f32,
    ) {
        let (white, second) = colors;
        let opacity = p.opacity * alpha;
        if opacity > 0.001 {
            let font = self.main_font(p.size);
            if self.cfg.shadow {
                let (spread, a) = if self.cfg.font_bold {
                    (1., 0.45)
                } else {
                    (1.6, 0.60)
                };
                Self::text_shadow(
                    f,
                    font,
                    (p.x, p.y),
                    text,
                    white,
                    a * opacity * p.base,
                    clip,
                    spread,
                );
            }
            f.text(font, (p.x, p.y), text, white.alpha(opacity * p.base), clip);
            if p.timed && p.sung > 0. {
                let hi = Rect::new(
                    clip.x,
                    clip.y,
                    (p.x + p.sung - clip.x).clamp(0., clip.w),
                    clip.h,
                );
                f.text(font, (p.x, p.y), text, white.alpha(opacity), hi);
            }
        }
        if !sub.is_empty() && p.secondary * alpha > 0.001 {
            let small = Font::ui((self.cfg.font_size as f32 * 4. / 3. - 16. / 3.).max(28. / 3.));
            if self.cfg.shadow {
                Self::text_shadow(
                    f,
                    small,
                    (p.sx, p.sy),
                    sub,
                    second,
                    0.5 * p.secondary * alpha,
                    clip,
                    1.,
                )
            }
            f.text(
                small,
                (p.sx, p.sy),
                sub,
                second.alpha(p.secondary * alpha),
                clip,
            );
        }
    }
    fn parse_color(code: &str, fallback_rgb: u32, fallback_alpha: f32) -> Color {
        let hex = code.trim().trim_start_matches('#');
        match hex.len() {
            6 => u32::from_str_radix(hex, 16)
                .map(|v| Color::hex(v & 0xffffff).alpha(fallback_alpha))
                .unwrap_or_else(|_| Color::hex(fallback_rgb).alpha(fallback_alpha)),
            8 => u32::from_str_radix(hex, 16)
                .map(|v| Color::hex((v >> 8) & 0xffffff).alpha((v & 0xff) as f32 / 255.))
                .unwrap_or_else(|_| Color::hex(fallback_rgb).alpha(fallback_alpha)),
            _ => Color::hex(fallback_rgb).alpha(fallback_alpha),
        }
    }
    fn progress_colors(&self, colors: (Color, Color), hovered: bool) -> (Color, Color, Color) {
        if self.cfg.progress_color_mode == "custom" {
            let track = Self::parse_color(&self.cfg.progress_track_color, 0x8a8a8a, 1.);
            let base_fill = Self::parse_color(&self.cfg.progress_color, 0x0067c0, 1.);
            let fill = if !hovered && self.paused {
                Color {
                    a: base_fill.a * 0.6,
                    ..base_fill
                }
            } else {
                base_fill
            };
            let preview = Color {
                a: (base_fill.a * 0.35).clamp(0.15, 0.5),
                ..base_fill
            };
            (track, fill, preview)
        } else {
            let track_alpha = (self.cfg.progress_track_opacity.clamp(10, 100) as f32) / 100.;
            let track_rgb = if self.light_surface() {
                0x000000
            } else {
                0xffffff
            };
            let track = Color::hex(track_rgb).alpha(track_alpha);
            let fill_alpha = if hovered {
                0.96
            } else if self.paused {
                0.55
            } else {
                0.88
            };
            (track, colors.0.alpha(fill_alpha), colors.0.alpha(0.32))
        }
    }
    fn progress_bar(
        &mut self,
        f: &mut Frame,
        r: Rect,
        mask: Rect,
        outer_clip: Rect,
        colors: (Color, Color),
        dy: f32,
        alpha: f32,
        interactive: bool,
    ) {
        self.progress_rail = None;
        if alpha <= 0.005
            || !self.cfg.show_progress
            || self.song_duration == 0
            || mask.w < 48.
            || r.h < 24.
        {
            return;
        }
        let pad = if self.panel { 8. } else { 6. };
        let bar_w = (mask.w - pad * 2.).max(0.);
        if bar_w < 24. {
            return;
        }
        let hovered = interactive && self.progress_hover.is_some();
        let bar_h = if hovered { 3. } else { 2. };
        let bar_x = mask.x + pad;
        let bar_y = (if self.panel {
            r.h - bar_h - 2.
        } else {
            r.h - bar_h - 1.5
        }) + dy;
        let radius = bar_h * 0.5;
        let track = Rect::new(bar_x, bar_y, bar_w, bar_h);
        if interactive {
            self.progress_rail = Some(track);
        }
        let scale_a = |c: Color| Color {
            a: c.a * alpha,
            ..c
        };
        let (track_color, fill_color, preview_color) = self.progress_colors(colors, hovered);
        let (track_color, fill_color, preview_color) = (
            scale_a(track_color),
            scale_a(fill_color),
            scale_a(preview_color),
        );
        let draw = |f: &mut Frame| {
            // 轨道底色：明暗任务栏自适应或按用户配置显示。
            f.rounded(track, radius, track_color);
            if interactive && let Some(hr) = self.progress_hover {
                let hw = (bar_w * hr.clamp(0., 1.)).clamp(0., bar_w);
                if hw >= 0.5 {
                    f.rounded(
                        Rect::new(bar_x, bar_y, hw, bar_h),
                        radius.min(hw * 0.5),
                        preview_color,
                    );
                }
            }
            let ratio = (self.song_position as f32 / self.song_duration as f32).clamp(0., 1.);
            let fill_w = (bar_w * ratio).clamp(0., bar_w);
            if fill_w >= 0.5 {
                f.rounded(
                    Rect::new(bar_x, bar_y, fill_w, bar_h),
                    radius.min(fill_w * 0.5),
                    fill_color,
                );
            }
            if interactive && let Some(hr) = self.progress_hover {
                let dot = bar_h + 2.;
                let cx = bar_x + bar_w * hr.clamp(0., 1.);
                f.rounded(
                    Rect::new(
                        (cx - dot * 0.5).clamp(bar_x, bar_x + bar_w - dot),
                        bar_y + (bar_h - dot) * 0.5,
                        dot,
                        dot,
                    ),
                    dot * 0.5,
                    fill_color,
                );
            }
        };
        if dy.abs() < 0.01 && interactive {
            draw(f);
        } else {
            f.within(outer_clip, draw);
        }
    }
    fn sung(&mut self, f: &mut Frame, font: Font) -> f32 {
        if self.stops.is_empty() {
            for &(_, _, end) in &self.words {
                self.stops.push(f.measure(font, &self.text[..end]));
            }
        }
        let mut sung = 0.;
        for (&(start, end, _), &x) in self.words.iter().zip(&self.stops) {
            if self.elapsed <= start {
                break;
            }
            if self.elapsed >= end {
                sung = x;
                continue;
            }
            sung = mix(
                sung,
                x,
                (self.elapsed - start) as f32 / (end - start) as f32,
            );
            break;
        }
        sung
    }
}
impl App for Lyrics {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.custom_area(0, Sizing::FILL, Sizing::FILL);
    }
    fn paint(&mut self, _: u32, f: &mut Frame<'_>, mut r: Rect) {
        if self.limit > 0. {
            r.w = r.w.min(self.limit)
        }
        // 天气槽位悬停底色平滑淡入淡出；切回音乐槽位后停止后台空转。
        if self.slot == Slot::Weather {
            let weather_hover_goal = self.hover as u8 as f32;
            if self.weather_hover_prev != self.hover {
                self.weather_hover_prev = self.hover;
                self.weather_hover_from = self.weather_hover_mask;
                self.weather_hover_start = self.motion.now;
                self.weather_hover_moving = true;
            }
            if self.weather_hover_moving {
                let wt = ((self.motion.now.saturating_sub(self.weather_hover_start)) as f32 / 180.)
                    .clamp(0., 1.);
                if wt >= 1. {
                    self.weather_hover_mask = weather_hover_goal;
                    self.weather_hover_moving = false;
                } else {
                    self.weather_hover_mask =
                        mix(self.weather_hover_from, weather_hover_goal, sine(wt));
                }
            } else {
                self.weather_hover_mask = weather_hover_goal;
            }
        } else {
            self.weather_hover_moving = false;
        }

        if !self.slot_moving && self.slot == Slot::Lyrics {
            let (layout, layers) = self.prepare_lyrics_layer(f, r, LayerMode::Steady);
            self.paint_lyrics_layer(f, r, layout, layers, None, 0., 1., LayerMode::Steady);
            return;
        }

        let colors = self.colors();
        let weather_w = self.weather_target_width(f, r);

        if !self.slot_moving && self.slot == Slot::Weather {
            self.buttons = None;
            self.progress_rail = None;
            self.visible = weather_w;
            self.last_pill_mask = self.weather_hover_mask;
            self.last_pill_w = weather_w;
            if self.panel {
                f.rounded(
                    Rect::new(1., 1., weather_w - 2., r.h - 2.),
                    8.,
                    Color::hex(0x222226).alpha(179. / 255.),
                );
            }
            self.draw_weather_slot(
                f,
                r,
                weather_w,
                weather_w,
                0.,
                1.,
                self.weather_hover_mask,
                colors,
            );
            return;
        }

        // 歌词 <-> 天气 纵向滚动切换动画。
        let age = self.motion.now.saturating_sub(self.slot_start) as f32;
        let t = (age / SLOT_MS).clamp(0., 1.);
        if t >= 1. {
            self.slot_moving = false;
            if self.slot == Slot::Lyrics {
                let (layout, layers) = self.prepare_lyrics_layer(f, r, LayerMode::Steady);
                self.paint_lyrics_layer(f, r, layout, layers, None, 0., 1., LayerMode::Steady);
            } else {
                self.buttons = None;
                self.progress_rail = None;
                self.visible = weather_w;
                self.last_pill_mask = self.weather_hover_mask;
                self.last_pill_w = weather_w;
                if self.panel {
                    f.rounded(
                        Rect::new(1., 1., weather_w - 2., r.h - 2.),
                        8.,
                        Color::hex(0x222226).alpha(179. / 255.),
                    );
                }
                self.draw_weather_slot(
                    f,
                    r,
                    weather_w,
                    weather_w,
                    0.,
                    1.,
                    self.weather_hover_mask,
                    colors,
                );
            }
            return;
        }
        let q = sine(t);
        let travel = r.h * 0.78;
        let out_dy = -self.slot_dir * travel * q;
        let in_dy = self.slot_dir * travel * (1. - q);
        let out_alpha = (1. - q * q).clamp(0., 1.);
        let in_alpha = (1. - (1. - q) * (1. - q)).clamp(0., 1.);

        let lyrics_mode = if self.slot == Slot::Weather {
            LayerMode::Leaving
        } else {
            LayerMode::Entering
        };
        let (layout, layers) = self.prepare_lyrics_layer(f, r, lyrics_mode);
        let (to_w, to_pill_w, pill_mask) = if self.slot == Slot::Weather {
            (weather_w, weather_w, self.weather_hover_mask)
        } else {
            let steady_w = layout.steady_width(self.hover, r.w);
            (
                steady_w,
                layers.width.min(steady_w),
                mix(self.slot_from_mask, layers.mask, q),
            )
        };
        let from_w = if self.slot_from_width > 1. {
            self.slot_from_width
        } else {
            to_w
        };
        let from_pill_w = if self.slot_from_pill_w > 1. {
            self.slot_from_pill_w
        } else {
            from_w
        };
        let width = mix(from_w, to_w, q).min(r.w).max(1.);
        let pill_w = mix(from_pill_w, to_pill_w, q).min(width).max(0.);
        self.visible = width;
        self.buttons = None;
        self.progress_rail = None;
        self.last_pill_mask = pill_mask;
        self.last_pill_w = pill_w;
        if self.panel {
            f.rounded(
                Rect::new(1., 1., width - 2., r.h - 2.),
                8.,
                Color::hex(0x222226).alpha(179. / 255.),
            );
        }
        if pill_mask > 0.005 && pill_w > 4. {
            let pill_x = (width - pill_w) * self.dock();
            f.rounded(
                Rect::new(
                    pill_x + 2.,
                    4.,
                    (pill_w - 4.).max(0.),
                    (r.h - 8.).max(0.),
                ),
                6.,
                self.overlay(0x17, 0x14, pill_mask),
            );
        }
        if self.slot == Slot::Weather {
            self.paint_lyrics_layer(
                f,
                r,
                layout,
                layers,
                Some(width),
                out_dy,
                out_alpha,
                LayerMode::Leaving,
            );
            self.draw_weather_slot(
                f,
                r,
                width,
                weather_w.min(width),
                in_dy,
                in_alpha,
                0.,
                colors,
            );
        } else {
            self.draw_weather_slot(
                f,
                r,
                width,
                weather_w.min(width),
                out_dy,
                out_alpha,
                0.,
                colors,
            );
            self.paint_lyrics_layer(
                f,
                r,
                layout,
                layers,
                Some(width),
                in_dy,
                in_alpha,
                LayerMode::Entering,
            );
        }
    }
}

pub struct Surface {
    pub app: Lyrics,
    context: Context,
    clock: std::time::Instant,
    target: Offscreen,
}
impl Surface {
    pub fn new(w: u32, h: u32, scale: f32) -> Self {
        let mut cfg = crate::config::Config::default();
        cfg.fixed_width = true;
        cfg.shadow = false;
        cfg.show_cover = false;
        Self::configured(w, h, scale, cfg)
    }
    pub fn configured(w: u32, h: u32, scale: f32, cfg: crate::config::Config) -> Self {
        let mut fonts = FontSet::default();
        fonts.mono = vec![FontSpec::Name("Segoe MDL2 Assets".into())];
        fonts.ui = vec![
            FontSpec::Name(cfg.font_family.clone()),
            FontSpec::Name("Microsoft YaHei UI".into()),
        ];
        let target = Offscreen::with_fonts(w as f32 / scale, h as f32 / scale, scale, &fonts)
            .unwrap()
            .transparent(true);
        Self {
            app: Lyrics {
                cfg,
                ..Lyrics::default()
            },
            clock: std::time::Instant::now(),
            context: Context::new(Theme::dark()),
            target,
        }
    }
    pub fn clock(&self) -> std::time::Instant {
        self.clock
    }
    pub fn sync_clock(&mut self) {
        self.app.motion.now = self.clock.elapsed().as_millis() as u64;
    }
    pub fn pixels(&self) -> &[u32] {
        &self.target.snapshot().pixels
    }
    pub fn draw(&mut self) -> &[u32] {
        self.draw_at(self.clock.elapsed().as_millis() as u64)
    }
    pub fn draw_at(&mut self, ms: u64) -> &[u32] {
        self.app.motion.now = ms;
        self.context.frame(&mut self.target, &mut self.app);
        &self.target.snapshot().pixels
    }
}
