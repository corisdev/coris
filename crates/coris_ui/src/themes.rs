//! The palettes of the One Dark Pro extension for VS Code (`016`), and the
//! one in use.
//!
//! `theme.rs` names each colour by its value in the default palette, "One
//! Dark Pro Mix"; [`shown`] turns such a value into the one of the theme in
//! use, so a view asks for `color(theme::PANEL)` whatever the theme is.
//!
//! The [`Keys`] come from version 3.20.7 of the extension (Binaryify/OneDark-Pro,
//! MIT, `assets/themes/LICENSE`), under the VS Code keys `theme.rs` names;
//! those with an alpha are mixed into what they lie on. [`palette`] derives
//! what a theme leaves out by the rules of the design (README of
//! `shoaldev/shoal-design`, Tokens › Other themes). It does the same for a
//! value that would not work here: a border or a selected row of the colour
//! around it, or text too faint to read.

use std::cell::{Cell, RefCell};

use coris_settings::{AppearanceSettings, ColorTheme, Density};

use crate::theme::*;

/// The surfaces, texts and accents of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(crate) background: u32,
    pub(crate) panel: u32,
    /// `activityBar.background`: the icon bar of the right sidebar.
    pub(crate) activity_bar: u32,
    sunken: u32,
    elevated: u32,
    selected: u32,
    pub(crate) border: u32,
    border_strong: u32,
    pub(crate) foreground: u32,
    bright: u32,
    muted: u32,
    pub(crate) subtle: u32,
    line_number: u32,
    comment: u32,
    primary: u32,
    button: u32,
    /// `editor.lineHighlightBackground`.
    pub(crate) active_line: u32,
    ansi: &'static [u32; 16],
}

const MIX: Palette = Palette {
    background: BACKGROUND,
    panel: PANEL,
    activity_bar: PANEL,
    sunken: SUNKEN,
    elevated: ELEVATED,
    selected: SELECTED,
    border: BORDER,
    border_strong: BORDER_STRONG,
    foreground: FOREGROUND,
    bright: FOREGROUND_BRIGHT,
    muted: MUTED,
    subtle: SUBTLE,
    line_number: LINE_NUMBER,
    comment: COMMENT,
    primary: PRIMARY,
    button: BUTTON_BACKGROUND,
    active_line: 0x2c313c,
    ansi: &TERMINAL_ANSI,
};

/// What a theme of the extension defines.
struct Keys {
    background: u32,
    panel: Option<u32>,
    activity_bar: Option<u32>,
    sunken: Option<u32>,
    elevated: Option<u32>,
    selected: Option<u32>,
    border: Option<u32>,
    border_strong: Option<u32>,
    foreground: Option<u32>,
    bright: Option<u32>,
    muted: Option<u32>,
    subtle: Option<u32>,
    line_number: Option<u32>,
    primary: Option<u32>,
    button: u32,
    active_line: Option<u32>,
    ansi: &'static [u32; 16],
}

const NONE: Keys = Keys {
    background: BACKGROUND,
    panel: None,
    activity_bar: None,
    sunken: None,
    elevated: None,
    selected: None,
    border: None,
    border_strong: None,
    foreground: None,
    bright: None,
    muted: None,
    subtle: None,
    line_number: None,
    primary: None,
    button: BUTTON_BACKGROUND,
    active_line: None,
    ansi: &TERMINAL_ANSI,
};

/// The keys Darker and Night Flat share with One Dark Pro.
const ONE_DARK: Keys = Keys {
    sunken: Some(SUNKEN),
    elevated: Some(ELEVATED),
    selected: Some(SELECTED),
    border: Some(BORDER),
    border_strong: Some(BORDER_STRONG),
    foreground: Some(FOREGROUND),
    bright: Some(FOREGROUND_BRIGHT),
    muted: Some(MUTED),
    subtle: Some(SUBTLE),
    line_number: Some(LINE_NUMBER),
    primary: Some(PRIMARY),
    active_line: Some(0x2c313c),
    ..NONE
};

