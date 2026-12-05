//! Cyber-glass game UI screens & HUD built with `motor_gpu::UiList`.
//! Every button outputs a clickable `HitRegion` so mouse, touch, and keyboard navigation all work.

use glam::{Vec3, Vec4};
use motor_core::FrameView;
use motor_gpu::{Align, UiList, UiRect, UiTextureId};

use crate::ai::Difficulty;
use crate::fighter::{Fighter, FighterSpec};
use crate::stage::{StageGeometry, StageKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    Select,
    Intro,
    Fight,
    Pause,
    Victory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MatchMode {
    #[default]
    VsCpu,
    Local2P,
    Training,
}

impl MatchMode {
    pub fn next(self) -> Self {
        match self {
            MatchMode::VsCpu => MatchMode::Local2P,
            MatchMode::Local2P => MatchMode::Training,
            MatchMode::Training => MatchMode::VsCpu,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    PlayVsCpu,
    Play2P,
    OpenSelect,
    ToggleControls,
    ToggleDifficulty,
    CycleMode,
    CycleStage,
    CycleStocks,
    TrainingReset,
    TrainingCycleDummyPct,
    SelectSlot(usize), // 0 = P1, 1 = P2
    PickFighter(usize),
    RandomFighter(usize),
    RequestCustomVrm(usize),
    StartMatch,
    BackToTitle,
    Resume,
    RestartMatch,
    TogglePause,
    ToggleTouchPad,
    ToggleMute,
    Rematch,
}

pub struct HitRegion {
    pub rect: UiRect,
    pub action: UiAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchControl {
    Left,
    Right,
    Jump,
    Down,
    Attack,
    /// Shield while held; a roll with a direction and an air dodge in the air.
    Dodge,
    Special,
    Grab,
}

pub struct TouchButton {
    pub rect: UiRect,
    pub control: TouchControl,
}

#[derive(Clone, Debug)]
pub struct FloatingPopup {
    pub pos: Vec3,
    pub text: String,
    pub color: [f32; 4],
    pub age: f32,
    pub ttl: f32,
    pub big: bool,
}

pub struct UiFrameOutput {
    pub regions: Vec<HitRegion>,
    pub touch_buttons: Vec<TouchButton>,
}

pub struct UiModel<'a> {
    pub screen: Screen,
    pub show_controls: bool,
    pub show_touch_pad: bool,
    pub muted: bool,
    pub width: f32,
    pub height: f32,
    pub cursor: [f32; 2],
    pub time: f32,

    pub specs: &'a [FighterSpec],
    pub portraits: &'a [UiTextureId],
    pub p1_pick: usize,
    pub p2_pick: usize,
    pub active_slot: usize,
    pub mode: MatchMode,
    pub difficulty: Difficulty,
    pub stock_count: u8,
    pub sudden_death: bool,
    pub training_last_hit: f32,
    pub training_max_combo: u32,
    pub training_dummy_pct: f32,

    pub intro_elapsed: f32,
    pub match_clock: f32,
    pub ko_banner_timer: f32,
    pub ko_banner_text: &'a str,
    pub winner: Option<usize>,
    pub scores: [u32; 2],
    pub fighters: &'a [Fighter; 2],
    pub popups: &'a [FloatingPopup],
    pub status_toast: Option<(&'a str, [f32; 4], f32)>,
    pub frame: &'a FrameView,
    pub stage: &'a StageGeometry,
}

impl UiModel<'_> {
    pub fn p2_is_cpu(&self) -> bool {
        self.mode == MatchMode::VsCpu
    }
}

/// Player 1 lane — electric cyan.
const P1_COL: [f32; 4] = [0.18, 0.92, 1.0, 1.0];
/// Player 2 lane — hot magenta-rose.
const P2_COL: [f32; 4] = [1.0, 0.22, 0.48, 1.0];
/// Callouts, timers under pressure, primary CTAs.
const GOLD: [f32; 4] = [1.0, 0.78, 0.18, 1.0];
const WHITE: [f32; 4] = [0.98, 0.99, 1.0, 1.0];
const MUTED: [f32; 4] = [0.70, 0.82, 0.96, 1.0];
/// Frosted cyber panels (glassmorphism stand-in: translucent cool fills + neon edge).
const PANEL_BG: [f32; 4] = [0.07, 0.11, 0.20, 0.52];
const PANEL_DARK: [f32; 4] = [0.015, 0.03, 0.08, 0.78];
const SHADOW: [f32; 4] = [0.0, 0.04, 0.12, 0.75];
const PANEL_R: f32 = 14.0;
const BTN_R: f32 = 11.0;
const MAGENTA: [f32; 4] = [1.0, 0.28, 0.72, 1.0];

fn pulse(t: f32, speed: f32) -> f32 {
    0.55 + 0.45 * (t * speed).sin()
}

fn with_alpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

fn mix_rgb(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Impact type with cool neon halo (reads through busy 3D stages).
fn arcade_text(
    list: &mut UiList,
    x: f32,
    y: f32,
    px: f32,
    fill: [f32; 4],
    outline: [f32; 4],
    align: Align,
    text: &str,
) {
    let o = (px * 0.078).clamp(1.4, 6.5);
    let halo = with_alpha(mix_rgb(outline, P1_COL, 0.35), outline[3] * 0.55);
    for (dx, dy) in [
        (-o * 1.15, 0.0),
        (o * 1.15, 0.0),
        (0.0, -o * 1.05),
        (0.0, o * 1.05),
    ] {
        list.text(x + dx, y + dy, px, halo, align, text);
    }
    for (dx, dy) in [
        (-o, 0.0),
        (o, 0.0),
        (0.0, -o),
        (0.0, o),
        (-o, -o),
        (o, -o),
        (-o, o),
        (o, o),
    ] {
        list.text(x + dx, y + dy, px, outline, align, text);
    }
    list.text(
        x + o * 0.28,
        y + o * 0.48,
        px,
        with_alpha(outline, 0.45),
        align,
        text,
    );
    list.text(x, y, px, fill, align, text);
}

/// Diagonal energy slash — cyber title accent.
fn energy_slash(list: &mut UiList, x: f32, y: f32, w: f32, h: f32, col: [f32; 4], s: f32) {
    let steps = 8;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let px = x + t * w;
        let py = y + (1.0 - t) * h;
        list.rect(
            px,
            py,
            (w / steps as f32 + 3.5 * s).max(2.5),
            2.6 * s,
            with_alpha(col, 0.18 + t * 0.75),
        );
    }
    list.rect(
        x + w * 0.15,
        y + h * 0.55,
        w * 0.7,
        1.2 * s,
        with_alpha(col, 0.35),
    );
}

/// Tech L-brackets at panel / button corners.
fn corner_brackets(
    list: &mut UiList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    col: [f32; 4],
    len: f32,
    thick: f32,
) {
    let a = with_alpha(col, col[3].clamp(0.35, 1.0));
    // TL
    list.rect(x, y, len, thick, a);
    list.rect(x, y, thick, len, a);
    // TR
    list.rect(x + w - len, y, len, thick, a);
    list.rect(x + w - thick, y, thick, len, a);
    // BL
    list.rect(x, y + h - thick, len, thick, a);
    list.rect(x, y + h - len, thick, len, a);
    // BR
    list.rect(x + w - len, y + h - thick, len, thick, a);
    list.rect(x + w - thick, y + h - len, thick, len, a);
}

/// Glass panel: bloom, frosted fill, specular sheen, neon rim, corner ticks.
fn arena_panel(list: &mut UiList, x: f32, y: f32, w: f32, h: f32, border: [f32; 4], s: f32) {
    let glow = with_alpha(border, (border[3] * 0.32).clamp(0.10, 0.40));
    list.rounded_rect(
        x - 4.0 * s,
        y - 4.0 * s,
        w + 8.0 * s,
        h + 8.0 * s,
        PANEL_R + 3.0,
        glow,
        0.0,
        [0.0; 4],
    );
    list.gradient_rect(
        x,
        y,
        w,
        h,
        PANEL_R,
        PANEL_BG,
        PANEL_DARK,
        1.4,
        with_alpha(border, border[3].max(0.58)),
    );
    // Top glass reflection.
    list.rounded_rect(
        x + 5.0 * s,
        y + 3.5 * s,
        (w - 10.0 * s).max(0.0),
        (h * 0.26).min(34.0 * s),
        PANEL_R - 3.0,
        [0.88, 0.94, 1.0, 0.11],
        0.0,
        [0.0; 4],
    );
    // Soft mid sheen strip.
    list.rect(
        x + 10.0 * s,
        y + h * 0.42,
        (w - 20.0 * s).max(0.0),
        1.0 * s,
        [1.0, 1.0, 1.0, 0.04],
    );
    // Bottom neon rail.
    list.rect(
        x + 14.0 * s,
        y + h - 2.2 * s,
        (w - 28.0 * s).max(0.0),
        1.5 * s,
        with_alpha(border, 0.55),
    );
    corner_brackets(
        list,
        x + 3.0 * s,
        y + 3.0 * s,
        w - 6.0 * s,
        h - 6.0 * s,
        with_alpha(border, 0.85),
        (14.0 * s).min(w * 0.12).min(h * 0.18),
        1.6 * s,
    );
}

/// Thin scanning underline under titles.
fn title_rule(list: &mut UiList, x: f32, y: f32, w: f32, col: [f32; 4], t: f32, s: f32) {
    list.rect(x, y, w, 1.5 * s, with_alpha(col, 0.28));
    list.rect(x, y + 3.0 * s, w, 1.0 * s, with_alpha(MAGENTA, 0.18));
    let sweep = ((t * 0.62).fract()) * (w + 48.0 * s) - 24.0 * s;
    list.rect(
        x + sweep,
        y - 1.2 * s,
        42.0 * s,
        4.2 * s,
        with_alpha(col, 0.95),
    );
    list.rect(
        x + sweep + 8.0 * s,
        y + 2.0 * s,
        22.0 * s,
        2.0 * s,
        with_alpha(MAGENTA, 0.55),
    );
}

fn scale_ui(w: f32, h: f32) -> f32 {
    (h / 720.0).min(w / 1280.0).clamp(0.55, 1.45)
}

fn hovered(r: UiRect, cursor: [f32; 2]) -> bool {
    r.contains(cursor[0], cursor[1])
}

#[allow(clippy::too_many_arguments)]
fn button(
    list: &mut UiList,
    regions: &mut Vec<HitRegion>,
    cursor: [f32; 2],
    time: f32,
    rect: UiRect,
    label: &str,
    font_px: f32,
    primary: bool,
    accent: [f32; 4],
    action: UiAction,
) {
    let over = hovered(rect, cursor);
    let pad = if over { 2.5 } else { 0.0 };
    let r = UiRect::new(
        rect.x - pad,
        rect.y - pad * 0.5,
        rect.w + pad * 2.0,
        rect.h + pad,
    );

    // Soft neon bloom (stand-in for backdrop blur).
    let bloom = if over { 6.0 } else { 3.5 };
    list.rounded_rect(
        r.x - bloom,
        r.y - bloom,
        r.w + bloom * 2.0,
        r.h + bloom * 2.0,
        BTN_R + 4.0,
        with_alpha(accent, if over { 0.32 } else if primary { 0.18 } else { 0.09 }),
        0.0,
        [0.0; 4],
    );
    if over || primary {
        list.rounded_rect(
            r.x - bloom * 0.45,
            r.y - bloom * 0.45,
            r.w + bloom * 0.9,
            r.h + bloom * 0.9,
            BTN_R + 2.0,
            with_alpha(accent, if over { 0.16 } else { 0.08 }),
            0.0,
            [0.0; 4],
        );
    }

    let (top, bot, border_a) = if primary {
        if over {
            (
                mix_rgb(
                    [accent[0] * 0.55 + 0.22, accent[1] * 0.48 + 0.24, accent[2] * 0.40 + 0.30, 0.82],
                    WHITE,
                    0.08,
                ),
                [
                    accent[0] * 0.24 + 0.05,
                    accent[1] * 0.18 + 0.07,
                    accent[2] * 0.22 + 0.14,
                    0.90,
                ],
                1.0,
            )
        } else {
            (
                [
                    accent[0] * 0.40 + 0.14,
                    accent[1] * 0.36 + 0.16,
                    accent[2] * 0.34 + 0.24,
                    0.62,
                ],
                [
                    accent[0] * 0.14 + 0.03,
                    accent[1] * 0.12 + 0.04,
                    accent[2] * 0.16 + 0.10,
                    0.74,
                ],
                0.78,
            )
        }
    } else if over {
        (
            [0.20, 0.30, 0.46, 0.72],
            [0.06, 0.10, 0.20, 0.84],
            0.95,
        )
    } else {
        (
            [0.12, 0.18, 0.30, 0.40],
            PANEL_DARK,
            0.42,
        )
    };

    list.gradient_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        BTN_R,
        top,
        bot,
        if over { 1.75 } else { 1.2 },
        with_alpha(accent, border_a),
    );

    // Specular glass band.
    list.rounded_rect(
        r.x + 4.0,
        r.y + 2.5,
        (r.w - 8.0).max(0.0),
        (r.h * 0.40).max(5.0),
        (BTN_R - 2.0).max(4.0),
        [1.0, 1.0, 1.0, if over { 0.20 } else { 0.10 }],
        0.0,
        [0.0; 4],
    );

    // Animated scan sweep across the glass.
    let sweep = ((time * 0.85 + r.y * 0.01).fract()) * (r.w + 30.0) - 15.0;
    list.rect(
        r.x + sweep,
        r.y + 2.0,
        18.0,
        (r.h - 4.0).max(1.0),
        [1.0, 1.0, 1.0, if over { 0.10 } else { 0.045 }],
    );

    // Left accent rail — clean HUD cue, no glyph/icons.
    let rail_a = if over {
        0.88
    } else if primary {
        0.48 + pulse(time, 2.4) * 0.28
    } else {
        0.22
    };
    list.rect(
        r.x + 3.0,
        r.y + 7.0,
        2.0,
        (r.h - 14.0).max(2.0),
        with_alpha(accent, rail_a),
    );

    // Bottom neon hairline.
    list.rect(
        r.x + 12.0,
        r.y + r.h - 2.4,
        (r.w - 24.0).max(0.0),
        1.4,
        with_alpha(accent, if over { 0.82 } else if primary { 0.42 } else { 0.20 }),
    );

    if primary || over {
        corner_brackets(
            list,
            r.x + 2.5,
            r.y + 2.5,
            r.w - 5.0,
            r.h - 5.0,
            with_alpha(accent, if over { 0.78 } else { 0.42 }),
            (r.h * 0.24).clamp(6.0, 12.0),
            1.35,
        );
    }

    let tx = r.x + r.w * 0.5;
    let ty = r.y + (r.h - font_px) * 0.5 - font_px * 0.05;
    let txt = if primary {
        if over {
            WHITE
        } else {
            [
                (accent[0] * 0.30 + 0.78).min(1.0),
                (accent[1] * 0.30 + 0.84).min(1.0),
                (accent[2] * 0.22 + 0.94).min(1.0),
                1.0,
            ]
        }
    } else if over {
        WHITE
    } else {
        MUTED
    };
    let glow = with_alpha(accent, if over { 0.72 } else { 0.38 });
    list.text_shadow(tx, ty, font_px, txt, glow, Align::Center, label);
    regions.push(HitRegion { rect: r, action });
}

fn glass_touch(
    list: &mut UiList,
    x: f32,
    y: f32,
    size: f32,
    label: &str,
    accent: [f32; 4],
    s: f32,
) -> UiRect {
    let r = UiRect::new(x, y, size, size);
    list.rounded_rect(
        r.x - 3.0 * s,
        r.y - 3.0 * s,
        r.w + 6.0 * s,
        r.h + 6.0 * s,
        12.0,
        with_alpha(accent, 0.18),
        0.0,
        [0.0; 4],
    );
    list.gradient_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        10.0,
        [0.12, 0.18, 0.30, 0.55],
        [0.03, 0.05, 0.10, 0.78],
        1.6,
        with_alpha(accent, 0.72),
    );
    list.rounded_rect(
        r.x + 4.0 * s,
        r.y + 3.0 * s,
        (r.w - 8.0 * s).max(0.0),
        r.h * 0.38,
        8.0,
        [1.0, 1.0, 1.0, 0.10],
        0.0,
        [0.0; 4],
    );
    corner_brackets(
        list,
        r.x + 3.0 * s,
        r.y + 3.0 * s,
        r.w - 6.0 * s,
        r.h - 6.0 * s,
        with_alpha(accent, 0.7),
        (size * 0.22).clamp(6.0, 12.0),
        1.4 * s,
    );
    let font_sz = if label.len() > 4 { 13.5 * s } else { 16.5 * s };
    list.text_shadow(
        r.x + r.w * 0.5,
        r.y + (r.h - font_sz * 1.05) * 0.5,
        font_sz,
        WHITE,
        with_alpha(accent, 0.55),
        Align::Center,
        label,
    );
    r
}

fn percent_color(pct: f32) -> [f32; 4] {
    if pct < 40.0 {
        WHITE
    } else if pct < 85.0 {
        let t = (pct - 40.0) / 45.0;
        [1.0, 0.94 - t * 0.32, 0.85 - t * 0.65, 1.0]
    } else if pct < 130.0 {
        let t = (pct - 85.0) / 45.0;
        [1.0, 0.62 - t * 0.42, 0.20 - t * 0.12, 1.0]
    } else {
        [1.0, 0.14, 0.22, 1.0]
    }
}

fn project_to_screen(frame: &FrameView, w: f32, h: f32, pos: Vec3) -> Option<[f32; 2]> {
    let clip = frame.proj * frame.view * Vec4::from((pos, 1.0));
    if clip.w <= 0.01 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some([(ndc.x * 0.5 + 0.5) * w, (0.5 - ndc.y * 0.5) * h])
}

pub fn build_ui(
    model: &UiModel<'_>,
    measure: &dyn Fn(f32, &str) -> f32,
    list: &mut UiList,
) -> UiFrameOutput {
    list.clear();
    let mut regions = Vec::new();
    let mut touch_buttons = Vec::new();
    let s = scale_ui(model.width, model.height);

    if model.show_controls {
        draw_controls_modal(model, s, list, &mut regions);
    } else {
        match model.screen {
            Screen::Title => draw_title(model, s, list, &mut regions),
            Screen::Select => draw_select(model, s, measure, list, &mut regions),
            Screen::Intro => draw_intro(model, s, list),
            Screen::Fight => draw_fight(model, s, measure, list, &mut regions, &mut touch_buttons),
            Screen::Pause => {
                draw_fight(model, s, measure, list, &mut Vec::new(), &mut Vec::new());
                draw_pause(model, s, list, &mut regions);
            }
            Screen::Victory => draw_victory(model, s, list, &mut regions),
        }
    }

    if let Some((msg, col, timer)) = model.status_toast {
        let alpha = (timer * 2.5).clamp(0.0, 1.0);
        let tw = (measure(14.5 * s, msg) + 42.0 * s).clamp(240.0 * s, model.width - 28.0);
        let tx = (model.width - tw) * 0.5;
        let ty = if model.screen == Screen::Fight {
            if model.mode == MatchMode::Training {
                if model.width < 620.0 {
                    120.0 * s
                } else {
                    88.0 * s
                }
            } else {
                60.0 * s
            }
        } else {
            16.0 * s
        };
        list.rounded_rect(
            tx - 3.0 * s,
            ty - 3.0 * s,
            tw + 6.0 * s,
            40.0 * s,
            14.0,
            [col[0], col[1], col[2], 0.22 * alpha],
            0.0,
            [0.0; 4],
        );
        list.gradient_rect(
            tx,
            ty,
            tw,
            34.0 * s,
            12.0,
            [0.10, 0.14, 0.24, 0.72 * alpha],
            [0.03, 0.05, 0.10, 0.88 * alpha],
            1.35,
            [col[0], col[1], col[2], alpha],
        );
        list.rect(
            tx + 12.0 * s,
            ty + 31.0 * s,
            (tw - 24.0 * s).max(0.0),
            1.4 * s,
            [col[0], col[1], col[2], 0.65 * alpha],
        );
        list.text_shadow(
            model.width * 0.5,
            ty + 8.0 * s,
            14.5 * s,
            [col[0], col[1], col[2], alpha],
            [0.0, 0.05, 0.12, 0.85 * alpha],
            Align::Center,
            msg,
        );
    }

    UiFrameOutput {
        regions,
        touch_buttons,
    }
}

fn draw_title(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    let pad_x = (w * 0.055).max(28.0);
    let card_w = (460.0 * s).min(w - pad_x * 2.0);
    let top_y = (h * 0.11).max(28.0);
    let t = model.time;

    // Full-bleed vignette so the live 3D stage reads as an arena backdrop.
    list.gradient_rect(
        0.0,
        0.0,
        w,
        h * 0.42,
        0.0,
        [0.01, 0.02, 0.05, 0.55],
        [0.01, 0.015, 0.04, 0.0],
        0.0,
        [0.0; 4],
    );
    list.gradient_rect(
        0.0,
        h * 0.62,
        w,
        h * 0.38,
        0.0,
        [0.01, 0.015, 0.04, 0.0],
        [0.0, 0.0, 0.02, 0.72],
        0.0,
        [0.0; 4],
    );

    // Brand panel — angular chrome, not a soft card stack.
    let panel_h = (520.0 * s).min(h - top_y - 56.0 * s);
    let pulse_a = pulse(t, 2.4);
    arena_panel(
        list,
        pad_x - 18.0 * s,
        top_y - 14.0 * s,
        card_w + 36.0 * s,
        panel_h,
        with_alpha(P1_COL, 0.25 + pulse_a * 0.35),
        s,
    );

    // Side neon tick — HUD framing.
    list.rect(
        pad_x - 26.0 * s,
        top_y + 8.0 * s,
        3.0 * s,
        120.0 * s,
        with_alpha(P1_COL, 0.35 + pulse_a * 0.4),
    );
    list.rect(
        pad_x - 22.0 * s,
        top_y + 8.0 * s,
        1.5 * s,
        48.0 * s,
        with_alpha(MAGENTA, 0.45),
    );

    // Brand first: stacked impact title with cyber slash.
    energy_slash(
        list,
        pad_x + card_w * 0.55,
        top_y - 4.0 * s,
        110.0 * s,
        48.0 * s,
        P1_COL,
        s,
    );
    arcade_text(
        list,
        pad_x,
        top_y + 4.0 * s,
        68.0 * s,
        WHITE,
        [0.0, 0.05, 0.18, 1.0],
        Align::Left,
        "ASTRAL",
    );
    arcade_text(
        list,
        pad_x,
        top_y + 66.0 * s,
        68.0 * s,
        GOLD,
        [0.22, 0.05, 0.0, 1.0],
        Align::Left,
        "CLASH",
    );
    arcade_text(
        list,
        pad_x,
        top_y + 128.0 * s,
        30.0 * s,
        P1_COL,
        [0.0, 0.0, 0.0, 0.95],
        Align::Left,
        "ARENA",
    );
    title_rule(
        list,
        pad_x,
        top_y + 166.0 * s,
        (card_w * 0.78).min(300.0 * s),
        GOLD,
        t,
        s,
    );

    let title_sub = format!(
        "{}  ·  {} STOCKS  ·  {} ARENAS",
        model.stage.kind.name().to_uppercase(),
        model.stock_count,
        StageKind::COUNT
    );
    list.text_shadow(
        pad_x,
        top_y + 178.0 * s,
        15.0 * s,
        MUTED,
        SHADOW,
        Align::Left,
        &title_sub,
    );

    let bx = pad_x;
    let bw = card_w;
    let bh = 58.0 * s;
    let gap = 11.0 * s;
    let mut by = top_y + 214.0 * s;

    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(bx, by, bw, bh),
        "VS CPU",
        21.0 * s,
        true,
        GOLD,
        UiAction::PlayVsCpu,
    );
    by += bh + gap;
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(bx, by, bw, bh),
        "LOCAL 2P",
        19.0 * s,
        false,
        P1_COL,
        UiAction::Play2P,
    );
    by += bh + gap;
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(bx, by, bw, bh),
        "SELECT FIGHTER",
        18.0 * s,
        false,
        [0.45, 0.95, 0.78, 1.0],
        UiAction::OpenSelect,
    );
    by += bh + gap;
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(bx, by, bw, 50.0 * s),
        "CONTROLS",
        17.0 * s,
        false,
        MUTED,
        UiAction::ToggleControls,
    );

    // Bottom match tip strip
    let tip_w = (560.0 * s).min(w - 28.0);
    let tip_msg = if w < 540.0 {
        "LOAD CUSTOM .VRM IN FIGHTER SELECT"
    } else {
        "DROP A .VRM ON THE WINDOW  ·  WEBGPU ARENA"
    };
    let tip_x = w * 0.5 - tip_w * 0.5;
    let tip_y = h - 48.0 * s;
    list.rounded_rect(
        tip_x - 3.0 * s,
        tip_y - 3.0 * s,
        tip_w + 6.0 * s,
        36.0 * s,
        14.0,
        with_alpha(P1_COL, 0.12 + pulse_a * 0.10),
        0.0,
        [0.0; 4],
    );
    list.gradient_rect(
        tip_x,
        tip_y,
        tip_w,
        30.0 * s,
        12.0,
        PANEL_BG,
        PANEL_DARK,
        1.25,
        with_alpha(P1_COL, 0.40 + pulse_a * 0.35),
    );
    corner_brackets(
        list,
        tip_x + 4.0 * s,
        tip_y + 3.0 * s,
        tip_w - 8.0 * s,
        24.0 * s,
        with_alpha(P1_COL, 0.55 + pulse_a * 0.25),
        10.0 * s,
        1.4 * s,
    );
    list.text(
        w * 0.5,
        tip_y + 8.0 * s,
        if w < 540.0 { 11.5 * s } else { 13.0 * s },
        MUTED,
        Align::Center,
        tip_msg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_stat_bar(
    list: &mut UiList,
    x: f32,
    y: f32,
    w: f32,
    s: f32,
    label: &str,
    norm: f32,
    col: [f32; 4],
) {
    list.text(x, y, 12.5 * s, MUTED, Align::Left, label);
    let label_off = (w * 0.42).clamp(48.0 * s, 76.0 * s);
    let bx = x + label_off;
    let bw = (w - label_off - 4.0).max(24.0);
    let bh = 10.0 * s;
    list.rounded_rect(
        bx,
        y + 3.0 * s,
        bw,
        bh,
        4.0,
        [0.06, 0.09, 0.16, 0.78],
        1.0,
        with_alpha(col, 0.28),
    );
    let fill_w = (bw * norm.clamp(0.08, 1.0)).max(4.0);
    list.rounded_rect(
        bx,
        y + 3.0 * s,
        fill_w,
        bh,
        4.0,
        with_alpha(col, 0.92),
        0.0,
        [0.0; 4],
    );
    list.rect(
        bx + 2.0 * s,
        y + 4.0 * s,
        (fill_w - 4.0 * s).max(0.0),
        2.0 * s,
        [1.0, 1.0, 1.0, 0.18],
    );
}

fn draw_select(
    model: &UiModel<'_>,
    s: f32,
    measure: &dyn Fn(f32, &str) -> f32,
    list: &mut UiList,
    regions: &mut Vec<HitRegion>,
) {
    let w = model.width;
    let h = model.height;
    let m = 20.0 * s;
    let narrow = w < 740.0;

    // Top bar (2-row responsive on narrow mobile screens so controls never overlap the title)
    let header_h = if narrow { 108.0 * s } else { 72.0 * s };
    list.gradient_rect(
        0.0,
        0.0,
        w,
        header_h,
        0.0,
        [0.03, 0.045, 0.09, 0.92],
        [0.015, 0.02, 0.05, 0.88],
        0.0,
        [0.0; 4],
    );
    list.rect(
        0.0,
        header_h - 2.0 * s,
        w,
        2.0 * s,
        with_alpha(P1_COL, 0.45 + pulse(model.time, 2.0) * 0.25),
    );
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(m, 14.0 * s, 106.0 * s, 38.0 * s),
        "BACK",
        15.0 * s,
        false,
        MUTED,
        UiAction::BackToTitle,
    );
    arcade_text(
        list,
        m + 122.0 * s,
        16.0 * s,
        if narrow { 26.0 * s } else { 32.0 * s },
        WHITE,
        [0.0, 0.0, 0.0, 0.92],
        Align::Left,
        "SELECT FIGHTER",
    );

    let mode_label = match model.mode {
        MatchMode::VsCpu => {
            if narrow {
                "1P VS CPU"
            } else {
                "MODE: 1P VS CPU"
            }
        }
        MatchMode::Local2P => {
            if narrow {
                "2P LOCAL"
            } else {
                "MODE: 2P LOCAL"
            }
        }
        MatchMode::Training => {
            if narrow {
                "TRAINING"
            } else {
                "MODE: TRAINING"
            }
        }
    };
    let stage_label = if narrow {
        model.stage.kind.short_label().to_string()
    } else {
        format!("STAGE: {}", model.stage.kind.short_label())
    };
    let stocks_label = if narrow {
        format!("STK: {}", model.stock_count)
    } else {
        format!("STOCKS: {}", model.stock_count)
    };
    let mode_y = if narrow { 58.0 * s } else { 16.0 * s };
    if narrow {
        let gap_top = 6.0 * s;
        let usable = w - m * 2.0;
        if model.p2_is_cpu() {
            let stw = usable * 0.28;
            let sw = usable * 0.20;
            let mw = usable * 0.26;
            let dw = usable - stw - sw - mw - gap_top * 3.0;
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m, mode_y, stw, 38.0 * s),
                &stage_label,
                11.5 * s,
                false,
                [0.45, 0.88, 1.0, 1.0],
                UiAction::CycleStage,
            );
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m + stw + gap_top, mode_y, sw, 38.0 * s),
                &stocks_label,
                11.5 * s,
                false,
                [0.45, 0.90, 0.72, 1.0],
                UiAction::CycleStocks,
            );
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m + stw + sw + gap_top * 2.0, mode_y, mw, 38.0 * s),
                mode_label,
                11.5 * s,
                false,
                P2_COL,
                UiAction::CycleMode,
            );
            let diff_label = format!("CPU: {}", model.difficulty.label());
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m + stw + sw + mw + gap_top * 3.0, mode_y, dw, 38.0 * s),
                &diff_label,
                11.5 * s,
                false,
                GOLD,
                UiAction::ToggleDifficulty,
            );
        } else {
            let stw = usable * 0.36;
            let sw = usable * 0.27;
            let mw = usable - stw - sw - gap_top * 2.0;
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m, mode_y, stw, 38.0 * s),
                &stage_label,
                12.5 * s,
                false,
                [0.45, 0.88, 1.0, 1.0],
                UiAction::CycleStage,
            );
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m + stw + gap_top, mode_y, sw, 38.0 * s),
                &stocks_label,
                12.5 * s,
                false,
                [0.45, 0.90, 0.72, 1.0],
                UiAction::CycleStocks,
            );
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(m + stw + sw + gap_top * 2.0, mode_y, mw, 38.0 * s),
                mode_label,
                12.5 * s,
                false,
                P2_COL,
                UiAction::CycleMode,
            );
        }
    } else {
        let stage_w = 178.0 * s;
        let stocks_w = 128.0 * s;
        let mode_w = 182.0 * s;
        let diff_w = 164.0 * s;
        let gap_top = 10.0 * s;
        let right_edge = w - m;
        let mode_x = if model.p2_is_cpu() {
            right_edge - diff_w - gap_top - mode_w
        } else {
            right_edge - mode_w
        };
        let stocks_x = mode_x - gap_top - stocks_w;
        let stage_x = stocks_x - gap_top - stage_w;
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(stage_x, mode_y, stage_w, 38.0 * s),
            &stage_label,
            13.5 * s,
            false,
            [0.45, 0.88, 1.0, 1.0],
            UiAction::CycleStage,
        );
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(stocks_x, mode_y, stocks_w, 38.0 * s),
            &stocks_label,
            13.5 * s,
            false,
            [0.45, 0.90, 0.72, 1.0],
            UiAction::CycleStocks,
        );
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(mode_x, mode_y, mode_w, 38.0 * s),
            mode_label,
            13.5 * s,
            false,
            P2_COL,
            UiAction::CycleMode,
        );
        if model.p2_is_cpu() {
            let diff_label = format!("CPU: {}", model.difficulty.label());
            button(
                list,
                regions,
                model.cursor,
                model.time,
                UiRect::new(right_edge - diff_w, mode_y, diff_w, 38.0 * s),
                &diff_label,
                13.5 * s,
                false,
                GOLD,
                UiAction::ToggleDifficulty,
            );
        }
    }

    // Roster Cards centered in upper half
    let count = model.specs.len();
    let gap = if narrow { 10.0 * s } else { 16.0 * s };
    let card_w = (158.0 * s).min((w - m * 2.0 - (count as f32 - 1.0) * gap) / count.max(1) as f32);
    let card_h = if narrow { 156.0 * s } else { 188.0 * s };
    let total_w = count as f32 * card_w + (count.saturating_sub(1) as f32) * gap;
    let start_x = (w - total_w) * 0.5;
    let grid_y = header_h + 16.0 * s;

    for (i, spec) in model.specs.iter().enumerate() {
        let cx = start_x + i as f32 * (card_w + gap);
        let rect = UiRect::new(cx, grid_y, card_w, card_h);
        let is_p1 = model.p1_pick == i;
        let is_p2 = model.p2_pick == i;
        let over = hovered(rect, model.cursor);
        let border_col = if is_p1 && is_p2 {
            GOLD
        } else if is_p1 {
            P1_COL
        } else if is_p2 {
            P2_COL
        } else if over {
            [0.8, 0.9, 1.0, 0.9]
        } else {
            [0.32, 0.42, 0.65, 0.45]
        };
        let bw = if is_p1 || is_p2 || over { 2.4 } else { 1.35 };
        if is_p1 || is_p2 || over {
            list.rounded_rect(
                cx - 3.0 * s,
                grid_y - 3.0 * s,
                card_w + 6.0 * s,
                card_h + 6.0 * s,
                16.0,
                with_alpha(border_col, 0.22),
                0.0,
                [0.0; 4],
            );
        }
        list.gradient_rect(
            cx,
            grid_y,
            card_w,
            card_h,
            14.0,
            [0.10, 0.14, 0.24, 0.58],
            [0.02, 0.04, 0.08, 0.82],
            bw,
            border_col,
        );
        list.rounded_rect(
            cx + 5.0 * s,
            grid_y + 4.0 * s,
            (card_w - 10.0 * s).max(0.0),
            card_h * 0.22,
            10.0,
            [1.0, 1.0, 1.0, if over { 0.12 } else { 0.06 }],
            0.0,
            [0.0; 4],
        );
        corner_brackets(
            list,
            cx + 4.0 * s,
            grid_y + 4.0 * s,
            card_w - 8.0 * s,
            card_h - 8.0 * s,
            with_alpha(border_col, if is_p1 || is_p2 || over { 0.85 } else { 0.35 }),
            12.0 * s,
            1.5 * s,
        );

        let p_size = (card_w - 16.0 * s).min(if narrow { 92.0 * s } else { 118.0 * s });
        let px = cx + (card_w - p_size) * 0.5;
        let py = grid_y + 8.0 * s;
        if let Some(&tex) = model.portraits.get(i) {
            list.image(
                px,
                py,
                p_size,
                p_size,
                10.0,
                1.5,
                [spec.accent[0], spec.accent[1], spec.accent[2], 0.8],
                tex,
                [1.0; 4],
            );
        }
        list.text_shadow(
            cx + card_w * 0.5,
            py + p_size + 6.0 * s,
            if narrow { 15.0 * s } else { 18.0 * s },
            WHITE,
            SHADOW,
            Align::Center,
            &spec.name,
        );
        if !narrow {
            list.text(
                cx + card_w * 0.5,
                py + p_size + 28.0 * s,
                12.0 * s,
                MUTED,
                Align::Center,
                &spec.title,
            );
        }

        if is_p1 {
            list.rounded_rect(
                cx + 6.0 * s,
                grid_y + 6.0 * s,
                32.0 * s,
                20.0 * s,
                6.0,
                P1_COL,
                0.0,
                [0.0; 4],
            );
            list.text(
                cx + 22.0 * s,
                grid_y + 8.0 * s,
                12.0 * s,
                [0.02, 0.03, 0.05, 1.0],
                Align::Center,
                "P1",
            );
        }
        let (tag, col) = if is_p1 && is_p2 {
            ("P1+2", GOLD)
        } else if is_p2 {
            (
                match model.mode {
                    MatchMode::VsCpu => "CPU",
                    MatchMode::Local2P => "P2",
                    MatchMode::Training => "BOT",
                },
                P2_COL,
            )
        } else {
            ("", P2_COL)
        };
        if is_p2 && !is_p1 {
            let bx = cx + 6.0 * s;
            list.rounded_rect(
                bx,
                grid_y + 6.0 * s,
                38.0 * s,
                20.0 * s,
                6.0,
                col,
                0.0,
                [0.0; 4],
            );
            list.text(
                bx + 19.0 * s,
                grid_y + 8.0 * s,
                12.0 * s,
                WHITE,
                Align::Center,
                tag,
            );
        } else if is_p2 && is_p1 {
            let bx = cx + 42.0 * s;
            list.rounded_rect(
                bx,
                grid_y + 6.0 * s,
                38.0 * s,
                20.0 * s,
                6.0,
                P2_COL,
                0.0,
                [0.0; 4],
            );
            list.text(
                bx + 19.0 * s,
                grid_y + 8.0 * s,
                12.0 * s,
                WHITE,
                Align::Center,
                match model.mode {
                    MatchMode::VsCpu => "CPU",
                    MatchMode::Local2P => "P2",
                    MatchMode::Training => "BOT",
                },
            );
        }
        let _ = tag;
        regions.push(HitRegion {
            rect,
            action: UiAction::PickFighter(i),
        });
    }

    // Bottom P1 & P2 preview panels + Fight button
    let fight_h = if narrow { 56.0 * s } else { 68.0 * s };
    let panel_h = if narrow { 226.0 * s } else { 224.0 * s };
    let panel_y = if narrow {
        h - panel_h - fight_h - 32.0 * s
    } else {
        h - 252.0 * s
    };
    let panel_w = if narrow {
        (w - m * 3.0) * 0.5
    } else {
        ((w - m * 4.0) * 0.35).min(430.0 * s)
    };

    for slot in 0..2 {
        let pick = if slot == 0 {
            model.p1_pick
        } else {
            model.p2_pick
        };
        let spec = &model.specs[pick.min(model.specs.len() - 1)];
        let px = if slot == 0 { m } else { w - m - panel_w };
        let col = if slot == 0 { P1_COL } else { P2_COL };
        let active = model.active_slot == slot;
        let border = if active {
            with_alpha(col, 0.95)
        } else {
            with_alpha(col, 0.38)
        };
        arena_panel(list, px, panel_y, panel_w, panel_h, border, s);
        if active {
            list.rect(
                px + 10.0 * s,
                panel_y + 4.0 * s,
                (panel_w - 20.0 * s).max(0.0),
                2.0 * s,
                with_alpha(col, 0.85),
            );
        }
        regions.push(HitRegion {
            rect: UiRect::new(px, panel_y, panel_w, panel_h - 48.0 * s),
            action: UiAction::SelectSlot(slot),
        });

        let psize = if narrow {
            (panel_w * 0.28).min(64.0 * s)
        } else {
            (panel_w * 0.30).min(104.0 * s)
        };
        if let Some(&tex) = model.portraits.get(pick) {
            list.image(
                px + 10.0 * s,
                panel_y + 14.0 * s,
                psize,
                psize,
                10.0,
                2.0,
                col,
                tex,
                [1.0; 4],
            );
        }
        let info_x = px + psize + 18.0 * s;
        let tag = if slot == 0 {
            "P1"
        } else {
            match model.mode {
                MatchMode::VsCpu => "CPU",
                MatchMode::Local2P => "P2",
                MatchMode::Training => "DUMMY",
            }
        };
        let full_tag = if slot == 0 {
            "PLAYER 1"
        } else {
            match model.mode {
                MatchMode::VsCpu => "PLAYER 2 (CPU)",
                MatchMode::Local2P => "PLAYER 2",
                MatchMode::Training => "TRAINING DUMMY",
            }
        };
        let shown_tag = if narrow { tag } else { full_tag };
        list.text(
            info_x,
            panel_y + 14.0 * s,
            13.0 * s,
            col,
            Align::Left,
            shown_tag,
        );
        if active {
            let tw = measure(12.0 * s, shown_tag) + 10.0 * s;
            let badge_w = if narrow { 58.0 * s } else { 72.0 * s };
            list.rounded_rect(
                info_x + tw,
                panel_y + 12.0 * s,
                badge_w,
                18.0 * s,
                5.0,
                col,
                0.0,
                [0.0; 4],
            );
            list.text(
                info_x + tw + badge_w * 0.5,
                panel_y + 14.0 * s,
                11.0 * s,
                [0.02, 0.03, 0.06, 1.0],
                Align::Center,
                "PICKING",
            );
        }
        list.text_shadow(
            info_x,
            panel_y + 34.0 * s,
            if narrow { 20.0 * s } else { 26.0 * s },
            WHITE,
            SHADOW,
            Align::Left,
            &spec.name,
        );
        if !narrow {
            list.text(
                info_x,
                panel_y + 64.0 * s,
                14.0 * s,
                MUTED,
                Align::Left,
                &spec.title,
            );
        }

        let stat_x = if narrow { px + 14.0 * s } else { info_x };
        let stat_y = if narrow {
            panel_y + psize + 28.0 * s
        } else {
            panel_y + 96.0 * s
        };
        let stat_w = (px + panel_w - stat_x - 14.0 * s).max(48.0);
        draw_stat_bar(
            list,
            stat_x,
            stat_y,
            stat_w,
            s,
            "SPEED",
            (spec.run_speed - 4.5) / 3.8,
            col,
        );
        draw_stat_bar(
            list,
            stat_x,
            stat_y + 22.0 * s,
            stat_w,
            s,
            "POWER",
            (spec.power - 0.7) / 0.65,
            GOLD,
        );
        draw_stat_bar(
            list,
            stat_x,
            stat_y + 44.0 * s,
            stat_w,
            s,
            "WEIGHT",
            (spec.weight - 70.0) / 60.0,
            [0.45, 0.88, 1.0, 1.0],
        );

        let vrm_label = if narrow {
            "LOAD VRM"
        } else if cfg!(target_arch = "wasm32") {
            "LOAD CUSTOM VRM"
        } else {
            "LOAD CUSTOM VRM"
        };
        let row_y = panel_y + panel_h - 44.0 * s;
        let row_gap = 8.0 * s;
        let rnd_w = if narrow { 72.0 * s } else { 92.0 * s };
        let vrm_w = (panel_w - 24.0 * s - row_gap - rnd_w).max(60.0);
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(px + 12.0 * s, row_y, vrm_w, 32.0 * s),
            vrm_label,
            12.0 * s,
            false,
            col,
            UiAction::RequestCustomVrm(slot),
        );
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(px + 12.0 * s + vrm_w + row_gap, row_y, rnd_w, 32.0 * s),
            "RANDOM",
            12.0 * s,
            false,
            GOLD,
            UiAction::RandomFighter(slot),
        );
    }

    // Center / bottom match start CTA.
    let (fx, fy, fw) = if narrow {
        (m, h - fight_h - 16.0 * s, w - m * 2.0)
    } else {
        let fw = (w - m * 4.0 - panel_w * 2.0).clamp(180.0 * s, 280.0 * s);
        ((w - fw) * 0.5, panel_y + (panel_h - fight_h) * 0.5, fw)
    };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(fx, fy, fw, fight_h),
        "START MATCH",
        if narrow { 20.0 * s } else { 24.0 * s },
        true,
        GOLD,
        UiAction::StartMatch,
    );
}

