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
    Queue,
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
    Online1v1,
    Online2v2,
}

impl MatchMode {
    pub fn next(self) -> Self {
        match self {
            MatchMode::VsCpu => MatchMode::Local2P,
            MatchMode::Local2P => MatchMode::Training,
            MatchMode::Training => MatchMode::Online1v1,
            MatchMode::Online1v1 => MatchMode::Online2v2,
            MatchMode::Online2v2 => MatchMode::VsCpu,
        }
    }

    pub fn is_online(self) -> bool {
        matches!(self, MatchMode::Online1v1 | MatchMode::Online2v2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    PlayVsCpu,
    Play2P,
    /// Expand / collapse the Online PVP submenu (1v1 / 2v2).
    ToggleOnlineMenu,
    Queue1v1,
    Queue2v2,
    CancelQueue,
    OpenSelect,
    PlayTraining,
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
    Jump,
    Down,
    Attack,
    /// Shield while held; tap for spot dodge / roll / air dodge.
    Dodge,
    Special,
    Grab,
    /// Hold to sprint (same as Shift).
    Sprint,
    /// Tap to slide while sprinting / dive with DROP in air (same as Ctrl).
    Slide,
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
    /// Left-side Free Fire style move stick (dynamic origin).
    pub touch_stick: Option<UiRect>,
    /// Max scroll offset for the Title menu list (0 when content fits).
    pub title_scroll_max: f32,
}

pub struct UiModel<'a> {
    pub screen: Screen,
    pub show_controls: bool,
    pub show_touch_pad: bool,
    /// Stick knob offset in -1..1 for drawing the Free Fire joystick tip.
    pub touch_stick_vec: [f32; 2],
    pub touch_stick_origin: [f32; 2],
    pub touch_stick_active: bool,
    /// Non-stick finger positions for pressed HUD feedback.
    pub touch_points: &'a [[f32; 2]],
    /// CSS safe-area insets [top, right, bottom, left] in logical pixels.
    pub safe_inset: [f32; 4],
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
    /// Seconds into the Title boot cinematic (0 = just entered engine).
    pub boot_reveal: f32,
    /// Title menu: Online PVP submenu expanded.
    pub title_online_open: bool,
    /// Title menu list scroll in pixels (wheel / drag).
    pub title_menu_scroll: f32,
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
    /// Matchmaking / lobby status line for the Queue screen.
    pub queue_status: &'a str,
    pub queue_waiting: usize,
    pub queue_need: usize,
    /// Online slot (0..) and whether this client is the room host.
    pub online_slot: u8,
    pub online_host: bool,
}

impl UiModel<'_> {
    pub fn p2_is_cpu(&self) -> bool {
        matches!(self.mode, MatchMode::VsCpu | MatchMode::Training)
    }
}

/// Player 1 lane — electric cyan.
const P1_COL: [f32; 4] = [0.18, 0.92, 1.0, 1.0];
/// Player 2 lane — hot magenta-rose.
const P2_COL: [f32; 4] = [1.0, 0.22, 0.48, 1.0];
/// Callouts, timers under pressure, primary CTAs.
const GOLD: [f32; 4] = [1.0, 0.78, 0.18, 1.0];
const WHITE: [f32; 4] = [0.98, 0.99, 1.0, 1.0];
const MUTED: [f32; 4] = [0.82, 0.90, 0.98, 1.0];
/// Frosted cyber panels — denser fills so labels stay readable over bright stages.
const PANEL_BG: [f32; 4] = [0.05, 0.08, 0.14, 0.78];
const PANEL_DARK: [f32; 4] = [0.01, 0.02, 0.06, 0.90];
const SHADOW: [f32; 4] = [0.0, 0.02, 0.08, 0.88];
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

/// Impact type with a tight dark outline (readable over bright sky / bloom).
#[expect(
    clippy::too_many_arguments,
    reason = "call sites already pass fill, outline, align and text separately"
)]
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
    let o = (px * 0.065).clamp(1.2, 5.0);
    let ink = with_alpha(
        mix_rgb(outline, [0.0, 0.0, 0.0, 1.0], 0.55),
        outline[3].max(0.85),
    );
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
        list.text(x + dx, y + dy, px, ink, align, text);
    }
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
#[expect(
    clippy::too_many_arguments,
    reason = "bracket geometry is x/y/w/h plus color, length and thickness"
)]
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
    // Top glass reflection (kept subtle so text contrast wins).
    list.rounded_rect(
        x + 5.0 * s,
        y + 3.5 * s,
        (w - 10.0 * s).max(0.0),
        (h * 0.22).min(28.0 * s),
        PANEL_R - 3.0,
        [0.88, 0.94, 1.0, 0.06],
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
    let classic = (h / 720.0).min(w / 1280.0);
    let short = w.min(h);
    // Keep phone UIs readable; short-side floor beats the ultra-small classic scale
    // that width/1280 produces on portrait handsets.
    let phone_floor = (short / 390.0) * 0.62;
    let mut s = classic.max(phone_floor);
    // Landscape phones / browser chrome: shrink so pause / victory fit the short axis.
    if h < 420.0 {
        s = s.min(h / 640.0);
    }
    s.clamp(0.48, 1.45)
}

/// Viewport chrome for responsive HUD placement (notch, home bar, phone vs desk).
#[derive(Clone, Copy)]
struct LayoutChrome {
    inset_top: f32,
    inset_bottom: f32,
    inset_left: f32,
    inset_right: f32,
    phone: bool,
    landscape: bool,
    narrow: bool,
    short: bool,
}

fn layout_chrome(w: f32, h: f32, s: f32, safe: [f32; 4]) -> LayoutChrome {
    let landscape = w > h * 1.12;
    let phone = short_side_is_phone(w, h);
    let narrow = w < 740.0;
    let short = h < 520.0;
    // Heuristic safe areas, then max with real CSS env() insets from the web probe.
    let inset_top = if phone {
        if landscape {
            (12.0 * s).max(10.0)
        } else {
            (32.0 * s).max(24.0)
        }
    } else {
        (10.0 * s).max(8.0)
    }
    .max(safe[0]);
    let inset_bottom = if phone {
        if landscape {
            (12.0 * s).max(8.0)
        } else {
            (20.0 * s).max(14.0)
        }
    } else {
        (12.0 * s).max(8.0)
    }
    .max(safe[2]);
    let side_l = if phone && landscape {
        (34.0 * s).max(24.0)
    } else if phone {
        (12.0 * s).max(8.0)
    } else {
        (14.0 * s).max(10.0)
    }
    .max(safe[3]);
    let side_r = if phone && landscape {
        (34.0 * s).max(24.0)
    } else if phone {
        (12.0 * s).max(8.0)
    } else {
        (14.0 * s).max(10.0)
    }
    .max(safe[1]);
    LayoutChrome {
        inset_top,
        inset_bottom,
        inset_left: side_l,
        inset_right: side_r,
        phone,
        landscape,
        narrow,
        short,
    }
}

/// True for phone-class viewports in portrait or landscape (not desktop / large tablets).
pub(crate) fn is_phone_viewport(w: f32, h: f32) -> bool {
    let short = w.min(h);
    let long = w.max(h);
    short <= 500.0 || (long <= 960.0 && short <= 480.0)
}