pub(crate) fn palette(theme: ColorTheme) -> Palette {
    let keys = match theme {
        // The design draws these three with one table.
        ColorTheme::OneDarkProMix => return MIX,
        ColorTheme::OneDarkPro => {
            return Palette {
                activity_bar: 0x282c34,
                ..MIX
            };
        }
        ColorTheme::OneDarkProFlat => {
            return Palette {
                panel: 0x282c34,
                activity_bar: 0x282c34,
                ..MIX
            };
        }
        ColorTheme::OneDarkProDarker => Keys {
            background: 0x23272e,
            panel: Some(0x1e2227),
            activity_bar: Some(0x23272e),
            ..ONE_DARK
        },
        ColorTheme::OneDarkProNightFlat => Keys {
            background: 0x16191d,
            panel: Some(0x16191d),
            line_number: Some(0x667187),
            ..ONE_DARK
        },
        // Hover, left out, is the colour of a selected row.
        ColorTheme::Ayu => Keys {
            background: 0x232834,
            panel: Some(0x1f2430),
            sunken: Some(0x232834),
            selected: Some(0x191e2a),
            border: Some(0x191e2a),
            border_strong: Some(0x191e2a),
            foreground: Some(0xabb2bf),
            bright: Some(0x707a8c),
            muted: Some(0x707a8c),
            subtle: Some(0x484f5e),
            line_number: Some(0x424957),
            primary: Some(0xffcc66),
            button: 0xffcc66,
            active_line: Some(0x191e2a),
            ansi: &AYU_ANSI,
            ..NONE
        },
        ColorTheme::DarkModern => Keys {
            background: 0x1f1f1f,
            panel: Some(0x181818),
            sunken: Some(0x2a2a2a),
            border: Some(0x333333),
            border_strong: Some(0x323232),
            foreground: Some(0xcccccc),
            bright: Some(0xd7d7d7),
            muted: Some(0xcccccc),
            line_number: Some(0x6e7681),
            primary: Some(0x40a6ff),
            button: 0x0078d4,
            ansi: &VSCODE_ANSI,
            ..NONE
        },
        // A selected row, left out, is the blue of the buttons.
        ColorTheme::Gnome => Keys {
            background: 0x202020,
            panel: Some(0x313131),
            activity_bar: Some(0x282828),
            sunken: Some(0x2d2d2d),
            elevated: Some(0x373737),
            border: Some(0x1b1b1b),
            border_strong: Some(0x1b1b1b),
            bright: Some(0xffffff),
            muted: Some(0xffffff),
            button: 0x15539e,
            ansi: &VSCODE_ANSI,
            ..NONE
        },
        // Hover, left out, is the colour of a selected row.
        ColorTheme::JustBlack => Keys {
            background: 0x000000,
            panel: Some(0x000000),
            sunken: Some(0x202020),
            selected: Some(0x191919),
            border: Some(0x171717),
            foreground: Some(0xd4d4d4),
            bright: Some(0xd7dae0),
            muted: Some(0xcccccc),
            line_number: Some(0x3c3c3c),
            primary: Some(0x2979ff),
            button: 0x012567,
            active_line: Some(0x0f0f0f),
            ..NONE
        },
        ColorTheme::Nord => Keys {
            background: 0x2e3440,
            panel: Some(0x2e3440),
            sunken: Some(0x3b4252),
            elevated: Some(0x3b4252),
            selected: Some(0x434c5e),
            border_strong: Some(0x3b4252),
            foreground: Some(0xabb2bf),
            bright: Some(0xd8dee9),
            muted: Some(0xd8dee9),
            subtle: Some(0x727884),
            line_number: Some(0x4c566a),
            button: 0x434c5e,
            active_line: Some(0x3b4252),
            ansi: &NORD_ANSI,
            ..NONE
        },
        ColorTheme::Ocean => Keys {
            background: 0x111720,
            panel: Some(0x111720),
            sunken: Some(0x0c151e),
            elevated: Some(0x0c151e),
            selected: Some(0x111720),
            border: Some(0x111720),
            border_strong: Some(0x111720),
            foreground: Some(0xcacde2),
            bright: Some(0xcacde2),
            muted: Some(0x7e8995),
            subtle: Some(0x5c6270),
            line_number: Some(0x5c6270),
            primary: Some(0x54bef2),
            button: 0x54bef2,
            active_line: Some(0x0c151e),
            ansi: &OCEAN_ANSI,
            ..NONE
        },
        ColorTheme::Panda => Keys {
            background: 0x292a2b,
            panel: Some(0x242526),
            activity_bar: Some(0x222223),
            elevated: Some(0x292a2b),
            selected: Some(0x292a2b),
            foreground: Some(0xabb2bf),
            bright: Some(0xe6e6e6),
            muted: Some(0xe6e6e6),
            button: 0x45a9f9,
            active_line: Some(0x31353a),
            ansi: &PANDA_ANSI,
            ..NONE
        },
        // Left out: the neon green of its icons and outlines, the cyan of
        // ignored files. Here those keys colour titles and every button.
        ColorTheme::Retro => Keys {
            background: 0x0b1015,
            panel: Some(0x0b1015),
            sunken: Some(0x0b1015),
            elevated: Some(0x2c313a),
            selected: Some(0x323842),
            border: Some(0x0b1015),
            foreground: Some(0xc7d0d9),
            muted: Some(0x9da5b4),
            line_number: Some(0x3a3e46),
            primary: Some(0x00ff1b),
            button: 0x404754,
            active_line: Some(0x18222d),
            ansi: &RETRO_ANSI,
            ..NONE
        },
        ColorTheme::Shadow => Keys {
            background: 0x1e1e1e,
            panel: Some(0x1e1e1e),
            activity_bar: Some(0x222222),
            sunken: Some(0x1d1d1d),
            elevated: Some(0x333333),
            selected: Some(0x3c3c3c),
            border: Some(0x1e1e1e),
            foreground: Some(0xcccccc),
            bright: Some(0xdcdcdc),
            muted: Some(0xececec),
            line_number: Some(0x555555),
            primary: Some(0x61afef),
            button: 0x404754,
            active_line: Some(0x2c2c2c),
            ansi: &SHADOW_ANSI,
            ..NONE
        },
        ColorTheme::Solarized => Keys {
            background: 0x002b36,
            panel: Some(0x00212b),
            activity_bar: Some(0x003847),
            sunken: Some(0x003847),
            elevated: Some(0x003c4a),
            selected: Some(0x003846),
            border: Some(0x00212b),
            border_strong: Some(0x2b2b4a),
            foreground: Some(0xabb2bf),
            muted: Some(0x93a1a1),
            button: 0x197271,
            active_line: Some(0x073642),
            ansi: &SOLARIZED_ANSI,
            ..NONE
        },
        ColorTheme::SolarizedFlat => Keys {
            background: 0x002b36,
            panel: Some(0x073642),
            sunken: Some(0x002b36),
            elevated: Some(0x003c4a),
            selected: Some(0x002b36),
            border: Some(0x073642),
            border_strong: Some(0x2b2b4a),
            foreground: Some(0xabb2bf),
            muted: Some(0x93a1a1),
            button: 0x197271,
            active_line: Some(0x073642),
            ansi: &SOLARIZED_ANSI,
            ..NONE
        },
        ColorTheme::Tokyo => Keys {
            background: 0x24283b,
            panel: Some(0x1f2335),
            sunken: Some(0x1b1e2e),
            elevated: Some(0x1b1e2e),
            selected: Some(0x292e42),
            border: Some(0x1b1e2e),
            border_strong: Some(0x1b1e2e),
            foreground: Some(0xa9b1d6),
            bright: Some(0x7982a9),
            muted: Some(0x7982a9),
            subtle: Some(0x545c7e),
            line_number: Some(0x3b4261),
            primary: Some(0x668ac4),
            button: 0x395293,
            active_line: Some(0x292e42),
            ansi: &TOKYO_ANSI,
            ..NONE
        },
        // The extension names two colours; the button is VS Code's own.
        ColorTheme::VsCode => Keys {
            background: 0x1e1e1e,
            foreground: Some(0xd4d4d4),
            button: 0x0e639c,
            ansi: &VSCODE_ANSI,
            ..NONE
        },
    };
    derived(&keys)
}