fn draw_intro(model: &UiModel<'_>, s: f32, list: &mut UiList) {
    let w = model.width;
    let h = model.height;
    let t = model.intro_elapsed;

    // Cinematic letterbox for the match callout.
    let bar_h = 58.0 * s;
    list.rect(0.0, 0.0, w, bar_h, [0.0, 0.0, 0.0, 0.9]);
    list.rect(0.0, h - bar_h, w, bar_h, [0.0, 0.0, 0.0, 0.9]);
    list.rect(0.0, bar_h - 2.0 * s, w, 2.0 * s, with_alpha(GOLD, 0.55));
    list.rect(0.0, h - bar_h, w, 2.0 * s, with_alpha(P1_COL, 0.55));

    if t < 1.55 {
        let slide = (1.0 - (t / 0.35).min(1.0)).powi(3);
        let card_w = (310.0 * s).min(w * 0.38);
        let card_h = 96.0 * s;
        let y = h * 0.5 - card_h * 0.5;
        let left_x = (w * 0.24 - card_w * 0.5).max(10.0) - slide * 280.0 * s;
        let right_x = (w * 0.76 - card_w * 0.5).min(w - card_w - 10.0) + slide * 280.0 * s;

        for (slot, x, col, pick) in [
            (0, left_x, P1_COL, model.p1_pick),
            (1, right_x, P2_COL, model.p2_pick),
        ] {
            let spec = &model.specs[pick.min(model.specs.len() - 1)];
            arena_panel(list, x, y, card_w, card_h, with_alpha(col, 0.95), s);
            if let Some(&tex) = model.portraits.get(pick) {
                list.image(
                    x + 12.0 * s,
                    y + 12.0 * s,
                    72.0 * s,
                    72.0 * s,
                    10.0,
                    2.0,
                    col,
                    tex,
                    [1.0; 4],
                );
            }
            let tag = if slot == 0 {
                "PLAYER 1"
            } else {
                match model.mode {
                    MatchMode::VsCpu => "CPU",
                    MatchMode::Local2P => "PLAYER 2",
                    MatchMode::Training => "TRAINING DUMMY",
                }
            };
            list.text(x + 98.0 * s, y + 16.0 * s, 13.0 * s, col, Align::Left, tag);
            arcade_text(
                list,
                x + 98.0 * s,
                y + 34.0 * s,
                30.0 * s,
                WHITE,
                [0.0, 0.0, 0.0, 0.9],
                Align::Left,
                &spec.name.to_uppercase(),
            );
        }
        arcade_text(
            list,
            w * 0.5,
            y + 12.0 * s,
            62.0 * s,
            GOLD,
            [0.15, 0.04, 0.0, 1.0],
            Align::Center,
            "VS",
        );
    } else {
        let step_t = t - 1.55;
        let (label, col, frac) = if step_t < 0.55 {
            ("3", WHITE, step_t / 0.55)
        } else if step_t < 1.10 {
            ("2", WHITE, (step_t - 0.55) / 0.55)
        } else if step_t < 1.65 {
            ("1", [1.0, 0.85, 0.35, 1.0], (step_t - 1.10) / 0.55)
        } else {
            ("FIGHT", GOLD, ((step_t - 1.65) / 0.45).min(1.0))
        };
        let pop = 1.0 + (1.0 - frac).powi(2) * 0.42;
        let px = 108.0 * s * pop;
        arcade_text(
            list,
            w * 0.5,
            h * 0.40 - px * 0.5,
            px,
            col,
            [0.0, 0.0, 0.0, 0.95],
            Align::Center,
            label,
        );
        if label == "FIGHT" {
            energy_slash(
                list,
                w * 0.5 - 90.0 * s,
                h * 0.40 + px * 0.35,
                180.0 * s,
                28.0 * s,
                GOLD,
                s,
            );
        }
    }
}