fn short_side_is_phone(w: f32, h: f32) -> bool {
    is_phone_viewport(w, h)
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
        with_alpha(
            accent,
            if over {
                0.32
            } else if primary {
                0.18
            } else {
                0.09
            },
        ),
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
                    [
                        accent[0] * 0.55 + 0.22,
                        accent[1] * 0.48 + 0.24,
                        accent[2] * 0.40 + 0.30,
                        0.82,
                    ],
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
        ([0.16, 0.24, 0.38, 0.88], [0.04, 0.07, 0.14, 0.94], 0.98)
    } else {
        ([0.08, 0.12, 0.20, 0.78], PANEL_DARK, 0.72)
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
        with_alpha(
            accent,
            if over {
                0.82
            } else if primary {
                0.42
            } else {
                0.20
            },
        ),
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

#[expect(
    clippy::too_many_arguments,
    reason = "touch chrome needs position, size, label, accent, scale and press state"
)]
fn glass_touch(
    list: &mut UiList,
    x: f32,
    y: f32,
    size: f32,
    label: &str,
    accent: [f32; 4],
    s: f32,
    pressed: bool,
) -> UiRect {
    // Hit target stays full size; only the draw rect punches in when pressed.
    let hit = UiRect::new(x, y, size, size);
    let draw = if pressed { size * 0.92 } else { size };
    let dx = x + (size - draw) * 0.5;
    let dy = y + (size - draw) * 0.5;
    let r = UiRect::new(dx, dy, draw, draw);
    let glow_a = if pressed { 0.34 } else { 0.18 };
    let fill_a = if pressed { 0.72 } else { 0.55 };
    let border_a = if pressed { 1.0 } else { 0.72 };
    list.rounded_rect(
        r.x - 3.0 * s,
        r.y - 3.0 * s,
        r.w + 6.0 * s,
        r.h + 6.0 * s,
        12.0,
        with_alpha(accent, glow_a),
        0.0,
        [0.0; 4],
    );
    list.gradient_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        10.0,
        [0.12, 0.18, 0.30, fill_a],
        [0.03, 0.05, 0.10, 0.78],
        if pressed { 2.2 } else { 1.6 },
        with_alpha(accent, border_a),
    );
    list.rounded_rect(
        r.x + 4.0 * s,
        r.y + 3.0 * s,
        (r.w - 8.0 * s).max(0.0),
        r.h * 0.38,
        8.0,
        [1.0, 1.0, 1.0, if pressed { 0.18 } else { 0.10 }],
        0.0,
        [0.0; 4],
    );
    corner_brackets(
        list,
        r.x + 3.0 * s,
        r.y + 3.0 * s,
        r.w - 6.0 * s,
        r.h - 6.0 * s,
        with_alpha(accent, if pressed { 0.95 } else { 0.7 }),
        (draw * 0.22).clamp(6.0, 12.0),
        1.4 * s,
    );
    // Scale label to the button width so "SHIELD" stays readable on small targets.
    let font_sz = if label.len() > 4 {
        (r.w * 0.22).clamp(11.0 * s, 14.5 * s)
    } else {
        (r.w * 0.28).clamp(13.0 * s, 17.0 * s)
    };
    list.text_shadow(
        r.x + r.w * 0.5,
        r.y + (r.h - font_sz * 1.05) * 0.5,
        font_sz,
        WHITE,
        with_alpha(accent, if pressed { 0.85 } else { 0.55 }),
        Align::Center,
        label,
    );
    hit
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
    let mut touch_stick = None;
    let mut title_scroll_max = 0.0;
    let s = scale_ui(model.width, model.height);

    if model.show_controls {
        draw_controls_modal(model, s, list, &mut regions);
    } else {
        match model.screen {
            Screen::Title => {
                title_scroll_max = draw_title(model, s, list, &mut regions);
            }
            Screen::Select => draw_select(model, s, measure, list, &mut regions),
            Screen::Queue => draw_queue(model, s, list, &mut regions),
            Screen::Intro => draw_intro(model, s, list),
            Screen::Fight => draw_fight(
                model,
                s,
                measure,
                list,
                &mut regions,
                &mut touch_buttons,
                &mut touch_stick,
            ),
            Screen::Pause => {
                draw_fight(
                    model,
                    s,
                    measure,
                    list,
                    &mut Vec::new(),
                    &mut Vec::new(),
                    &mut None,
                );
                draw_pause(model, s, list, &mut regions);
            }
            Screen::Victory => draw_victory(model, s, list, &mut regions),
        }
    }

    if let Some((msg, col, timer)) = model.status_toast {
        let chrome = layout_chrome(model.width, model.height, s, model.safe_inset);
        let alpha = (timer * 2.5).clamp(0.0, 1.0);
        let tw = (measure(14.5 * s, msg) + 42.0 * s).clamp(
            200.0 * s,
            model.width - chrome.inset_left - chrome.inset_right,
        );
        let tx = (model.width - tw) * 0.5;
        let ty = if model.screen == Screen::Fight {
            chrome.inset_top
                + if model.show_touch_pad || chrome.phone {
                    150.0 * s
                } else if model.mode == MatchMode::Training {
                    88.0 * s
                } else {
                    56.0 * s
                }
        } else {
            chrome.inset_top.max(16.0 * s)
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
        touch_stick,
        title_scroll_max,
    }
}