/// Whether a row, border or outline of colour `c` shows on `surface`.
const VISIBLE: f32 = 1.05;

fn derived(keys: &Keys) -> Palette {
    let background = keys.background;
    let foreground = keys.foreground.unwrap_or(FOREGROUND);
    let panel = keys.panel.unwrap_or(mix(background, 0x000000, 16));
    // Chips and rows lie on both: the lighter one decides.
    let base = if luminance(panel) > luminance(background) {
        panel
    } else {
        background
    };
    // `foreground` mixed into `from`, `percent` or as much as it takes to
    // reach `ratio` on `on`.
    let lift = |from: u32, percent: i32, on: u32, ratio: f32| {
        (percent..100)
            .map(|p| mix(from, foreground, p))
            .find(|c| contrast(*c, on) >= ratio)
            .unwrap_or(foreground)
    };
    let least = |c: u32| contrast(c, background).min(contrast(c, panel));
    let shows = |c: &u32| least(*c) >= VISIBLE;

    let elevated = keys
        .elevated
        .filter(shows)
        .unwrap_or(lift(base, 1, base, 1.08));
    let dark = mix(background, 0x000000, 40);
    Palette {
        background,
        panel,
        activity_bar: keys.activity_bar.unwrap_or(panel),
        sunken: keys.sunken.unwrap_or(mix(background, 0x000000, 28)),
        elevated,
        selected: keys
            .selected
            .filter(shows)
            .unwrap_or(lift(base, 1, base, 1.19)),
        border: keys.border.filter(shows).unwrap_or(if least(dark) >= 1.12 {
            dark
        } else {
            lift(base, 1, base, 1.25)
        }),
        border_strong: keys
            .border_strong
            .filter(|c| least(*c) >= 1.15)
            .unwrap_or(lift(base, 1, base, 1.45)),
        foreground,
        bright: keys
            .bright
            .filter(|c| luminance(*c) >= luminance(foreground))
            .unwrap_or(mix(foreground, 0xffffff, 52)),
        muted: keys
            .muted
            .filter(|c| least(*c) >= 4.5 && luminance(*c) <= luminance(foreground))
            .unwrap_or(lift(background, 90, elevated, 4.5)),
        subtle: keys
            .subtle
            .filter(|c| least(*c) >= 2.3)
            .unwrap_or(lift(background, 45, base, 2.6)),
        line_number: keys
            .line_number
            .unwrap_or(lift(background, 25, background, 1.75)),
        comment: lift(background, 67, background, 3.7),
        primary: keys.primary.filter(|c| least(*c) >= 4.5).unwrap_or(PRIMARY),
        button: keys.button,
        active_line: keys.active_line.unwrap_or(elevated),
        ansi: keys.ansi,
    }
}