fn draw_fight(
    model: &UiModel<'_>,
    s: f32,
    measure: &dyn Fn(f32, &str) -> f32,
    list: &mut UiList,
    regions: &mut Vec<HitRegion>,
    touch_buttons: &mut Vec<TouchButton>,
) {
    let w = model.width;
    let h = model.height;

    // 1. Top center match timer + Pause + Touch toggle.
    let (clock_str, clock_col) = if model.mode == MatchMode::Training {
        ("TRAINING".to_string(), [0.35, 0.94, 1.0, 1.0])
    } else if model.sudden_death {
        ("SD 300%".to_string(), [1.0, 0.25, 0.28, 1.0])
    } else {
        let mins = (model.match_clock.max(0.0) as u32) / 60;
        let secs = (model.match_clock.max(0.0) as u32) % 60;
        let col = if model.match_clock < 20.0 {
            [1.0, 0.35, 0.35, 1.0]
        } else {
            WHITE
        };
        (format!("{mins:02}:{secs:02}"), col)
    };
    let clock_border = if model.sudden_death {
        with_alpha([1.0, 0.28, 0.30, 1.0], 0.55 + pulse(model.time, 8.0) * 0.45)
    } else if model.mode == MatchMode::Training {
        with_alpha(P1_COL, 0.65)
    } else if model.match_clock < 20.0 {
        with_alpha([1.0, 0.35, 0.35, 1.0], 0.5 + pulse(model.time, 6.0) * 0.5)
    } else {
        with_alpha([0.55, 0.72, 1.0, 1.0], 0.55)
    };
    arena_panel(
        list,
        w * 0.5 - 72.0 * s,
        10.0 * s,
        144.0 * s,
        42.0 * s,
        clock_border,
        s,
    );
    arcade_text(
        list,
        w * 0.5,
        16.0 * s,
        if model.sudden_death || model.mode == MatchMode::Training {
            20.0 * s
        } else {
            26.0 * s
        },
        clock_col,
        [0.0, 0.0, 0.0, 0.92],
        Align::Center,
        &clock_str,
    );

    if model.mode == MatchMode::Training {
        let info = if model.training_max_combo > 0 || model.training_last_hit > 0.0 {
            format!(
                "LAST: {:.1}%  ·  BEST COMBO: {} HITS",
                model.training_last_hit, model.training_max_combo
            )
        } else {
            "PRACTICE  ·  HOLD ATK: CHARGE SMASH  ·  T RESET".to_string()
        };
        let pill_y = if w < 620.0 { 90.0 * s } else { 58.0 * s };
        let max_pw = if w < 620.0 {
            w - 32.0 * s
        } else {
            w - 140.0 * s
        };
        let pill_w = (measure(12.0 * s, &info) + 28.0 * s).min(max_pw);
        list.gradient_rect(
            w * 0.5 - pill_w * 0.5,
            pill_y,
            pill_w,
            24.0 * s,
            10.0,
            [0.10, 0.16, 0.28, 0.62],
            [0.03, 0.05, 0.10, 0.82],
            1.2,
            [0.32, 0.85, 1.0, 0.55],
        );
        list.text(
            w * 0.5,
            pill_y + 6.0 * s,
            11.5 * s,
            [0.78, 0.94, 1.0, 1.0],
            Align::Center,
            &info,
        );
    }

    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(16.0 * s, 14.0 * s, 96.0 * s, 34.0 * s),
        "PAUSE",
        13.0 * s,
        false,
        MUTED,
        UiAction::TogglePause,
    );
    let sfx_rect = if w < 620.0 {
        UiRect::new(16.0 * s, 54.0 * s, 96.0 * s, 30.0 * s)
    } else {
        UiRect::new(120.0 * s, 14.0 * s, 102.0 * s, 34.0 * s)
    };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        sfx_rect,
        if model.muted { "SFX: OFF" } else { "SFX: ON" },
        12.5 * s,
        false,
        if model.muted { MUTED } else { GOLD },
        UiAction::ToggleMute,
    );
    if model.mode == MatchMode::Training {
        let dmg_label = format!("DMG: {:.0}%", model.training_dummy_pct);
        let (reset_rect, dmg_rect) = if w < 620.0 {
            (
                UiRect::new(w - 196.0 * s, 54.0 * s, 74.0 * s, 30.0 * s),
                UiRect::new(w - 116.0 * s, 54.0 * s, 100.0 * s, 30.0 * s),
            )
        } else {
            (
                UiRect::new(w - 328.0 * s, 14.0 * s, 82.0 * s, 34.0 * s),
                UiRect::new(w - 238.0 * s, 14.0 * s, 96.0 * s, 34.0 * s),
            )
        };
        button(
            list,
            regions,
            model.cursor,
            model.time,
            reset_rect,
            "RESET",
            12.0 * s,
            false,
            P1_COL,
            UiAction::TrainingReset,
        );
        button(
            list,
            regions,
            model.cursor,
            model.time,
            dmg_rect,
            &dmg_label,
            12.0 * s,
            false,
            GOLD,
            UiAction::TrainingCycleDummyPct,
        );
    }
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(w - 134.0 * s, 14.0 * s, 118.0 * s, 34.0 * s),
        if model.show_touch_pad {
            "TOUCH ON"
        } else {
            "TOUCH"
        },
        13.0 * s,
        false,
        P1_COL,
        UiAction::ToggleTouchPad,
    );

    // 2. Off-screen pointer bubbles when a fighter ventures near blast zones.
    for (idx, f) in model.fighters.iter().enumerate() {
        if !f.is_alive() {
            continue;
        }
        let col = if idx == 0 { P1_COL } else { P2_COL };
        let pick = if idx == 0 {
            model.p1_pick
        } else {
            model.p2_pick
        };
        let head = f.body.position + Vec3::Y * 1.1;
        if let Some([sx, sy]) = project_to_screen(model.frame, w, h, head) {
            if sx < 24.0 || sx > w - 24.0 || sy < 24.0 || sy > h - 24.0 {
                let bx = sx.clamp(38.0 * s, w - 38.0 * s);
                let by = sy.clamp(68.0 * s, h - 140.0 * s);
                let danger = f.percent >= 90.0 && ((model.time * 10.0) as i32 % 2 == 0);
                let ring_col = if danger { [1.0, 0.28, 0.25, 1.0] } else { col };
                list.rounded_rect(
                    bx - 24.0 * s,
                    by - 24.0 * s,
                    48.0 * s,
                    48.0 * s,
                    24.0,
                    [0.05, 0.06, 0.12, 0.92],
                    if f.percent >= 90.0 { 3.0 } else { 2.5 },
                    ring_col,
                );
                if let Some(&tex) = model.portraits.get(pick) {
                    list.image(
                        bx - 18.0 * s,
                        by - 18.0 * s,
                        36.0 * s,
                        36.0 * s,
                        18.0,
                        0.0,
                        col,
                        tex,
                        [1.0; 4],
                    );
                }
                let pct = f.percent.round() as u32;
                list.text_shadow(
                    bx,
                    by + 26.0 * s,
                    12.5 * s,
                    percent_color(f.percent),
                    SHADOW,
                    Align::Center,
                    &format!("{pct}%"),
                );
            }
        }
    }

    // 2b. Floating 3D-projected combat popups (+%, SMASH!, SPIKE!, DODGE!, LEDGE!)
    for pop in model.popups {
        let t = (pop.age / pop.ttl.max(0.01)).clamp(0.0, 1.0);
        let alpha = (1.0 - t * t).clamp(0.0, 1.0);
        let world_p = pop.pos + Vec3::Y * (t * 1.15);
        if let Some([sx, sy]) = project_to_screen(model.frame, w, h, world_p) {
            if sx > 20.0 && sx < w - 20.0 && sy > 52.0 && sy < h - 40.0 {
                let sz = if pop.big { 24.0 * s } else { 17.0 * s };
                let col = [pop.color[0], pop.color[1], pop.color[2], alpha];
                let sh = [0.0, 0.0, 0.0, alpha * 0.88];
                list.text_shadow(sx, sy, sz, col, sh, Align::Center, &pop.text);
            }
        }
    }

    // 3. Bottom P1 & P2 arena HUD pods.
    let card_w = (310.0 * s).min(w * 0.44);
    let card_h = 96.0 * s;
    let bot_y = h - card_h - 14.0 * s;

    for idx in 0..2 {
        let f = &model.fighters[idx];
        let pick = if idx == 0 {
            model.p1_pick
        } else {
            model.p2_pick
        };
        let col = if idx == 0 { P1_COL } else { P2_COL };
        let cx = if idx == 0 {
            w * 0.28 - card_w * 0.5
        } else {
            w * 0.72 - card_w * 0.5
        };
        let hit = f.flash_timer > 0.0;
        let shake_x = if hit {
            (model.time * 110.0).sin() * 6.0 * s
        } else {
            0.0
        };
        let shake_y = if hit {
            (model.time * 140.0).cos() * 4.5 * s
        } else {
            0.0
        };
        let rx = cx + shake_x;
        let ry = bot_y + shake_y;

        let danger = f.percent >= 100.0;
        let border = if danger {
            with_alpha([1.0, 0.22, 0.28, 1.0], 0.55 + pulse(model.time, 7.0) * 0.45)
        } else if hit {
            WHITE
        } else {
            with_alpha(col, 0.85)
        };
        arena_panel(list, rx, ry, card_w, card_h, border, s);

        // Portrait with hard lane frame.
        if let Some(&tex) = model.portraits.get(pick) {
            list.image(
                rx + 10.0 * s,
                ry + 12.0 * s,
                72.0 * s,
                72.0 * s,
                4.0,
                2.0,
                col,
                tex,
                [1.0; 4],
            );
        }

        let name_x = rx + 94.0 * s;
        let role = if idx == 0 {
            "P1"
        } else {
            match model.mode {
                MatchMode::VsCpu => "CPU",
                MatchMode::Local2P => "P2",
                MatchMode::Training => "DUMMY",
            }
        };
        list.text_shadow(
            name_x,
            ry + 10.0 * s,
            14.0 * s,
            col,
            SHADOW,
            Align::Left,
            role,
        );
        list.text_shadow(
            name_x + 42.0 * s,
            ry + 10.0 * s,
            15.0 * s,
            WHITE,
            SHADOW,
            Align::Left,
            &f.spec.name.to_uppercase(),
        );

        // Stock chips
        if model.mode == MatchMode::Training {
            list.text(
                name_x,
                ry + 36.0 * s,
                12.0 * s,
                MUTED,
                Align::Left,
                "FREE PRACTICE",
            );
        } else {
            let max_orbs = if model.sudden_death {
                1
            } else {
                model.stock_count.max(f.stocks).max(1)
            };
            let orb_step = if max_orbs > 3 { 17.0 * s } else { 20.0 * s };
            let orb_sz = if max_orbs > 3 { 12.0 * s } else { 14.0 * s };
            for orb in 0..max_orbs {
                let ox = name_x + orb as f32 * orb_step;
                let oy = ry + 34.0 * s;
                if orb < f.stocks {
                    list.rounded_rect(
                        ox - 1.5 * s,
                        oy - 1.5 * s,
                        orb_sz + 3.0 * s,
                        orb_sz + 3.0 * s,
                        4.0,
                        with_alpha(col, 0.35),
                        0.0,
                        [0.0; 4],
                    );
                    list.rounded_rect(ox, oy, orb_sz, orb_sz, 3.5, col, 1.4, WHITE);
                    list.rect(
                        ox + 3.0 * s,
                        oy + 2.5 * s,
                        (orb_sz - 6.0 * s).max(2.0),
                        (orb_sz * 0.35).max(2.0),
                        [1.0, 1.0, 1.0, 0.45],
                    );
                } else {
                    list.rounded_rect(
                        ox,
                        oy,
                        orb_sz,
                        orb_sz,
                        3.5,
                        [0.06, 0.08, 0.14, 0.55],
                        1.1,
                        [0.28, 0.36, 0.48, 0.45],
                    );
                }
            }
        }

        // Shield meter under stocks when holding or recovering.
        let shield = f.shield_fraction();
        if f.is_shielding() || shield < 0.98 {
            let bar_w = 86.0 * s;
            let bar_h = 5.0 * s;
            let bx = name_x;
            let by = ry + 54.0 * s;
            list.rect(bx, by, bar_w, bar_h, [0.08, 0.12, 0.2, 0.85]);
            let fill = bar_w * shield.clamp(0.0, 1.0);
            let sh_col = if shield < 0.28 {
                [1.0, 0.3, 0.28, 1.0]
            } else {
                [0.35, 0.9, 1.0, 1.0]
            };
            list.rect(bx, by, fill, bar_h, sh_col);
        }

        // Big Smash-style damage readout — the star of the HUD.
        let pct = f.percent.round() as u32;
        let pct_str = format!("{pct}%");
        let pct_col = percent_color(f.percent);
        let pct_sz = if f.percent >= 120.0 {
            54.0 * s
        } else if f.percent >= 80.0 {
            50.0 * s
        } else {
            46.0 * s
        };
        arcade_text(
            list,
            rx + card_w - 12.0 * s,
            ry + 24.0 * s,
            pct_sz,
            pct_col,
            [0.0, 0.0, 0.0, 0.92],
            Align::Right,
            &pct_str,
        );

        // Combo banner
        if f.combo_hits >= 2 && f.combo_timer > 0.0 {
            let combo_txt = if f.combo_damage >= 0.5 {
                format!("{} HITS · {:.0}%", f.combo_hits, f.combo_damage)
            } else {
                format!("{} HIT COMBO", f.combo_hits)
            };
            let bw = (measure(13.0 * s, &combo_txt) + 28.0 * s).max(128.0 * s);
            let bx = rx + (card_w - bw) * 0.5;
            let by = ry - 30.0 * s;
            arena_panel(list, bx, by, bw, 24.0 * s, with_alpha(GOLD, 0.9), s);
            list.text_shadow(
                bx + bw * 0.5,
                by + 4.0 * s,
                13.0 * s,
                GOLD,
                SHADOW,
                Align::Center,
                &combo_txt,
            );
        }
    }

    // 4. K.O. celebratory flash — neon glass banner
    if model.ko_banner_timer > 0.0 && !model.ko_banner_text.is_empty() {
        let alpha = (model.ko_banner_timer * 2.5).min(1.0);
        let pop = 1.0 + (1.0 - alpha).powi(2) * 0.28;
        let by = h * 0.16;
        let bh = 92.0 * s * pop;
        list.gradient_rect(
            0.0,
            by,
            w,
            bh,
            0.0,
            [0.08, 0.04, 0.12, 0.58 * alpha],
            [0.0, 0.02, 0.08, 0.72 * alpha],
            0.0,
            [0.0; 4],
        );
        list.rect(0.0, by, w, 2.5 * s, with_alpha(GOLD, 0.85 * alpha));
        list.rect(0.0, by + 3.0 * s, w, 1.2 * s, with_alpha(MAGENTA, 0.45 * alpha));
        list.rect(
            0.0,
            by + bh - 2.5 * s,
            w,
            2.5 * s,
            with_alpha(P1_COL, 0.75 * alpha),
        );
        arcade_text(
            list,
            w * 0.5,
            h * 0.185,
            82.0 * s * pop,
            [GOLD[0], GOLD[1], GOLD[2], alpha],
            [0.0, 0.0, 0.0, alpha * 0.95],
            Align::Center,
            model.ko_banner_text,
        );
        energy_slash(
            list,
            w * 0.5 - 120.0 * s,
            h * 0.185 + 70.0 * s * pop,
            240.0 * s,
            26.0 * s,
            with_alpha(GOLD, alpha),
            s,
        );
    }

    // 5. Optional Touch Pad for mobile/tablet PWA users
    if model.show_touch_pad {
        let bsize = 58.0 * s;
        let pad = 16.0 * s;
        let gap = 14.0 * s;
        // Action buttons sit in three columns against the right edge.
        let col = |i: f32| w - pad - bsize * (3.0 - i) - gap * (2.0 - i);
        let hud_right_edge = w * 0.70 + card_w * 0.5;
        let pad_left_edge = col(0.0);
        let bottom = if pad_left_edge < hud_right_edge + 12.0 * s {
            bot_y - bsize - 40.0 * s
        } else {
            h - 122.0 * s
        };
        let mut add_t = |x: f32, y: f32, label: &str, col: [f32; 4], control: TouchControl| {
            let r = glass_touch(list, x, y, bsize, label, col, s);
            touch_buttons.push(TouchButton { rect: r, control });
        };
        add_t(pad, bottom - bsize * 0.5, "<", P1_COL, TouchControl::Left);
        add_t(
            pad + bsize + 12.0 * s,
            bottom - bsize * 0.5,
            ">",
            P1_COL,
            TouchControl::Right,
        );
        let top_row = bottom - bsize - 10.0 * s;
        let bottom_row = bottom + 6.0 * s;
        add_t(
            col(0.0),
            top_row,
            "GRAB",
            [0.55, 0.95, 0.72, 1.0],
            TouchControl::Grab,
        );
        add_t(col(0.0), bottom_row, "DROP", MUTED, TouchControl::Down);
        add_t(
            col(1.0),
            top_row,
            "GUARD",
            [0.35, 0.92, 1.0, 1.0],
            TouchControl::Dodge,
        );
        add_t(
            col(1.0),
            bottom_row,
            "SPEC",
            [1.0, 0.45, 0.6, 1.0],
            TouchControl::Special,
        );
        add_t(col(2.0), top_row, "JUMP", P1_COL, TouchControl::Jump);
        add_t(col(2.0), bottom_row, "ATK", GOLD, TouchControl::Attack);
    }
}