fn draw_title(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) -> f32 {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    let pad_x = (w * 0.055).max(chrome.inset_left.max(16.0));
    let card_w = (460.0 * s).min(w - pad_x - chrome.inset_right);
    let top_y = (h * 0.10).max(chrome.inset_top + 8.0);
    let title_px = if chrome.narrow { 52.0 * s } else { 68.0 * s };
    let t = model.time;
    let boot = model.boot_reveal;
    let boot_active = boot < 2.35;
    // Menu chrome fades in after the brand slam; during boot the stage is the star.
    let menu_a = ((boot - 1.35) / 0.85).clamp(0.0, 1.0);
    let brand_pop = if boot < 0.85 {
        let u = (boot / 0.85).clamp(0.0, 1.0);
        1.0 + (1.0 - u).powi(2) * 0.55
    } else {
        1.0
    };

    // Full-bleed vignette so the live 3D stage reads as an arena backdrop.
    let vig = if boot_active { 0.72 } else { 0.55 };
    list.gradient_rect(
        0.0,
        0.0,
        w,
        h * 0.42,
        0.0,
        [0.01, 0.02, 0.05, vig],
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

    if boot_active {
        // Cinematic letterbox while the crane dive settles.
        let bar = (h * 0.09).max(chrome.inset_top.max(36.0 * s));
        let bar_a = (1.0 - ((boot - 1.6) / 0.55).clamp(0.0, 1.0)) * 0.92;
        list.rect(0.0, 0.0, w, bar, [0.0, 0.0, 0.0, bar_a]);
        list.rect(0.0, h - bar, w, bar, [0.0, 0.0, 0.0, bar_a]);
        list.rect(
            0.0,
            bar - 2.0 * s,
            w,
            2.0 * s,
            with_alpha(GOLD, 0.55 * bar_a),
        );
        list.rect(0.0, h - bar, w, 2.0 * s, with_alpha(P1_COL, 0.5 * bar_a));

        // Center brand slam over the live WebGPU stage.
        let slam_y = h * 0.38;
        let slam_px = title_px * 1.35 * brand_pop;
        energy_slash(
            list,
            w * 0.5 - 130.0 * s * brand_pop,
            slam_y + slam_px * 0.55,
            260.0 * s * brand_pop,
            36.0 * s,
            P1_COL,
            s,
        );
        arcade_text(
            list,
            w * 0.5,
            slam_y - slam_px * 0.55,
            slam_px,
            WHITE,
            [0.0, 0.05, 0.18, 1.0],
            Align::Center,
            "ASTRAL",
        );
        arcade_text(
            list,
            w * 0.5,
            slam_y + slam_px * 0.35,
            slam_px,
            GOLD,
            [0.22, 0.05, 0.0, 1.0],
            Align::Center,
            "CLASH",
        );
        if boot > 0.55 {
            arcade_text(
                list,
                w * 0.5,
                slam_y + slam_px * 1.15,
                if chrome.narrow { 20.0 * s } else { 28.0 * s },
                P1_COL,
                [0.0, 0.0, 0.0, 0.95],
                Align::Center,
                "ARENA",
            );
        }
    }

    // Brand panel — angular chrome, not a soft card stack.
    let panel_h = (520.0 * s).min(h - top_y - 56.0 * s);
    let pulse_a = pulse(t, 2.4);
    if menu_a > 0.02 {
        arena_panel(
            list,
            pad_x - 18.0 * s,
            top_y - 14.0 * s,
            card_w + 36.0 * s,
            panel_h,
            with_alpha(P1_COL, (0.25 + pulse_a * 0.35) * menu_a),
            s,
        );

        // Side neon tick — HUD framing.
        list.rect(
            pad_x - 26.0 * s,
            top_y + 8.0 * s,
            3.0 * s,
            120.0 * s,
            with_alpha(P1_COL, (0.35 + pulse_a * 0.4) * menu_a),
        );
        list.rect(
            pad_x - 22.0 * s,
            top_y + 8.0 * s,
            1.5 * s,
            48.0 * s,
            with_alpha(MAGENTA, 0.45 * menu_a),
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
            title_px,
            WHITE,
            [0.0, 0.05, 0.18, 1.0],
            Align::Left,
            "ASTRAL",
        );
        arcade_text(
            list,
            pad_x,
            top_y + title_px * 0.95,
            title_px,
            GOLD,
            [0.22, 0.05, 0.0, 1.0],
            Align::Left,
            "CLASH",
        );
        arcade_text(
            list,
            pad_x,
            top_y + title_px * 1.88,
            if chrome.narrow { 22.0 * s } else { 30.0 * s },
            P1_COL,
            [0.0, 0.0, 0.0, 0.95],
            Align::Left,
            "ARENA",
        );
        let rule_y = top_y + title_px * 2.42;
        title_rule(
            list,
            pad_x,
            rule_y,
            (card_w * 0.78).min(300.0 * s),
            GOLD,
            t,
            s,
        );

        let title_sub = if chrome.narrow {
            format!(
                "{} · {} STOCKS",
                model.stage.kind.short_label().to_uppercase(),
                model.stock_count
            )
        } else {
            format!(
                "{}  ·  {} STOCKS  ·  {} ARENAS",
                model.stage.kind.name().to_uppercase(),
                model.stock_count,
                StageKind::COUNT
            )
        };
        list.text_shadow(
            pad_x,
            rule_y + 12.0 * s,
            if chrome.narrow { 13.0 * s } else { 15.0 * s },
            MUTED,
            SHADOW,
            Align::Left,
            &title_sub,
        );

        let bx = pad_x;
        let bw = card_w.min(w - pad_x - chrome.inset_right);
        let gap = if chrome.short { 7.0 * s } else { 10.0 * s };
        let btn_h = if chrome.short { 42.0 * s } else { 52.0 * s };
        let sub_h = btn_h * 0.82;
        let panel_bottom = top_y - 14.0 * s + panel_h;
        let viewport_top = rule_y + 34.0 * s;
        let viewport_bottom = (panel_bottom - 14.0 * s).max(viewport_top + 80.0 * s);
        let viewport_h = (viewport_bottom - viewport_top).max(1.0);

        // Single ONLINE entry expands into 1v1 / 2v2; list scrolls for future items.
        let online_label = if model.title_online_open {
            "ONLINE PVP  ▾"
        } else {
            "ONLINE PVP  ▸"
        };
        type TitleMenuItem = (&'static str, f32, f32, bool, [f32; 4], UiAction);
        let mut items: Vec<TitleMenuItem> = vec![(
            online_label,
            btn_h,
            17.0 * s,
            true,
            GOLD,
            UiAction::ToggleOnlineMenu,
        )];
        if model.title_online_open {
            items.push(("1V1 MATCH", sub_h, 15.0 * s, true, GOLD, UiAction::Queue1v1));
            items.push((
                "2V2 MATCH",
                sub_h,
                15.0 * s,
                true,
                [1.0, 0.55, 0.82, 1.0],
                UiAction::Queue2v2,
            ));
        }
        items.push((
            "VS CPU",
            btn_h,
            16.0 * s,
            false,
            P1_COL,
            UiAction::PlayVsCpu,
        ));
        items.push((
            "LOCAL 2P",
            btn_h,
            15.0 * s,
            false,
            [0.45, 0.95, 0.78, 1.0],
            UiAction::Play2P,
        ));
        items.push((
            "TRAINING",
            btn_h * 0.9,
            14.0 * s,
            false,
            [0.35, 0.94, 1.0, 1.0],
            UiAction::PlayTraining,
        ));
        items.push((
            "SELECT FIGHTER",
            btn_h * 0.9,
            14.0 * s,
            false,
            MUTED,
            UiAction::OpenSelect,
        ));

        let content_h: f32 = items.iter().map(|(_, h, _, _, _, _)| *h).sum::<f32>()
            + gap * (items.len().saturating_sub(1) as f32);
        let scroll_max = (content_h - viewport_h).max(0.0);
        let scroll = model.title_menu_scroll.clamp(0.0, scroll_max);

        // Soft fade masks so scrolled rows don't draw over the brand header / panel edge.
        list.gradient_rect(
            bx - 4.0 * s,
            viewport_top - 10.0 * s,
            bw + 20.0 * s,
            12.0 * s,
            0.0,
            [0.02, 0.05, 0.10, 0.55 * menu_a],
            [0.02, 0.05, 0.10, 0.0],
            0.0,
            [0.0; 4],
        );

        if menu_a > 0.55 {
            let mut y = viewport_top - scroll;
            for (label, height, font, primary, accent, action) in &items {
                let row_bottom = y + *height;
                let drawable = row_bottom > viewport_top + 1.0 && y < viewport_bottom - 1.0;
                // Only accept clicks on rows fully inside the scroll viewport.
                let hittable = y >= viewport_top - 0.5 && row_bottom <= viewport_bottom + 0.5;
                if drawable {
                    let indent = matches!(action, UiAction::Queue1v1 | UiAction::Queue2v2);
                    let row_x = if indent { bx + 18.0 * s } else { bx };
                    let row_w = if indent { bw - 18.0 * s } else { bw };
                    let mut scratch = Vec::new();
                    let hit_sink = if hittable {
                        &mut *regions
                    } else {
                        &mut scratch
                    };
                    button(
                        list,
                        hit_sink,
                        model.cursor,
                        model.time,
                        UiRect::new(row_x, y, row_w, *height),
                        label,
                        *font,
                        *primary,
                        *accent,
                        *action,
                    );
                }
                y += *height + gap;
            }
        }

        // Scrollbar when the list overflows.
        if scroll_max > 1.0 && menu_a > 0.4 {
            let track_x = bx + bw + 6.0 * s;
            let track_w = 4.0 * s;
            list.rounded_rect(
                track_x,
                viewport_top,
                track_w,
                viewport_h,
                2.0,
                with_alpha(P1_COL, 0.18 * menu_a),
                0.0,
                [0.0; 4],
            );
            let thumb_h = (viewport_h * (viewport_h / content_h)).clamp(18.0 * s, viewport_h);
            let thumb_t = if scroll_max > 0.0 {
                scroll / scroll_max
            } else {
                0.0
            };
            let thumb_y = viewport_top + (viewport_h - thumb_h) * thumb_t;
            list.rounded_rect(
                track_x,
                thumb_y,
                track_w,
                thumb_h,
                2.0,
                with_alpha(GOLD, 0.7 * menu_a),
                0.0,
                [0.0; 4],
            );
            if scroll > 1.0 {
                list.text(
                    bx + bw * 0.5,
                    viewport_top + 2.0 * s,
                    11.0 * s,
                    with_alpha(MUTED, menu_a),
                    Align::Center,
                    "▴",
                );
            }
            if scroll < scroll_max - 1.0 {
                list.text(
                    bx + bw * 0.5,
                    viewport_bottom - 16.0 * s,
                    11.0 * s,
                    with_alpha(MUTED, menu_a),
                    Align::Center,
                    "▾",
                );
            }
        }

        // Bottom match tip strip
        let tip_w = (560.0 * s).min(w - chrome.inset_left - chrome.inset_right);
        let tip_msg = if chrome.narrow {
            "ASTRAL CLASH ARENA"
        } else {
            "ASTRAL CLASH  ·  WEBGPU ARENA FIGHTER"
        };
        let tip_x = w * 0.5 - tip_w * 0.5;
        let tip_y = h - chrome.inset_bottom - 34.0 * s;
        list.rounded_rect(
            tip_x - 3.0 * s,
            tip_y - 3.0 * s,
            tip_w + 6.0 * s,
            36.0 * s,
            14.0,
            with_alpha(P1_COL, (0.12 + pulse_a * 0.10) * menu_a),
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
            with_alpha(P1_COL, (0.40 + pulse_a * 0.35) * menu_a),
        );
        corner_brackets(
            list,
            tip_x + 4.0 * s,
            tip_y + 3.0 * s,
            tip_w - 8.0 * s,
            24.0 * s,
            with_alpha(P1_COL, (0.55 + pulse_a * 0.25) * menu_a),
            10.0 * s,
            1.4 * s,
        );
        list.text(
            w * 0.5,
            tip_y + 8.0 * s,
            if chrome.narrow { 11.5 * s } else { 13.0 * s },
            MUTED,
            Align::Center,
            tip_msg,
        );
        return scroll_max;
    }
    0.0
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
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    let m = chrome.inset_left.max(16.0 * s);
    let narrow = chrome.narrow;

    // Top bar (2-row responsive on narrow mobile screens so controls never overlap the title)
    let header_h = if narrow {
        chrome.inset_top + 92.0 * s
    } else {
        chrome.inset_top + 56.0 * s
    };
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
    let head_y = chrome.inset_top.max(10.0 * s);
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(m, head_y, 106.0 * s, 38.0 * s),
        "BACK",
        15.0 * s,
        false,
        MUTED,
        UiAction::BackToTitle,
    );
    arcade_text(
        list,
        m + 122.0 * s,
        head_y + 2.0 * s,
        if narrow { 24.0 * s } else { 32.0 * s },
        WHITE,
        [0.0, 0.0, 0.0, 0.92],
        Align::Left,
        if narrow { "SELECT" } else { "SELECT FIGHTER" },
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
        MatchMode::Online1v1 => {
            if narrow {
                "ONLINE 1V1"
            } else {
                "MODE: ONLINE 1V1"
            }
        }
        MatchMode::Online2v2 => {
            if narrow {
                "ONLINE 2V2"
            } else {
                "MODE: ONLINE 2V2"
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
    let mode_y = if narrow {
        head_y + 44.0 * s
    } else {
        head_y + 2.0 * s
    };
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

    // Bottom panel sizes first so the roster can shrink instead of overlapping them.
    let fight_h = if chrome.short {
        48.0 * s
    } else if narrow {
        56.0 * s
    } else {
        68.0 * s
    };
    let panel_h = if chrome.short {
        150.0 * s
    } else if narrow {
        210.0 * s
    } else {
        224.0 * s
    };
    let panel_y = if narrow {
        h - panel_h - fight_h - chrome.inset_bottom - 12.0 * s
    } else {
        h - 252.0 * s - chrome.inset_bottom * 0.35
    };

    // Roster Cards centered in upper half (shrink hard on short landscape so panels fit).
    let count = model.specs.len();
    let gap = if narrow { 10.0 * s } else { 16.0 * s };
    let card_w = (158.0 * s)
        .min((w - m - chrome.inset_right - (count as f32 - 1.0) * gap) / count.max(1) as f32);
    let grid_y = header_h + if chrome.short { 8.0 * s } else { 16.0 * s };
    let ideal_h = if chrome.short {
        96.0 * s
    } else if narrow {
        148.0 * s
    } else {
        188.0 * s
    };
    let card_h = ideal_h.min((panel_y - grid_y - 12.0 * s).max(64.0 * s));
    let total_w = count as f32 * card_w + (count.saturating_sub(1) as f32) * gap;
    let start_x = (w - total_w) * 0.5;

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

        let p_size = (card_w - 16.0 * s).min(if chrome.short {
            (card_h - 36.0 * s).max(36.0 * s)
        } else if narrow {
            92.0 * s
        } else {
            118.0 * s
        });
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
        if py + p_size + 18.0 * s < grid_y + card_h {
            list.text_shadow(
                cx + card_w * 0.5,
                py + p_size + 4.0 * s,
                if chrome.short {
                    12.0 * s
                } else if narrow {
                    15.0 * s
                } else {
                    18.0 * s
                },
                WHITE,
                SHADOW,
                Align::Center,
                &spec.name,
            );
        }
        if !narrow && !chrome.short {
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
                    MatchMode::Online1v1 | MatchMode::Online2v2 => "P2",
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
                    MatchMode::Online1v1 | MatchMode::Online2v2 => "P2",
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
            if model.mode.is_online() {
                "YOU"
            } else {
                "P1"
            }
        } else {
            match model.mode {
                MatchMode::VsCpu => "CPU",
                MatchMode::Local2P => "P2",
                MatchMode::Training => "DUMMY",
                MatchMode::Online1v1 => "RIVAL",
                MatchMode::Online2v2 => "ENEMY",
            }
        };
        let full_tag = if slot == 0 {
            if model.mode.is_online() {
                "YOUR PILOT"
            } else {
                "PLAYER 1"
            }
        } else {
            match model.mode {
                MatchMode::VsCpu => "PLAYER 2 (CPU)",
                MatchMode::Local2P => "PLAYER 2",
                MatchMode::Training => "TRAINING DUMMY",
                MatchMode::Online1v1 => "RIVAL (ONLINE)",
                MatchMode::Online2v2 => "ENEMY TEAM",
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

        let row_y = panel_y + panel_h - 44.0 * s;
        let rnd_w = panel_w - 24.0 * s;
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(px + 12.0 * s, row_y, rnd_w, 32.0 * s),
            "RANDOM",
            12.0 * s,
            false,
            GOLD,
            UiAction::RandomFighter(slot),
        );
    }

    // Center / bottom match start CTA.
    let (fx, fy, fw) = if narrow {
        (
            m,
            h - fight_h - chrome.inset_bottom.max(10.0 * s),
            (w - m - chrome.inset_right).max(120.0),
        )
    } else {
        let fw = (w - m * 4.0 - panel_w * 2.0).clamp(180.0 * s, 280.0 * s);
        ((w - fw) * 0.5, panel_y + (panel_h - fight_h) * 0.5, fw)
    };
    let cta = if model.mode.is_online() {
        if model.mode == MatchMode::Online2v2 {
            "FIND 2V2"
        } else {
            "FIND 1V1"
        }
    } else {
        "START MATCH"
    };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(fx, fy, fw, fight_h),
        cta,
        if narrow { 20.0 * s } else { 24.0 * s },
        true,
        GOLD,
        UiAction::StartMatch,
    );
}

fn draw_queue(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    list.rect(0.0, 0.0, w, h, [0.0, 0.02, 0.05, 0.72]);
    let mw = (440.0 * s).min(w - chrome.inset_left - chrome.inset_right);
    let mh = (310.0 * s).min(h - chrome.inset_top - chrome.inset_bottom - 24.0);
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    arena_panel(
        list,
        mx,
        my,
        mw,
        mh,
        with_alpha(GOLD, 0.55 + pulse(model.time, 3.0) * 0.35),
        s,
    );
    let title = match model.mode {
        MatchMode::Online2v2 => "FINDING 2V2",
        _ => "FINDING 1V1",
    };
    arcade_text(
        list,
        w * 0.5,
        my + 22.0 * s,
        28.0 * s,
        GOLD,
        [0.0, 0.0, 0.0, 0.95],
        Align::Center,
        title,
    );
    let dots = match ((model.time * 2.4) as usize) % 4 {
        0 => "",
        1 => ".",
        2 => "..",
        _ => "...",
    };
    list.text(
        w * 0.5,
        my + 68.0 * s,
        15.0 * s,
        WHITE,
        Align::Center,
        &format!("{}{}", model.queue_status, dots),
    );
    let need = model.queue_need.max(2);
    let waiting = model.queue_waiting.min(need);
    let bar_w = mw - 64.0 * s;
    let fill = (waiting as f32 / need as f32).clamp(0.06, 1.0);
    list.rect(
        mx + 32.0 * s,
        my + 108.0 * s,
        bar_w,
        14.0 * s,
        [0.08, 0.1, 0.16, 0.9],
    );
    list.rect(
        mx + 32.0 * s,
        my + 108.0 * s,
        bar_w * fill,
        14.0 * s,
        with_alpha(P1_COL, 0.85),
    );
    // Slot pip row — LoL-style lobby fill.
    let pip = 14.0 * s;
    let gap = 10.0 * s;
    let row_w = need as f32 * pip + (need.saturating_sub(1) as f32) * gap;
    let mut px = w * 0.5 - row_w * 0.5;
    let py = my + 140.0 * s;
    for i in 0..need {
        let filled = i < waiting;
        let col = if filled {
            if model.mode == MatchMode::Online2v2 && i >= 2 {
                P2_COL
            } else {
                P1_COL
            }
        } else {
            [0.18, 0.22, 0.30, 0.95]
        };
        list.rounded_rect(px, py, pip, pip, pip * 0.5, col, 0.0, [0.0; 4]);
        if filled {
            list.rounded_rect(
                px + 3.0 * s,
                py + 3.0 * s,
                pip - 6.0 * s,
                pip - 6.0 * s,
                (pip - 6.0 * s) * 0.5,
                WHITE,
                0.0,
                [0.0; 4],
            );
        }
        px += pip + gap;
    }
    list.text(
        w * 0.5,
        my + 168.0 * s,
        14.0 * s,
        MUTED,
        Align::Center,
        &format!("LOBBY  {waiting} / {need}"),
    );
    list.text(
        w * 0.5,
        my + 196.0 * s,
        12.5 * s,
        MUTED,
        Align::Center,
        if model.mode == MatchMode::Online2v2 {
            "4 pilots · duo share per team — same queue locks the match"
        } else {
            "Stay here — next 1V1 queue joins you instantly"
        },
    );
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(mx + 40.0 * s, my + mh - 64.0 * s, mw - 80.0 * s, 44.0 * s),
        "CANCEL",
        16.0 * s,
        false,
        MUTED,
        UiAction::CancelQueue,
    );
}

fn draw_intro(model: &UiModel<'_>, s: f32, list: &mut UiList) {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    let t = model.intro_elapsed;

    // Cinematic letterbox for the match callout.
    let bar_h = if chrome.short {
        chrome.inset_top.max(36.0 * s)
    } else {
        (58.0 * s).max(chrome.inset_top)
    };
    list.rect(0.0, 0.0, w, bar_h, [0.0, 0.0, 0.0, 0.9]);
    list.rect(0.0, h - bar_h, w, bar_h, [0.0, 0.0, 0.0, 0.9]);
    list.rect(0.0, bar_h - 2.0 * s, w, 2.0 * s, with_alpha(GOLD, 0.55));
    list.rect(0.0, h - bar_h, w, 2.0 * s, with_alpha(P1_COL, 0.55));

    if t < 1.55 {
        let slide = (1.0 - (t / 0.35).min(1.0)).powi(3);
        let card_w = if chrome.narrow {
            ((w - chrome.inset_left - chrome.inset_right - 16.0 * s) * 0.48).min(220.0 * s)
        } else {
            (310.0 * s).min(w * 0.38)
        };
        let card_h = if chrome.short { 72.0 * s } else { 96.0 * s };
        let y = h * 0.5 - card_h * 0.5;
        let left_x = chrome.inset_left.max(10.0) - slide * 280.0 * s;
        let right_x = (w - chrome.inset_right - card_w).min(w - card_w - 10.0) + slide * 280.0 * s;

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
                    MatchMode::Online1v1 | MatchMode::Online2v2 => "PLAYER 2",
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
    touch_stick: &mut Option<UiRect>,
) {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    // Free Fire style: keep the bottom clear for the stick when the touch HUD is up.
    let pods_on_top = model.show_touch_pad || chrome.phone;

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
    let bar_y = chrome.inset_top;
    let clock_w = if chrome.narrow { 120.0 * s } else { 144.0 * s };
    arena_panel(
        list,
        w * 0.5 - clock_w * 0.5,
        bar_y,
        clock_w,
        40.0 * s,
        clock_border,
        s,
    );
    arcade_text(
        list,
        w * 0.5,
        bar_y + 6.0 * s,
        if model.sudden_death || model.mode == MatchMode::Training {
            18.0 * s
        } else if chrome.narrow {
            22.0 * s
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
        } else if chrome.narrow {
            "PRACTICE  ·  HOLD ATK TO CHARGE".to_string()
        } else {
            "PRACTICE  ·  HOLD ATK: CHARGE SMASH  ·  T RESET".to_string()
        };
        let pill_y = bar_y
            + if chrome.narrow || pods_on_top {
                88.0 * s
            } else {
                48.0 * s
            };
        let max_pw = w - chrome.inset_left - chrome.inset_right - 8.0 * s;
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
    } else if model.mode.is_online() {
        let info = if model.online_host {
            if model.mode == MatchMode::Online2v2 {
                "ONLINE 2V2  ·  HOST"
            } else {
                "ONLINE 1V1  ·  HOST"
            }
        } else if model.mode == MatchMode::Online2v2 {
            "ONLINE 2V2  ·  LINKED"
        } else {
            "ONLINE 1V1  ·  LINKED"
        };
        let pill_y = bar_y
            + if chrome.narrow || pods_on_top {
                88.0 * s
            } else {
                48.0 * s
            };
        let max_pw = w - chrome.inset_left - chrome.inset_right - 8.0 * s;
        let pill_w = (measure(12.0 * s, info) + 28.0 * s).min(max_pw);
        list.gradient_rect(
            w * 0.5 - pill_w * 0.5,
            pill_y,
            pill_w,
            24.0 * s,
            10.0,
            [0.12, 0.10, 0.22, 0.62],
            [0.04, 0.03, 0.08, 0.82],
            1.2,
            with_alpha(GOLD, 0.55),
        );
        list.text(
            w * 0.5,
            pill_y + 6.0 * s,
            11.5 * s,
            [1.0, 0.90, 0.55, 1.0],
            Align::Center,
            info,
        );
    }

    let pause_w = if chrome.narrow { 84.0 * s } else { 96.0 * s };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(chrome.inset_left, bar_y + 2.0 * s, pause_w, 34.0 * s),
        "PAUSE",
        13.0 * s,
        false,
        MUTED,
        UiAction::TogglePause,
    );
    let sfx_rect = if chrome.narrow {
        UiRect::new(chrome.inset_left, bar_y + 40.0 * s, pause_w, 28.0 * s)
    } else {
        UiRect::new(
            chrome.inset_left + pause_w + 8.0 * s,
            bar_y + 2.0 * s,
            102.0 * s,
            34.0 * s,
        )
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
        let (reset_rect, dmg_rect) = if chrome.narrow {
            (
                UiRect::new(
                    w - chrome.inset_right - 178.0 * s,
                    bar_y + 40.0 * s,
                    70.0 * s,
                    28.0 * s,
                ),
                UiRect::new(
                    w - chrome.inset_right - 102.0 * s,
                    bar_y + 40.0 * s,
                    102.0 * s,
                    28.0 * s,
                ),
            )
        } else {
            (
                UiRect::new(
                    w - chrome.inset_right - 320.0 * s,
                    bar_y + 2.0 * s,
                    82.0 * s,
                    34.0 * s,
                ),
                UiRect::new(
                    w - chrome.inset_right - 230.0 * s,
                    bar_y + 2.0 * s,
                    96.0 * s,
                    34.0 * s,
                ),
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
    // Manual TOUCH toggle only on phones — desktop never shows the cluster.
    if chrome.phone {
        let touch_w = if chrome.narrow { 100.0 * s } else { 118.0 * s };
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(
                w - chrome.inset_right - touch_w,
                bar_y + 2.0 * s,
                touch_w,
                34.0 * s,
            ),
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
    }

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
                let top_pad = if pods_on_top {
                    chrome.inset_top + 160.0 * s
                } else {
                    chrome.inset_top + 68.0 * s
                };
                let bot_pad = if model.show_touch_pad {
                    h - chrome.inset_bottom - 170.0 * s
                } else {
                    h - chrome.inset_bottom - 120.0 * s
                };
                let bx = sx.clamp(
                    chrome.inset_left + 28.0 * s,
                    w - chrome.inset_right - 28.0 * s,
                );
                let by = sy.clamp(top_pad, bot_pad.max(top_pad + 24.0));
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

    // 3. P1 & P2 damage pods — top corners on mobile/touch so the stick keeps the bottom.
    let (card_w, card_h, pod_y) = if pods_on_top {
        let cw = if chrome.landscape {
            (210.0 * s).min(w * 0.34)
        } else {
            (200.0 * s).min((w - chrome.inset_left - chrome.inset_right) * 0.46)
        };
        let ch = if chrome.landscape { 64.0 * s } else { 72.0 * s };
        let py = chrome.inset_top + if chrome.narrow { 76.0 * s } else { 52.0 * s };
        (cw, ch, py)
    } else {
        let cw = (310.0 * s).min(w * 0.44);
        let ch = 96.0 * s;
        (cw, ch, h - ch - chrome.inset_bottom)
    };

    for idx in 0..2 {
        let f = &model.fighters[idx];
        let pick = if idx == 0 {
            model.p1_pick
        } else {
            model.p2_pick
        };
        let col = if idx == 0 { P1_COL } else { P2_COL };
        let cx = if pods_on_top {
            if idx == 0 {
                chrome.inset_left
            } else {
                w - chrome.inset_right - card_w
            }
        } else if idx == 0 {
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
        let ry = pod_y + shake_y;

        let danger = f.percent >= 100.0;
        let border = if danger {
            with_alpha([1.0, 0.22, 0.28, 1.0], 0.55 + pulse(model.time, 7.0) * 0.45)
        } else if hit {
            WHITE
        } else {
            with_alpha(col, 0.85)
        };
        arena_panel(list, rx, ry, card_w, card_h, border, s);

        let portrait = if pods_on_top {
            (card_h - 16.0 * s).clamp(40.0 * s, 56.0 * s)
        } else {
            72.0 * s
        };
        if let Some(&tex) = model.portraits.get(pick) {
            list.image(
                rx + 8.0 * s,
                ry + (card_h - portrait) * 0.5,
                portrait,
                portrait,
                4.0,
                2.0,
                col,
                tex,
                [1.0; 4],
            );
        }

        let name_x = rx + portrait + 14.0 * s;
        let role = if idx == 0 {
            if model.mode.is_online() {
                // Body 0 is "your" side for host/slot0; guests still see left HUD as YOU
                // when their team maps to fighter 0.
                let you_on_left = match model.mode {
                    MatchMode::Online2v2 => model.online_slot < 2,
                    _ => model.online_slot == 0,
                };
                if you_on_left {
                    "YOU"
                } else {
                    "RIVAL"
                }
            } else {
                "P1"
            }
        } else {
            match model.mode {
                MatchMode::VsCpu => "CPU",
                MatchMode::Local2P => "P2",
                MatchMode::Training => "DUMMY",
                MatchMode::Online1v1 | MatchMode::Online2v2 => {
                    let you_on_left = match model.mode {
                        MatchMode::Online2v2 => model.online_slot < 2,
                        _ => model.online_slot == 0,
                    };
                    if you_on_left {
                        "RIVAL"
                    } else {
                        "YOU"
                    }
                }
            }
        };
        list.text_shadow(
            name_x,
            ry + 8.0 * s,
            if pods_on_top { 12.0 * s } else { 14.0 * s },
            col,
            SHADOW,
            Align::Left,
            role,
        );
        if !pods_on_top || card_w > 170.0 * s {
            list.text_shadow(
                name_x + 36.0 * s,
                ry + 8.0 * s,
                if pods_on_top { 13.0 * s } else { 15.0 * s },
                WHITE,
                SHADOW,
                Align::Left,
                &f.spec.name.to_uppercase(),
            );
        }

        // Stock chips
        if model.mode == MatchMode::Training {
            list.text(
                name_x,
                ry + if pods_on_top { 28.0 * s } else { 36.0 * s },
                11.0 * s,
                MUTED,
                Align::Left,
                if pods_on_top {
                    "PRACTICE"
                } else {
                    "FREE PRACTICE"
                },
            );
        } else {
            let max_orbs = if model.sudden_death {
                1
            } else {
                model.stock_count.max(f.stocks).max(1)
            };
            let orb_step = if max_orbs > 3 || pods_on_top {
                15.0 * s
            } else {
                20.0 * s
            };
            let orb_sz = if max_orbs > 3 || pods_on_top {
                11.0 * s
            } else {
                14.0 * s
            };
            for orb in 0..max_orbs {
                let ox = name_x + orb as f32 * orb_step;
                let oy = ry + if pods_on_top { 28.0 * s } else { 34.0 * s };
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
            let bar_w = if pods_on_top { 64.0 * s } else { 86.0 * s };
            let bar_h = 5.0 * s;
            let bx = name_x;
            let by = ry + if pods_on_top { 46.0 * s } else { 54.0 * s };
            list.rect(bx, by, bar_w, bar_h, [0.08, 0.12, 0.2, 0.85]);
            let fill = bar_w * shield.clamp(0.0, 1.0);
            let sh_col = if shield < 0.28 {
                [1.0, 0.3, 0.28, 1.0]
            } else {
                [0.35, 0.9, 1.0, 1.0]
            };
            list.rect(bx, by, fill, bar_h, sh_col);
        }

        // Smash-style damage readout.
        let pct = f.percent.round() as u32;
        let pct_str = format!("{pct}%");
        let pct_col = percent_color(f.percent);
        let pct_sz = if pods_on_top {
            if f.percent >= 100.0 {
                34.0 * s
            } else {
                30.0 * s
            }
        } else if f.percent >= 120.0 {
            54.0 * s
        } else if f.percent >= 80.0 {
            50.0 * s
        } else {
            46.0 * s
        };
        arcade_text(
            list,
            rx + card_w - 10.0 * s,
            ry + if pods_on_top { 18.0 * s } else { 24.0 * s },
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
            let bw = (measure(12.0 * s, &combo_txt) + 24.0 * s)
                .max(110.0 * s)
                .min(card_w);
            let bx = rx + (card_w - bw) * 0.5;
            let by = if pods_on_top {
                ry + card_h + 4.0 * s
            } else {
                ry - 30.0 * s
            };
            arena_panel(list, bx, by, bw, 22.0 * s, with_alpha(GOLD, 0.9), s);
            list.text_shadow(
                bx + bw * 0.5,
                by + 4.0 * s,
                12.0 * s,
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
        list.rect(
            0.0,
            by + 3.0 * s,
            w,
            1.2 * s,
            with_alpha(MAGENTA, 0.45 * alpha),
        );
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

    // 5. Free Fire / COD Mobile HUD: left move stick + right action cluster.
    if model.show_touch_pad {
        draw_mobile_battle_hud(model, s, chrome, list, touch_buttons, touch_stick);
    }
}

/// Virtual joystick (left) + thumb action ring (right), Free Fire / COD Mobile layout.
fn draw_mobile_battle_hud(
    model: &UiModel<'_>,
    s: f32,
    chrome: LayoutChrome,
    list: &mut UiList,
    touch_buttons: &mut Vec<TouchButton>,
    touch_stick: &mut Option<UiRect>,
) {
    let w = model.width;
    let h = model.height;
    let short = w.min(h);
    // Landscape phones get a flatter stick so the action cluster still fits.
    let stick_d = if chrome.landscape {
        (h * 0.52).clamp(110.0 * s, 150.0 * s)
    } else {
        (short * 0.36).clamp(130.0 * s, 200.0 * s)
    };
    let pad_l = chrome.inset_left.max(8.0);
    let pad_r = chrome.inset_right.max(8.0);
    let pad_b = chrome.inset_bottom.max(8.0);
    let zone_w = (stick_d + pad_l).min(w * 0.44);
    let zone_h = (stick_d + pad_b * 0.35).min(h * if chrome.landscape { 0.58 } else { 0.40 });
    let stick_zone = UiRect::new(0.0, h - zone_h, zone_w, zone_h);
    *touch_stick = Some(stick_zone);

    // Stick visual: translucent ring + live knob (dynamic origin while held).
    let base_cx = if model.touch_stick_active {
        model.touch_stick_origin[0]
    } else {
        stick_zone.x + stick_zone.w * 0.52
    };
    let base_cy = if model.touch_stick_active {
        model.touch_stick_origin[1]
    } else {
        stick_zone.y + stick_zone.h * 0.52
    };
    let ring = stick_d * 0.40;
    let ring_alpha = if model.touch_stick_active { 0.42 } else { 0.28 };
    list.rounded_rect(
        base_cx - ring,
        base_cy - ring,
        ring * 2.0,
        ring * 2.0,
        ring,
        [0.08, 0.14, 0.22, ring_alpha],
        2.0 * s,
        with_alpha(P1_COL, 0.55),
    );
    list.rounded_rect(
        base_cx - ring * 0.92,
        base_cy - ring * 0.92,
        ring * 1.84,
        ring * 1.84,
        ring * 0.92,
        [0.02, 0.04, 0.08, 0.18],
        0.0,
        [0.0; 4],
    );
    let knob_r = stick_d * 0.13;
    let knob_x = base_cx + model.touch_stick_vec[0] * ring * 0.72;
    let knob_y = base_cy + model.touch_stick_vec[1] * ring * 0.72;
    list.rounded_rect(
        knob_x - knob_r,
        knob_y - knob_r,
        knob_r * 2.0,
        knob_r * 2.0,
        knob_r,
        [0.35, 0.85, 1.0, 0.55],
        1.5 * s,
        [1.0, 1.0, 1.0, 0.75],
    );

    // Right action cluster — WCAG-ish 44px+ targets, tighter in landscape.
    let atk = if chrome.landscape {
        (h * 0.26).clamp(56.0 * s, 72.0 * s)
    } else {
        (short * 0.15).clamp(64.0 * s, 92.0 * s)
    };
    let mid = atk * 0.70;
    let sm = (atk * 0.56).max(44.0 * s);
    let gap = (8.0 * s).max(8.0);
    let atk_x = w - pad_r - atk;
    let atk_y = h - pad_b - atk;

    let mut add = |x: f32, y: f32, size: f32, label: &str, col: [f32; 4], control: TouchControl| {
        let hit = UiRect::new(x, y, size, size);
        let pressed = model.touch_points.iter().any(|p| hit.contains(p[0], p[1]));
        let r = glass_touch(list, x, y, size, label, col, s, pressed);
        touch_buttons.push(TouchButton { rect: r, control });
    };

    add(atk_x, atk_y, atk, "ATK", GOLD, TouchControl::Attack);
    let jump_x = atk_x + (atk - mid) * 0.5;
    let jump_y = atk_y - mid - gap;
    add(jump_x, jump_y, mid, "JUMP", P1_COL, TouchControl::Jump);
    let drop_x = atk_x - sm - gap;
    let drop_y = atk_y + (atk - sm) * 0.62;
    add(drop_x, drop_y, sm, "DROP", MUTED, TouchControl::Down);
    let shield_x = drop_x;
    let shield_y = drop_y - sm - gap;
    add(
        shield_x,
        shield_y,
        sm,
        "SHIELD",
        [0.35, 0.92, 1.0, 1.0],
        TouchControl::Dodge,
    );
    add(
        shield_x - sm - gap,
        shield_y,
        sm,
        "SPEC",
        [1.0, 0.45, 0.6, 1.0],
        TouchControl::Special,
    );
    add(
        jump_x + (mid - sm) * 0.5,
        jump_y - sm - gap,
        sm,
        "GRAB",
        [0.55, 0.95, 0.72, 1.0],
        TouchControl::Grab,
    );
    // RUN/SLIDE sit just right of the stick, never overlapping the action cluster.
    let run_s = if chrome.landscape {
        (sm * 0.85).max(40.0 * s)
    } else {
        sm * 0.92
    };
    let cluster_left = shield_x - sm - gap;
    let run_x = (stick_zone.x + stick_zone.w + gap)
        .max(pad_l)
        .min((cluster_left - run_s - gap).max(pad_l));
    let run_y = h - pad_b - run_s;
    add(
        run_x,
        run_y,
        run_s,
        "RUN",
        [0.45, 0.85, 1.0, 1.0],
        TouchControl::Sprint,
    );
    add(
        run_x,
        run_y - run_s - gap,
        run_s,
        "SLIDE",
        [1.0, 0.72, 0.35, 1.0],
        TouchControl::Slide,
    );
}

fn draw_pause(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    list.rect(0.0, 0.0, w, h, [0.0, 0.01, 0.03, 0.78]);
    let letter = (28.0 * s).min(chrome.inset_top.max(16.0));
    list.rect(0.0, 0.0, w, letter, [0.0, 0.0, 0.0, 0.88]);
    list.rect(0.0, h - letter, w, letter, [0.0, 0.0, 0.0, 0.88]);
    let mw = (380.0 * s).min(w - chrome.inset_left - chrome.inset_right);
    let actions = 6usize;
    let btn_h = if chrome.short { 40.0 * s } else { 48.0 * s };
    let gap = if chrome.short { 8.0 * s } else { 10.0 * s };
    let head = if chrome.short { 64.0 * s } else { 88.0 * s };
    let needed = head + actions as f32 * btn_h + (actions as f32 - 1.0) * gap + 28.0 * s;
    let mh = needed.min(h - chrome.inset_top - chrome.inset_bottom - 8.0);
    let mx = (w - mw) * 0.5;
    let my = ((h - mh) * 0.5).max(chrome.inset_top);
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
        my + 14.0 * s,
        if chrome.short { 32.0 * s } else { 42.0 * s },
        GOLD,
        [0.0, 0.0, 0.0, 0.95],
        Align::Center,
        "PAUSED",
    );
    title_rule(
        list,
        mx + 48.0 * s,
        my + if chrome.short { 46.0 * s } else { 62.0 * s },
        mw - 96.0 * s,
        P1_COL,
        model.time,
        s,
    );

    let bw = mw - 56.0 * s;
    let bx = mx + 28.0 * s;
    let mut by = my + head;
    let sound_label = if model.muted { "SOUND OFF" } else { "SOUND ON" };
    for (label, primary, action) in [
        ("RESUME", true, UiAction::Resume),
        ("REMATCH", false, UiAction::RestartMatch),
        ("SELECT FIGHTER", false, UiAction::OpenSelect),
        (sound_label, false, UiAction::ToggleMute),
        ("CONTROLS", false, UiAction::ToggleControls),
        ("MAIN MENU", false, UiAction::BackToTitle),
    ] {
        if by + btn_h > my + mh - 10.0 * s {
            break;
        }
        button(
            list,
            regions,
            model.cursor,
            model.time,
            UiRect::new(bx, by, bw, btn_h),
            label,
            if chrome.short { 15.0 * s } else { 17.0 * s },
            primary,
            GOLD,
            action,
        );
        by += btn_h + gap;
    }
}

fn victory_title(model: &UiModel<'_>, winner_idx: usize) -> &'static str {
    if model.mode.is_online() {
        let you = match model.mode {
            MatchMode::Online2v2 => model.online_slot < 2,
            _ => model.online_slot == 0,
        };
        let local_side = if you { 0 } else { 1 };
        return if winner_idx == local_side {
            "YOU WIN"
        } else {
            "RIVAL WINS"
        };
    }
    if winner_idx == 0 {
        "PLAYER 1 WINS"
    } else if model.p2_is_cpu() {
        "CPU WINS"
    } else {
        "PLAYER 2 WINS"
    }
}

fn draw_victory(model: &UiModel<'_>, s: f32, list: &mut UiList, regions: &mut Vec<HitRegion>) {
    let w = model.width;
    let h = model.height;
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    let winner_idx = model.winner.unwrap_or(0);
    let win_col = if winner_idx == 0 { P1_COL } else { P2_COL };
    let win_spec = &model.fighters[winner_idx].spec;

    list.rect(
        0.0,
        0.0,
        w,
        chrome.inset_top.max(20.0 * s),
        [0.0, 0.0, 0.0, 0.85],
    );
    let banner_y = chrome.inset_top.max(12.0 * s);
    let banner_h = if chrome.short { 72.0 * s } else { 100.0 * s };
    arena_panel(
        list,
        chrome.inset_left,
        banner_y,
        w - chrome.inset_left - chrome.inset_right,
        banner_h,
        with_alpha(win_col, 0.5 + pulse(model.time, 3.0) * 0.45),
        s,
    );
    arcade_text(
        list,
        w * 0.5,
        banner_y + 8.0 * s,
        if chrome.narrow { 18.0 * s } else { 24.0 * s },
        win_col,
        [0.0, 0.0, 0.0, 0.95],
        Align::Center,
        victory_title(model, winner_idx),
    );
    arcade_text(
        list,
        w * 0.5,
        banner_y + if chrome.short { 30.0 * s } else { 36.0 * s },
        if chrome.short { 36.0 * s } else { 52.0 * s },
        GOLD,
        [0.18, 0.05, 0.0, 1.0],
        Align::Center,
        &win_spec.name.to_uppercase(),
    );
    if !chrome.short {
        energy_slash(
            list,
            w * 0.5 - 100.0 * s,
            banner_y + banner_h - 18.0 * s,
            200.0 * s,
            22.0 * s,
            win_col,
            s,
        );
        title_rule(
            list,
            w * 0.5 - 90.0 * s,
            banner_y + banner_h - 10.0 * s,
            180.0 * s,
            GOLD,
            model.time,
            s,
        );
    }

    // Match Stats Panel on left side so right/center shows winner doing victory animation!
    let narrow = chrome.narrow || chrome.short;
    let start_x = chrome.inset_left.max(12.0 * s);
    let sw = if narrow {
        (w - start_x - chrome.inset_right).min(360.0 * s)
    } else {
        (420.0 * s).min(w * 0.44)
    };
    let sx = start_x;
    let btn_row_h = 52.0 * s + chrome.inset_bottom;
    let sh = if chrome.short {
        (h - banner_y - banner_h - btn_row_h - 24.0 * s).clamp(150.0 * s, 220.0 * s)
    } else {
        270.0 * s
    };
    let sy = if narrow {
        h - btn_row_h - sh - 12.0 * s
    } else {
        banner_y + banner_h + 20.0 * s
    };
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

    let by = h - chrome.inset_bottom - 56.0 * s;
    let gap = if narrow { 8.0 * s } else { 16.0 * s };
    let usable = w - start_x - chrome.inset_right;
    let bw = ((usable - gap * 2.0) / 3.0).min(190.0 * s).max(72.0);
    let btn_px = if narrow { 13.5 * s } else { 18.0 * s };
    let btn_h = if chrome.short { 46.0 * s } else { 52.0 * s };
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(start_x, by, bw, btn_h),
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
        UiRect::new(start_x + bw + gap, by, bw, btn_h),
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
        UiRect::new(start_x + (bw + gap) * 2.0, by, bw, btn_h),
        if narrow { "MENU" } else { "MAIN MENU" },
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
    let chrome = layout_chrome(w, h, s, model.safe_inset);
    list.rect(0.0, 0.0, w, h, [0.0, 0.01, 0.03, 0.80]);
    let stacked = chrome.narrow || chrome.short;
    let mw = (680.0 * s).min(w - chrome.inset_left - chrome.inset_right);
    let close_h = if chrome.short { 40.0 * s } else { 44.0 * s };
    let mh = if stacked {
        (if chrome.short { 420.0 * s } else { 612.0 * s })
            .min(h - chrome.inset_top - chrome.inset_bottom - 8.0)
    } else {
        (522.0 * s).min(h - chrome.inset_top - chrome.inset_bottom - 16.0)
    };
    let mx = (w - mw) * 0.5;
    let my = ((h - mh) * 0.5).max(chrome.inset_top);
    arena_panel(list, mx, my, mw, mh, with_alpha(P1_COL, 0.7), s);
    arcade_text(
        list,
        w * 0.5,
        my + 14.0 * s,
        if chrome.short { 22.0 * s } else { 28.0 * s },
        WHITE,
        [0.0, 0.0, 0.0, 0.92],
        Align::Center,
        "CONTROLS",
    );

    let p1_lines: &[&str] = if chrome.short {
        &[
            "WASD Walk · Shift Sprint · Ctrl Slide",
            "E Shield · release E before a hit = Parry",
            "S+Ctrl Dive · F Grab · R Spec · Hold ATK jab",
        ]
    } else {
        &[
            "A / D       Walk  ·  Shift+A/D Sprint",
            "Ctrl        Slide (sprint) · jump-cancel · S+Ctrl Dive",
            "W / S / Q   Climb / Drop / Ledge attack while hanging",
            "E           Shield (hold) / Roll (E + dir)",
            "E release   Perfect Shield / Parry (~5f before hit)",
            "F / R       Grab  ·  Special (dir picks move)",
            "Pad         L3 Sprint · R3 Slide · R3+Down Dive",
            "Touch       RUN + SLIDE  ·  DROP+SLIDE = Dive",
        ]
    };
    let p2_lines: &[&str] = if chrome.short {
        &[
            "Arrows move · Ctrl Sprint · . Slide",
            "K/Enter Atk · RShift Shield · L Grab · J Spec",
        ]
    } else {
        &[
            "Left / Right   Walk  ·  Ctrl Sprint",
            ". (Period)      Slide (sprint)  ·  Down+. Dive",
            "Up / Down      Jump / Drop / Fast-Fall / Ledge climb",
            "K / Enter      Attack (Jab / Tilt / Air)",
            "RShift / /     Shield (hold) / Roll & Air Dodge",
            "Shield release Perfect Shield / Parry (~5f before hit)",
            "L / J          Grab  ·  Special (dir picks move)",
        ]
    };
    let tips: &[&str] = if chrome.short {
        &[
            "Hold ATK+stick: charge smash · Tap Jump: short hop",
            "Release shield just before a hit = Parry · Jab mash combo",
        ]
    } else {
        &[
            "WASD Walk · Shift Sprint · Ctrl Slide · S+Ctrl Dive · Hold Atk: Smash",
            "Release shield ~5 frames before impact: Perfect Shield (Parry)",
            "Parry freezes them and skips shield-drop lag — punish immediately",
            "Tap Jump: Short Hop · Jab mash combo · Mash out of grabs",
            "Pad: Stick Move · L3 Sprint · A Jump · B Atk · X Special · Y Grab",
        ]
    };

    let c1 = mx + 22.0 * s;
    let line_px = if chrome.short { 12.0 * s } else { 13.5 * s };
    let line_step = if chrome.short { 20.0 * s } else { 26.0 * s };
    if stacked {
        let mut y = my + if chrome.short { 48.0 * s } else { 66.0 * s };
        list.text(c1, y, 15.0 * s, P1_COL, Align::Left, "PLAYER 1");
        y += 22.0 * s;
        for line in p1_lines {
            if y + line_step > my + mh - close_h - 20.0 * s {
                break;
            }
            list.text(c1, y, line_px, WHITE, Align::Left, line);
            y += line_step;
        }
        y += 8.0 * s;
        list.text(c1, y, 15.0 * s, P2_COL, Align::Left, "PLAYER 2");
        y += 22.0 * s;
        for line in p2_lines {
            if y + line_step > my + mh - close_h - 20.0 * s {
                break;
            }
            list.text(c1, y, line_px, WHITE, Align::Left, line);
            y += line_step;
        }
        y += 10.0 * s;
        if y + 18.0 * s < my + mh - close_h - 16.0 * s {
            list.text(c1, y, 14.0 * s, GOLD, Align::Left, "TIPS");
            y += 20.0 * s;
            for tip in tips {
                if y + 18.0 * s > my + mh - close_h - 12.0 * s {
                    break;
                }
                list.text(c1, y, 11.5 * s, MUTED, Align::Left, tip);
                y += 18.0 * s;
            }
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
        for (i, tip) in tips.iter().enumerate() {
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

    let close_w = (180.0 * s).min(mw - 40.0 * s);
    button(
        list,
        regions,
        model.cursor,
        model.time,
        UiRect::new(
            w * 0.5 - close_w * 0.5,
            my + mh - close_h - 14.0 * s,
            close_w,
            close_h,
        ),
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
            blink: Vec::new(),
            mouth: Vec::new(),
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

        for (w, h, safe) in [
            (320.0_f32, 568.0_f32, [0.0_f32; 4]),
            (360.0, 640.0, [0.0; 4]),
            (390.0, 844.0, [47.0, 0.0, 34.0, 0.0]), // iPhone-class safe areas
            (844.0, 390.0, [0.0, 47.0, 21.0, 47.0]),
            (667.0, 375.0, [0.0; 4]),
            (428.0, 674.0, [0.0; 4]),
            (1280.0, 720.0, [0.0; 4]),
        ] {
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
                        touch_stick_vec: [0.0, 0.0],
                        touch_stick_origin: [0.0, 0.0],
                        touch_stick_active: false,
                        touch_points: &[],
                        safe_inset: safe,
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
                        boot_reveal: 3.0,
                        title_online_open: false,
                        title_menu_scroll: 0.0,
                        match_clock: 180.0,
                        ko_banner_timer: 0.0,
                        ko_banner_text: "",
                        winner: Some(0),
                        scores: [1, 0],
                        fighters: &fighters,
                        popups: &[],
                        status_toast: Some(("READY", GOLD, 2.0)),
                        frame: &frame,
                        stage: &stage,
                        queue_status: "Searching 1V1… 1/2",
                        queue_waiting: 1,
                        queue_need: 2,
                        online_slot: 0,
                        online_host: true,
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
                    // Free Fire layout: move stick left + action cluster right (no D-pad).
                    assert!(
                        out.touch_stick.is_some(),
                        "fight screen needs a move stick in {w}x{h}"
                    );
                    let stick = out.touch_stick.unwrap();
                    assert!(
                        stick.x < w * 0.45 && stick.y + stick.h > h * 0.55,
                        "stick should sit bottom-left in {w}x{h}: {stick:?}"
                    );
                    for control in [
                        TouchControl::Jump,
                        TouchControl::Down,
                        TouchControl::Attack,
                        TouchControl::Dodge,
                        TouchControl::Special,
                        TouchControl::Grab,
                        TouchControl::Sprint,
                        TouchControl::Slide,
                    ] {
                        let n = out
                            .touch_buttons
                            .iter()
                            .filter(|b| b.control == control)
                            .count();
                        assert_eq!(n, 1, "{control:?} button in {w}x{h}");
                    }
                    let atk = out
                        .touch_buttons
                        .iter()
                        .find(|b| b.control == TouchControl::Attack)
                        .unwrap();
                    assert!(
                        atk.rect.x > w * 0.5,
                        "ATK should sit on the right thumb in {w}x{h}"
                    );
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
                        assert!(
                            !overlaps(r, stick),
                            "{:?} overlaps stick zone in {w}x{h}",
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