const AYU_ANSI: [u32; 16] = [
    0x191e2a, 0xed8274, 0xa6cc70, 0xfad07b, 0x6dcbfa, 0xcfbafa, 0x90e1c6, 0xc7c7c7, 0x686868,
    0xf28779, 0xbae67e, 0xffd580, 0x73d0ff, 0xd4bfff, 0x95e6cb, 0xffffff,
];
const NORD_ANSI: [u32; 16] = [
    0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0, 0x4c566a,
    0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
];
const OCEAN_ANSI: [u32; 16] = [
    0x5c6270, 0xfb7185, 0x82f1b1, 0xffcb6b, 0x54bef2, 0xc792ea, 0x67e8f9, 0xffffff, 0x7e8995,
    0xfb7185, 0x82f1b1, 0xffcb6b, 0x54bef2, 0xc792ea, 0x67e8f9, 0xffffff,
];
/// The extension has no black; VS Code's default is used.
const PANDA_ANSI: [u32; 16] = [
    0x000000, 0xff2c6d, 0x19f9d8, 0xffb86c, 0x45a9f9, 0xff75b5, 0xb084eb, 0xcdcdcd, 0x757575,
    0xff2c6d, 0x19f9d8, 0xffcc95, 0x6fc1ff, 0xff9ac1, 0xbcaafe, 0xe6e6e6,
];
const RETRO_ANSI: [u32; 16] = [
    0x000000, 0xb83360, 0x21a771, 0xd18f52, 0x2472c8, 0xaa76d5, 0x11a8cd, 0xe5e5e5, 0x666666,
    0x64b5f6, 0x23d18b, 0xf0a45d, 0x3b8eea, 0xc682ff, 0x29b8db, 0xe5e5e5,
];
const SHADOW_ANSI: [u32; 16] = [
    0x313131, 0xe05561, 0x8cc265, 0xd18f52, 0x4aa5f0, 0xc162de, 0x42b3c2, 0xd7dae0, 0x4f5666,
    0xff616e, 0xa5e075, 0xf0a45d, 0x4dc4ff, 0xde73ff, 0x4cd1e0, 0xe6e6e6,
];
const SOLARIZED_ANSI: [u32; 16] = [
    0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x586e75,
    0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];