fn draw_pause(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    list.rect(0.0, 0.0, w, h, [0.0, 0.01, 0.03, 0.78]);
    // Letterbox for pause drama.
    list.rect(0.0, 0.0, w, 36.0 * s, [0.0, 0.0, 0.0, 0.88]);
    list.rect(0.0, h - 36.0 * s, w, 36.0 * s, [0.0, 0.0, 0.0, 0.88]);
    let mw = 380.0 * s;
    let mh = 460.0 * s;
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    arena_panel(
        list,
        mx,
        my,
        mw,
        mh,
        with_alpha(GOLD, 0.55 + pulse(model.time, 2.2) * 0.35),
        s,
    );
    arcade_text(
        list,
        w * 0.5,
        my + 18.0 * s,
        42.0 * s,
        GOLD,
        [0.0, 0.0, 0.0, 0.95],
        Align::Center,
        "PAUSED",
    );
    title_rule(
        list,
        mx + 48.0 * s,
        my + 62.0 * s,
        mw - 96.0 * s,
        P1_COL,
        model.time,
        s,
    );

    let bw = mw - 56.0 * s;
    let bx = mx + 28.0 * s;
    let mut by = my + 88.0 * s;
    let sound_label = if model.muted {
        "SOUND OFF"
    } else {
        "SOUND ON"
    };
    for (label, primary, action) in [
        ("RESUME", true, UiAction::Resume),
        ("REMATCH", false, UiAction::RestartMatch),
        ("SELECT FIGHTER", false, UiAction::OpenSelect),
        (sound_label, false, UiAction::ToggleMute),
        ("CONTROLS", false, UiAction::ToggleControls),
        ("MAIN MENU", false, UiAction::BackToTitle),
    ] {
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(bx, by, bw, 48.0 * s),
            label,
            17.0 * s,
            primary,
            GOLD,
            action,
        );
        by += 58.0 * s;
    }
}

fn draw_victory(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    let winner_idx = model.winner.unwrap_or(0);
    let win_col = if winner_idx == 0 { P1_COL } else { P2_COL };
    let win_spec = &model.fighters[winner_idx].spec;

    list.rect(0.0, 0.0, w, 28.0 * s, [0.0, 0.0, 0.0, 0.85]);
    arena_panel(
        list,
        w * 0.05,
        20.0 * s,
        w * 0.90,
        100.0 * s,
        with_alpha(win_col, 0.5 + pulse(model.time, 3.0) * 0.45),
        s,
    );
    arcade_text(
        list,
        w * 0.5,
        28.0 * s,
        24.0 * s,
        win_col,
        [0.0, 0.0, 0.0, 0.95],
        Align::Center,
        if winner_idx == 0 {
            "PLAYER 1 WINS"
        } else if model.p2_is_cpu() {
            "CPU WINS"
        } else {
            "PLAYER 2 WINS"
        },
    );
    arcade_text(
        list,
        w * 0.5,
        54.0 * s,
        52.0 * s,
        GOLD,
        [0.18, 0.05, 0.0, 1.0],
        Align::Center,
        &win_spec.name.to_uppercase(),
    );
    energy_slash(
        list,
        w * 0.5 - 100.0 * s,
        100.0 * s,
        200.0 * s,
        22.0 * s,
        win_col,
        s,
    );
    title_rule(
        list,
        w * 0.5 - 90.0 * s,
        108.0 * s,
        180.0 * s,
        GOLD,
        model.time,
        s,
    );

    // Match Stats Panel on left side so right/center shows winner doing victory animation!
    let narrow = w < 640.0;
    let start_x = if narrow { 16.0 * s } else { 32.0 * s };
    let sw = if narrow {
        (w - start_x * 2.0).min(360.0 * s)
    } else {
        (420.0 * s).min(w * 0.44)
    };
    let sx = start_x;
    let sy = if narrow {
        h - 84.0 * s - 284.0 * s
    } else {
        140.0 * s
    };
    let sh = 270.0 * s;
    arena_panel(
        list,
        sx,
        sy,
        sw,
        sh,
        with_alpha([0.55, 0.75, 1.0, 1.0], 0.55),
        s,
    );
    list.text(
        sx + 20.0 * s,
        sy + 18.0 * s,
        18.0 * s,
        WHITE,
        Align::Left,
        "MATCH SUMMARY",
    );
    if model.scores[0] + model.scores[1] > 0 {
        list.text(
            sx + sw - 20.0 * s,
            sy + 20.0 * s,
            15.0 * s,
            GOLD,
            Align::Right,
            &format!("SET  {} - {}", model.scores[0], model.scores[1]),
        );
    }

    for idx in 0..2 {
        let f = &model.fighters[idx];
        let col = if idx == 0 { P1_COL } else { P2_COL };
        let ry = sy + 60.0 * s + idx as f32 * 98.0 * s;
        list.gradient_rect(
            sx + 16.0 * s,
            ry,
            sw - 32.0 * s,
            84.0 * s,
            12.0,
            [0.10, 0.14, 0.24, 0.55],
            [0.03, 0.05, 0.10, 0.82],
            1.35,
            with_alpha(col, 0.75),
        );
        corner_brackets(
            list,
            sx + 20.0 * s,
            ry + 4.0 * s,
            sw - 40.0 * s,
            76.0 * s,
            with_alpha(col, 0.55),
            10.0 * s,
            1.3 * s,
        );
        list.text(
            sx + 30.0 * s,
            ry + 10.0 * s,
            18.0 * s,
            col,
            Align::Left,
            &format!(
                "{} {}",
                if idx == 0 {
                    "P1"
                } else if model.p2_is_cpu() {
                    "CPU"
                } else {
                    "P2"
                },
                f.spec.name
            ),
        );
        list.text(
            sx + 30.0 * s,
            ry + 36.0 * s,
            14.0 * s,
            WHITE,
            Align::Left,
            &format!(
                "STOCKS {}   ·   KOs {}   ·   DMG {:.0}%",
                f.stocks, f.kos, f.damage_dealt
            ),
        );
        list.text(
            sx + 30.0 * s,
            ry + 58.0 * s,
            13.0 * s,
            MUTED,
            Align::Left,
            &format!("PEAK DAMAGE  {:.0}%", f.peak_percent),
        );
    }

    let by = h - 76.0 * s;
    let gap = if narrow { 10.0 * s } else { 16.0 * s };
    let bw = ((w - start_x * 2.0 - gap * 2.0) / 3.0).min(190.0 * s);
    let btn_px = if narrow { 14.5 * s } else { 18.0 * s };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(start_x, by, bw, 52.0 * s),
        "REMATCH",
        btn_px,
        true,
        GOLD,
        UiAction::Rematch,
    );
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(start_x + bw + gap, by, bw, 52.0 * s),
        "SELECT",
        btn_px,
        false,
        P1_COL,
        UiAction::OpenSelect,
    );
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(start_x + (bw + gap) * 2.0, by, bw, 52.0 * s),
        "MAIN MENU",
        btn_px,
        false,
        MUTED,
        UiAction::BackToTitle,
    );
}