const TOKYO_ANSI: [u32; 16] = [
    0x414868, 0xf7768e, 0x73daca, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0x7982a9, 0x414868,
    0xf7768e, 0x73daca, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
];
/// VS Code's defaults, for the themes that set none.
const VSCODE_ANSI: [u32; 16] = [
    0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
    0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
];

fn channels(c: u32) -> [i32; 3] {
    [16, 8, 0].map(|at| (c >> at & 0xff) as i32)
}

fn from_channels(c: [i32; 3]) -> u32 {
    c.into_iter()
        .fold(0, |all, v| all << 8 | v.clamp(0, 255) as u32)
}

/// `tint` as far from `to` as it is from `from`.
fn moved(tint: u32, from: u32, to: u32) -> u32 {
    let (tint, from, to) = (channels(tint), channels(from), channels(to));
    from_channels([0, 1, 2].map(|i| tint[i] - from[i] + to[i]))
}

/// `a` with `percent` of `b` in it.
fn mix(a: u32, b: u32, percent: i32) -> u32 {
    let (a, b) = (channels(a), channels(b));
    from_channels([0, 1, 2].map(|i| {
        let part = (b[i] - a[i]) as f32 * percent as f32 / 100.;
        a[i] + part.round() as i32
    }))
}

/// WCAG relative luminance.
fn luminance(c: u32) -> f32 {
    let [r, g, b] = channels(c).map(|v| {
        let v = v as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The WCAG contrast of two colours, from 1 to 21.
fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `accent`, darkened until [`ON_FILL`] reads on it at 4.5:1.
fn filled(accent: u32) -> u32 {
    let full = channels(accent);
    (0..=100)
        .rev()
        .map(|percent| from_channels(full.map(|v| v * percent / 100)))
        .find(|c| contrast(*c, ON_FILL) >= 4.5)
        .unwrap_or(0)
}

/// An accent that carries a meaning, how much of it a tint has, and the tint
/// in the default theme.
const TINTS: [(u32, i32, u32); 11] = [
    (AGENT, 10, APPROVAL_BACKGROUND),
    (AGENT, 50, APPROVAL_BORDER),
    (SUCCESS, 10, ADDED_BACKGROUND),
    (DANGER, 10, REMOVED_BACKGROUND),
    (DANGER, 10, ERROR_LINE_BACKGROUND),
    (DANGER, 12, MCP_ERROR_BACKGROUND),
    (PRIMARY, 12, PRIMARY_TINT),
    (WARNING, 10, WARNING_TINT),
    (WARNING, 35, BANNER_WARNING_BORDER),
    (WARNING, 27, MATCH_HIGHLIGHT),
    (PURPLE, 32, SUBAGENT_CHIP_BORDER),
];

/// What each token of `theme.rs` is in `p`, sorted by token. Accents that
/// carry a meaning (`AGENT`, `SUCCESS`, …) are the same in every theme, so
/// they are not listed.
fn mapping(p: &Palette) -> Vec<(u32, u32)> {
    let mut map = vec![
        (BACKGROUND, p.background),
        (PANEL, p.panel),
        (SUNKEN, p.sunken),
        (ELEVATED, p.elevated),
        (SELECTED, p.selected),
        (BORDER, p.border),
        (BORDER_STRONG, p.border_strong),
        (FOREGROUND, p.foreground),
        (FOREGROUND_BRIGHT, p.bright),
        (MUTED, p.muted),
        (SUBTLE, p.subtle),
        (LINE_NUMBER, p.line_number),
        (COMMENT, p.comment),
        (PRIMARY, p.primary),
        (LINK_HOVER, moved(LINK_HOVER, PRIMARY, p.primary)),
    ];
    // The default accent keeps the design's fill.
    if p.primary != PRIMARY {
        map.push((fill(PRIMARY), filled(p.primary)));
    }
    let button = filled(p.button);
    map.push((BUTTON_BACKGROUND, button));
    map.push((
        BUTTON_HOVER,
        filled(moved(BUTTON_HOVER, BUTTON_BACKGROUND, button)),
    ));
    // Tints, mixed into the surface they are drawn on.
    if p.background != BACKGROUND {
        map.extend(TINTS.map(|(accent, percent, tint)| {
            let accent = if accent == PRIMARY { p.primary } else { accent };
            (tint, mix(p.background, accent, percent))
        }));
        map.extend(
            [WAITING_BAR, CONTEXT_BUFFER, SUBAGENT_BLOCK]
                .map(|t| (t, moved(t, BACKGROUND, p.background))),
        );
    }
    if p.sunken != SUNKEN {
        map.push((TIMELINE_ADDED, mix(p.sunken, SUCCESS, 10)));
        map.push((TIMELINE_REMOVED, mix(p.sunken, DANGER, 10)));
    }
    map.sort_unstable();
    map
}

// One theme for the whole app, which draws on one thread; tests, each on its
// own, do not disturb each other.
thread_local! {
    static CURRENT: Cell<ColorTheme> = const { Cell::new(ColorTheme::OneDarkProMix) };
    /// Empty for the default theme, whose colours are the tokens.
    static MAP: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
    static METRICS: Cell<Metrics> = const { Cell::new(Metrics::DESIGN) };
}

/// The sizes and layout in use, which `crate::theme` gives its tokens in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Metrics {
    /// The interface and code font sizes less those of the design.
    pub interface: f32,
    pub code: f32,
    pub compact: bool,
    pub ligatures: bool,
    /// The chat column's widest, `None` for the full width.
    pub chat_width: Option<f32>,
}

impl Metrics {
    /// The design as drawn.
    const DESIGN: Self = Self {
        interface: 0.,
        code: 0.,
        compact: false,
        ligatures: true,
        chat_width: Some(CHAT_MAX_WIDTH),
    };

    pub fn of(appearance: &AppearanceSettings) -> Self {
        let over = |px: u16| f32::from(px) - TEXT_BASE;
        Self {
            interface: over(appearance.interface_font_size.px()),
            code: over(appearance.code_font_size.px()),
            compact: appearance.density == Density::Compact,
            ligatures: appearance.ligatures,
            chat_width: appearance.chat_width.px().map(f32::from),
        }
    }
}

/// Draws with `metrics` from now on, as [`set`] does for colours.
pub(crate) fn set_metrics(metrics: Metrics) {
    METRICS.set(metrics);
}

pub(crate) fn metrics() -> Metrics {
    METRICS.get()
}

/// Draws with `theme` from now on; `crate::apply_theme` also tells the parts
/// that keep a colour.
pub(crate) fn set(theme: ColorTheme) {
    CURRENT.set(theme);
    MAP.set(match palette(theme) {
        MIX => Vec::new(),
        p => mapping(&p),
    });
}

/// The palette in use.
pub(crate) fn current() -> Palette {
    palette(CURRENT.get())
}

/// The colour of `token` in the theme in use.
pub(crate) fn shown(token: u32) -> u32 {
    MAP.with_borrow(|map| match map.binary_search_by_key(&token, |m| m.0) {
        Ok(at) => map[at].1,
        Err(_) => token,
    })
}

pub(crate) fn ansi() -> &'static [u32; 16] {
    current().ansi
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_draws_the_tokens() {
        assert!(MAP.with_borrow(Vec::is_empty));
        for (token, value) in mapping(&MIX) {
            assert_eq!(token, value, "{token:06x}");
        }
    }

    #[test]
    fn a_token_is_mapped_once() {
        for theme in ColorTheme::ALL {
            let map = mapping(&palette(theme));
            assert!(map.windows(2).all(|m| m[0].0 < m[1].0), "{}", theme.name());
        }
    }

    #[test]
    fn a_theme_changes_the_tokens_and_the_tints() {
        set(ColorTheme::JustBlack);
        assert_eq!(shown(BACKGROUND), 0x000000);
        assert_eq!(shown(AGENT), AGENT, "an accent with a meaning stays");
        assert_ne!(shown(ERROR_LINE_BACKGROUND), ERROR_LINE_BACKGROUND);
        set(ColorTheme::OneDarkPro);
        assert_eq!((current().activity_bar, shown(PANEL)), (0x282c34, PANEL));
        set(ColorTheme::OneDarkProMix);
        assert_eq!(
            (current().activity_bar, shown(BACKGROUND)),
            (PANEL, BACKGROUND)
        );
    }

    #[test]
    fn text_can_be_read_in_every_theme() {
        for theme in ColorTheme::ALL {
            let (p, name) = (palette(theme), theme.name());
            for (what, text, least) in [
                ("foreground", p.foreground, 4.5),
                ("bright", p.bright, 4.5),
                ("muted", p.muted, 4.5),
                ("primary", p.primary, 4.5),
                ("subtle", p.subtle, 2.3),
            ] {
                for (on, surface) in [("background", p.background), ("panel", p.panel)] {
                    let found = contrast(text, surface);
                    assert!(found >= least, "{name}: {what} on {on} is {found:.2}");
                }
            }
            assert!(contrast(p.bright, p.selected) >= 4.5, "{name}: selected");
            assert!(
                luminance(p.muted) <= luminance(p.foreground),
                "{name}: muted"
            );
            for (token, value) in mapping(&p) {
                if [fill(PRIMARY), BUTTON_BACKGROUND, BUTTON_HOVER].contains(&token) {
                    assert!(contrast(value, ON_FILL) >= 4.5, "{name}: fill {value:06x}");
                }
            }
        }
    }

    #[test]
    fn surfaces_are_told_apart_in_every_theme() {
        for theme in ColorTheme::ALL {
            let (p, name) = (palette(theme), theme.name());
            for (what, c) in [
                ("elevated", p.elevated),
                ("selected", p.selected),
                ("border", p.border),
                ("border_strong", p.border_strong),
            ] {
                for surface in [p.background, p.panel] {
                    let found = contrast(c, surface);
                    assert!(found >= VISIBLE, "{name}: {what} is {found:.2}");
                }
            }
            assert_ne!(p.selected, p.elevated, "{name}: hover and selected");
        }
    }

    /// The "Just Black" column of the design's table: what the extension
    /// leaves out, from the design's own editor colours.
    #[test]
    fn missing_keys_are_derived_as_in_the_design() {
        let p = derived(&Keys {
            background: 0x000000,
            panel: Some(0x000000),
            ..NONE
        });
        for (what, found, wanted) in [
            ("sunken", p.sunken, 0x000000),
            ("elevated", p.elevated, 0x0e0e0f),
            ("selected", p.selected, 0x18191b),
            ("border", p.border, 0x1d1e20),
            ("border_strong", p.border_strong, 0x292b2e),
            ("bright", p.bright, 0xd7dae0),
            ("muted", p.muted, 0x9aa0ac),
            ("subtle", p.subtle, 0x4f5258),
            ("line_number", p.line_number, 0x35373b),
            ("comment", p.comment, 0x737780),
        ] {
            assert_eq!(found, wanted, "{what}: {found:06x}, not {wanted:06x}");
        }
        assert_eq!(palette(ColorTheme::VsCode).panel, 0x191919);
    }
}