fn draw_controls_modal(
    model: &UiModel<'_>,
    s: f32,
    list: &mut UiList,
    regions: &mut Vec<HitRegion>,
) {
    let w = model.width;
    let h = model.height;
    list.rect(0.0, 0.0, w, h, [0.0, 0.01, 0.03, 0.80]);
    let stacked = w < 580.0;
    let mw = (680.0 * s).min(w - 28.0);
    let mh = if stacked {
        (612.0 * s).min(h - 28.0)
    } else {
        (522.0 * s).min(h - 40.0 * s)
    };
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    arena_panel(list, mx, my, mw, mh, with_alpha(P1_COL, 0.7), s);
    arcade_text(
        list,
        w * 0.5,
        my + 18.0 * s,
        28.0 * s,
        WHITE,
        [0.0, 0.0, 0.0, 0.92],
        Align::Center,
        "CONTROLS",
    );

    let p1_lines = [
        "A / D       Walk  ·  Shift+A/D Sprint",
        "W / S       Jump / Drop / Fast-Fall",
        "Q           Attack (Jab / Tilt / Air)",
        "E           Shield (hold) / Roll (E + dir)",
        "F           Grab (Q pummel, dir throws)",
        "R           Special (neutral / side / up / down)",
    ];
    let p2_lines = [
        "Left / Right   Walk  ·  Ctrl Sprint",
        "Up / Down      Jump / Drop / Fast-Fall",
        "K / Enter      Attack (Jab / Tilt / Air)",
        "RShift / /     Shield (hold) / Roll & Air Dodge",
        "L              Grab (K pummel, dir throws)",
        "J              Special (neutral / side / up / down)",
    ];

    let c1 = mx + 26.0 * s;
    if stacked {
        list.text(
            c1,
            my + 66.0 * s,
            16.0 * s,
            P1_COL,
            Align::Left,
            "PLAYER 1 (KEYBOARD)",
        );
        for (i, line) in p1_lines.iter().enumerate() {
            list.text(
                c1,
                my + (94.0 + i as f32 * 26.0) * s,
                13.5 * s,
                WHITE,
                Align::Left,
                line,
            );
        }
        list.text(
            c1,
            my + 252.0 * s,
            16.0 * s,
            P2_COL,
            Align::Left,
            "PLAYER 2 (2P VERSUS)",
        );
        for (i, line) in p2_lines.iter().enumerate() {
            list.text(
                c1,
                my + (280.0 + i as f32 * 26.0) * s,
                13.5 * s,
                WHITE,
                Align::Left,
                line,
            );
        }
        list.text(
            c1,
            my + 442.0 * s,
            15.0 * s,
            GOLD,
            Align::Left,
            "MOVESET & TIPS",
        );
        for (i, tip) in [
            "WASD Walk · Shift Sprint · Hold Atk: Smash · Sprint+tap Atk: Dash",
            "Tap Jump: Short Hop · Early/late aerials Autocancel · Mash out of grabs",
            "Jab×3 · Waveland · Dash dance · Pivot Grab · Down+Dodge spot",
            "Pad: Stick Move · L3 Sprint · A Jump · B Atk · X Special · Y Grab",
        ]
        .iter()
        .enumerate()
        {
            list.text(
                c1,
                my + (466.0 + i as f32 * 20.0) * s,
                12.0 * s,
                MUTED,
                Align::Left,
                tip,
            );
        }
    } else {
        let c2 = mx + mw * 0.52;
        list.text(
            c1,
            my + 78.0 * s,
            18.0 * s,
            P1_COL,
            Align::Left,
            "PLAYER 1 (KEYBOARD)",
        );
        for (i, line) in p1_lines.iter().enumerate() {
            list.text(
                c1,
                my + (112.0 + i as f32 * 30.0) * s,
                13.5 * s,
                WHITE,
                Align::Left,
                line,
            );
        }

        list.text(
            c2,
            my + 78.0 * s,
            18.0 * s,
            P2_COL,
            Align::Left,
            "PLAYER 2 (2P VERSUS)",
        );
        for (i, line) in p2_lines.iter().enumerate() {
            list.text(
                c2,
                my + (112.0 + i as f32 * 30.0) * s,
                13.5 * s,
                WHITE,
                Align::Left,
                line,
            );
        }

        list.text(
            c1,
            my + 322.0 * s,
            16.0 * s,
            GOLD,
            Align::Left,
            "MOVESET, GAMEPAD & SHORTCUTS",
        );
        for (i, tip) in [
            "WASD Walk · Shift Sprint · Hold Atk: Smash · Sprint+tap Atk: Dash",
            "Tap Jump: Short Hop · Early/late aerials Autocancel · Mash out of grabs",
            "Jab×3 · Waveland · Dash dance · Pivot Grab · Down+Dodge spot",
            "Pad: Stick Move · L3 Sprint · A Jump · B Atk · X Special · Y Grab",
        ]
        .iter()
        .enumerate()
        {
            list.text(
                c1,
                my + (350.0 + i as f32 * 24.0) * s,
                13.0 * s,
                MUTED,
                Align::Left,
                tip,
            );
        }
    }

    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(w * 0.5 - 90.0 * s, my + mh - 62.0 * s, 180.0 * s, 44.0 * s),
        "CLOSE",
        16.0 * s,
        true,
        P1_COL,
        UiAction::ToggleControls,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;
    use motor_core::{Avatar, HumanBone, Skeleton, Transform};

    fn test_avatar() -> Avatar {
        let skeleton = Skeleton::new(
            vec!["hips".into(), "head".into()],
            vec![None, Some(0)],
            vec![
                Transform {
                    translation: Vec3::Y * 0.9,
                    ..Transform::IDENTITY
                },
                Transform {
                    translation: Vec3::Y * 0.6,
                    ..Transform::IDENTITY
                },
            ],
        )
        .unwrap();
        let mut humanoid = [None; HumanBone::COUNT];
        humanoid[HumanBone::Hips.index()] = Some(0);
        humanoid[HumanBone::Head.index()] = Some(1);
        Avatar {
            name: "test".into(),
            skeleton,
            humanoid,
            faces_negative_z: false,
            joints: vec![0, 1],
            inverse_bind: vec![Mat4::IDENTITY; 2],
            vertices: Vec::new(),
            indices: Vec::new(),
            parts: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::new(0.5, 1.65, 0.5),
            springs: Vec::new(),
            collider_groups: Vec::new(),
        }
    }

    #[test]
    fn all_screens_fit_hit_regions_inside_mobile_and_desktop_viewports() {
        let av = test_avatar();
        let specs = vec![
            FighterSpec::custom("Nova".into(), "n".into()),
            FighterSpec::custom("Sophia".into(), "s".into()),
            FighterSpec::custom("Kitsaki".into(), "k".into()),
            FighterSpec::custom("Nanami".into(), "m".into()),
        ];
        let portraits = vec![UiTextureId(0); specs.len()];
        let f0 = Fighter::new(&av, specs[0].clone(), -2.0, true).unwrap();
        let f1 = Fighter::new(&av, specs[1].clone(), 2.0, false).unwrap();
        let fighters = [f0, f1];
        let stage = StageGeometry::default();
        let frame = FrameView {
            view: Mat4::IDENTITY,
            proj: Mat4::IDENTITY,
            eye: Vec3::Z * 10.0,
            time: 0.0,
            dt: 0.016,
        };
        let mut list = UiList::new();

        for (w, h) in [(360.0_f32, 640.0_f32), (428.0, 674.0), (1280.0, 720.0)] {
            for mode in [MatchMode::VsCpu, MatchMode::Local2P, MatchMode::Training] {
                for screen in [
                    Screen::Title,
                    Screen::Select,
                    Screen::Fight,
                    Screen::Pause,
                    Screen::Victory,
                ] {
                    let model = UiModel {
                        screen,
                        show_controls: false,
                        show_touch_pad: screen == Screen::Fight,
                        muted: false,
                        width: w,
                        height: h,
                        cursor: [0.0, 0.0],
                        time: 1.0,
                        specs: &specs,
                        portraits: &portraits,
                        p1_pick: 0,
                        p2_pick: 1,
                        active_slot: 0,
                        mode,
                        difficulty: Difficulty::Normal,
                        stock_count: 3,
                        sudden_death: false,
                        training_last_hit: 17.5,
                        training_max_combo: 3,
                        training_dummy_pct: 50.0,
                        intro_elapsed: 0.0,
                        match_clock: 180.0,
                        ko_banner_timer: 0.0,
                        ko_banner_text: "",
                        winner: Some(0),
                        scores: [1, 0],
                        fighters: &fighters,
                        popups: &[],
                        status_toast: Some(("LOADED CUSTOM VRM", GOLD, 2.0)),
                        frame: &frame,
                        stage: &stage,
                    };
                    let out = build_ui(&model, &|px, txt| txt.len() as f32 * px * 0.55, &mut list);
                    for (i, r) in out.regions.iter().enumerate() {
                        assert!(
                            r.rect.x >= 0.0
                                && r.rect.y >= 0.0
                                && r.rect.x + r.rect.w <= w + 0.5
                                && r.rect.y + r.rect.h <= h + 0.5,
                            "hit region out of viewport {w}x{h} ({mode:?}) on {screen:?}: {:?}",
                            r.rect
                        );
                        for (j, r2) in out.regions.iter().enumerate().skip(i + 1) {
                            let overlap_x =
                                r.rect.x < r2.rect.x + r2.rect.w && r.rect.x + r.rect.w > r2.rect.x;
                            let overlap_y =
                                r.rect.y < r2.rect.y + r2.rect.h && r.rect.y + r.rect.h > r2.rect.y;
                            assert!(
                                !(overlap_x && overlap_y),
                                "overlapping hit regions {i} ({:?}) & {j} ({:?}) in {w}x{h} ({mode:?}) on {screen:?}: {:?} vs {:?}",
                                r.action,
                                r2.action,
                                r.rect,
                                r2.rect
                            );
                        }
                    }
                    if screen != Screen::Fight {
                        assert!(out.touch_buttons.is_empty());
                        continue;
                    }
                    // Every move has a touch button, on screen and clear of the others.
                    for control in [
                        TouchControl::Left,
                        TouchControl::Right,
                        TouchControl::Jump,
                        TouchControl::Down,
                        TouchControl::Attack,
                        TouchControl::Dodge,
                        TouchControl::Special,
                        TouchControl::Grab,
                    ] {
                        let n = out
                            .touch_buttons
                            .iter()
                            .filter(|b| b.control == control)
                            .count();
                        assert_eq!(n, 1, "{control:?} button in {w}x{h}");
                    }
                    let overlaps = |a: UiRect, b: UiRect| {
                        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
                    };
                    for (i, b) in out.touch_buttons.iter().enumerate() {
                        let r = b.rect;
                        assert!(
                            r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w && r.y + r.h <= h,
                            "{:?} button out of viewport {w}x{h}: {r:?}",
                            b.control
                        );
                        for other in out.touch_buttons.iter().skip(i + 1) {
                            assert!(
                                !overlaps(r, other.rect),
                                "{:?} overlaps {:?} in {w}x{h}",
                                b.control,
                                other.control
                            );
                        }
                        for region in &out.regions {
                            assert!(
                                !overlaps(r, region.rect),
                                "{:?} covers {:?} in {w}x{h}",
                                b.control,
                                region.action
                            );
                        }
                    }
                }
            }
        }
    }
}
