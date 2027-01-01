//! YNAB 4's look: similar colours and the small widgets it draws
//! in the register and the sidebar.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Vec2,
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    #[default]
    Blue,
    Forest,
    Plum,
    Orange,
    Rose,
    Gold,
    Turquoise,
    Indigo,
    Graphite,
    Custom([u8; 3]),
}

/// The colours a scheme is made from, before [`adapt`] fits them to the mode.
#[derive(Clone, Copy)]
struct Seed {
    page: Color32,
    sidebar: Color32,
    sidebar_selection: Color32,
    row_selection: Color32,
    action: Color32,
    rule: Color32,
}

/// A scheme as the current mode shows it.
#[derive(Clone, Copy)]
pub struct AccentPalette {
    /// The workspace behind everything, and text drawn straight on it.
    pub page: Color32,
    pub page_text: Color32,
    /// "Add Account": its pill, the disc in it and the plus on the disc.
    pub pill: Color32,
    pub pill_hover: Color32,
    pub disc: Color32,
    pub plus: Color32,
    /// The edge of the grey panel, which sets it off from the workspace.
    pub panel_edge: Color32,
    pub sidebar: Color32,
    pub sidebar_selection: Color32,
    /// Ticked and edited rows, and selected text.
    pub row_selection: Color32,
    /// Master category rows, and zero amounts in the budget.
    pub group: Color32,
    pub group_hover: Color32,
    pub zero_text: Color32,
    /// Links and other text in the scheme's colour.
    pub action: Color32,
    pub rule: Color32,
    /// Fills behind white text: the approval count (top and bottom), the banner's button, and the
    /// shown months.
    pub badge: [Color32; 2],
    pub button: Color32,
    pub month: Color32,
}

impl ColorScheme {
    pub const OPTIONS: [Self; 9] = [
        Self::Blue,
        Self::Forest,
        Self::Plum,
        Self::Orange,
        Self::Rose,
        Self::Gold,
        Self::Turquoise,
        Self::Indigo,
        Self::Graphite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Forest => "Forest",
            Self::Plum => "Plum",
            Self::Orange => "Orange",
            Self::Rose => "Rose",
            Self::Gold => "Gold",
            Self::Turquoise => "Turquoise",
            Self::Indigo => "Indigo",
            Self::Graphite => "Graphite",
            Self::Custom(_) => "Custom",
        }
    }

    pub fn saved(self) -> String {
        match self {
            Self::Custom([r, g, b]) => format!("#{r:02X}{g:02X}{b:02X}"),
            preset => preset.label().to_owned(),
        }
    }

    pub fn parse_custom(value: &str) -> Option<Self> {
        let value = value.trim().strip_prefix('#')?;
        if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let rgb = u32::from_str_radix(value, 16).ok()?.to_be_bytes();
        Some(Self::Custom([rgb[1], rgb[2], rgb[3]]))
    }

    pub fn from_saved(value: &str) -> Self {
        if let Some(custom) = Self::parse_custom(value) {
            return custom;
        }
        Self::OPTIONS
            .into_iter()
            .find(|scheme| scheme.label() == value)
            .unwrap_or_default()
    }

    fn seed(self) -> Seed {
        if let Self::Custom(rgb) = self {
            let blend = |base: u8, percent: u16| {
                let [r, g, b] = rgb.map(|channel| {
                    ((u16::from(channel) * percent + u16::from(base) * (100 - percent)) / 100) as u8
                });
                Color32::from_rgb(r, g, b)
            };
            return Seed {
                page: blend(255, 25),
                sidebar: accessible_tone(blend(25, 30), 6.0),
                sidebar_selection: blend(0, 24),
                row_selection: blend(255, 20),
                action: accessible_tone(Color32::from_rgb(rgb[0], rgb[1], rgb[2]), 5.5),
                rule: accessible_tone(blend(135, 70), 3.0),
            };
        }
        let (page, sidebar, sidebar_selection, row_selection) = match self {
            // YNAB 4's own: the azure workspace, its blue sidebar panels and darker selected
            // row, and the pale yellow of ticked and edited rows (sampled from YNAB 4 for Mac).
            Self::Blue => ((44, 150, 198), (26, 111, 156), (29, 77, 113), (250, 242, 175)),
            Self::Forest => ((167, 208, 186), (34, 91, 73), (23, 62, 48), (198, 230, 211)),
            Self::Plum => (
                (202, 178, 218),
                (94, 65, 112),
                (67, 44, 82),
                (230, 210, 242),
            ),
            Self::Orange => ((244, 182, 139), (99, 53, 29), (73, 39, 21), (253, 224, 203)),
            Self::Rose => ((234, 169, 190), (99, 46, 66), (73, 34, 49), (249, 221, 232)),
            Self::Gold => ((237, 201, 81), (96, 70, 24), (68, 48, 15), (255, 240, 182)),
            Self::Turquoise => ((143, 214, 213), (15, 90, 94), (8, 60, 64), (196, 238, 236)),
            Self::Indigo => ((181, 189, 235), (58, 66, 128), (38, 43, 92), (220, 225, 250)),
            // No hue at all, for anyone who finds colour distracting.
            Self::Graphite => ((196, 200, 204), (68, 74, 80), (44, 48, 53), (226, 229, 232)),
            Self::Custom(_) => unreachable!(),
        };
        let rgb = |(r, g, b)| Color32::from_rgb(r, g, b);
        let (action, rule) = match self {
            // YNAB 4's links and selected months are #0082CB; this is the nearest blue that
            // still reads at 4.5:1 on white. The grid rule is YNAB 4's light blue.
            Self::Blue => ((10, 120, 189), (71, 191, 234)),
            Self::Forest => ((23, 103, 77), (48, 126, 95)),
            Self::Plum => ((113, 60, 143), (145, 92, 167)),
            Self::Orange => ((166, 69, 0), (187, 78, 12)),
            Self::Rose => ((163, 48, 87), (170, 63, 104)),
            Self::Gold => ((118, 87, 0), (160, 113, 12)),
            Self::Turquoise => ((0, 104, 108), (14, 128, 132)),
            Self::Indigo => ((67, 76, 165), (96, 105, 190)),
            Self::Graphite => ((74, 82, 90), (104, 113, 122)),
            Self::Custom(_) => unreachable!(),
        };
        Seed {
            page: rgb(page),
            sidebar: rgb(sidebar),
            sidebar_selection: rgb(sidebar_selection),
            row_selection: rgb(row_selection),
            action: rgb(action),
            rule: rgb(rule),
        }
    }
}

fn luminance(color: Color32) -> f64 {
    let linear = |channel| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

fn contrast_against_white(color: Color32) -> f64 {
    1.05 / (luminance(color) + 0.05)
}

fn accessible_tone(mut color: Color32, minimum: f64) -> Color32 {
    while contrast_against_white(color) < minimum {
        let reduce = |c| (u16::from(c) * 88 / 100) as u8;
        color = Color32::from_rgb(reduce(color.r()), reduce(color.g()), reduce(color.b()));
    }
    color
}

pub fn accents(ctx: &egui::Context) -> AccentPalette {
    ctx.data(|data| data.get_temp::<AccentPalette>(egui::Id::unique("accent_palette")))
        .unwrap_or_else(|| adapt(ColorScheme::default(), mode()))
}

/// Light, Dark or High Contrast: the surfaces and ink every screen draws with. The accent
/// scheme (Blue, Forest…) is chosen separately and adapted to the mode.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    #[default]
    Light,
    Dark,
    HighContrast,
}

impl Mode {
    pub const OPTIONS: [Self; 3] = [Self::Light, Self::Dark, Self::HighContrast];

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::HighContrast => "High Contrast",
        }
    }

    pub fn from_saved(value: &str) -> Self {
        Self::OPTIONS
            .into_iter()
            .find(|mode| mode.label() == value)
            .unwrap_or_default()
    }

    fn ink(self) -> &'static Ink {
        match self {
            Self::Light => &LIGHT,
            Self::Dark => &DARK,
            Self::HighContrast => &CONTRAST,
        }
    }
}

/// Semantic colours. Light keeps the colours sampled from YNAB 4.
#[derive(Debug)]
pub struct Ink {
    pub dark: bool,
    /// Text on the sidebar and on dark bands.
    pub side_text: Color32,
    pub side_negative: Color32,
    /// The register's frame, toolbar and balance bar.
    pub frame: Color32,
    pub frame_edge: Color32,
    /// The grid's header band and its text; `header_sorted` marks the sorted column.
    pub header: Color32,
    pub header_sorted: Color32,
    pub header_text: Color32,
    /// Panels, cells and inputs.
    pub surface: Color32,
    /// Grid rows alternate between `row_a` and `surface`.
    pub row_a: Color32,
    /// A quiet fill for buttons, tabs and filter bars, and its hovered form.
    pub control: Color32,
    pub control_hover: Color32,
    /// Grid lines and dividers.
    pub line: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    /// Zero amounts and disabled text.
    pub muted: Color32,
    pub negative: Color32,
    pub green: Color32,
    pub button_green: Color32,
    pub info: Color32,
    pub grey_badge: Color32,
    /// The "N transactions need to be approved" banner.
    pub banner: Color32,
    pub banner_text: Color32,
    /// Budget screen: master category rows, their hover, and the totals row.
    pub master: Color32,
    pub master_hover: Color32,
    pub totals: Color32,
    /// An overspent balance: its pill and text.
    pub red_pill: Color32,
    pub red_text: Color32,
    pub balance: Color32,
    /// Reports: the filter bar, titles, chart grid and axes.
    pub chart_grid: Color32,
    pub chart_axis: Color32,
    pub title: Color32,
    pub income_band: Color32,
    pub expense_band: Color32,
}

pub static LIGHT: Ink = Ink {
    dark: false,
    side_text: Color32::WHITE,
    side_negative: Color32::from_rgb(255, 193, 185),
    frame: Color32::from_rgb(219, 219, 219),
    frame_edge: Color32::from_rgb(190, 191, 190),
    header: Color32::from_rgb(80, 92, 98),
    header_sorted: Color32::from_rgb(60, 70, 76),
    header_text: Color32::WHITE,
    surface: Color32::WHITE,
    row_a: Color32::from_rgb(237, 246, 251),
    control: Color32::from_rgb(240, 240, 240),
    control_hover: Color32::from_rgb(250, 250, 250),
    line: Color32::from_rgb(222, 226, 228),
    text: Color32::from_rgb(47, 49, 47),
    text_weak: Color32::from_rgb(120, 124, 120),
    muted: Color32::from_rgb(153, 153, 153),
    negative: Color32::from_rgb(212, 60, 47),
    green: Color32::from_rgb(92, 158, 17),
    button_green: Color32::from_rgb(80, 155, 29),
    info: Color32::from_rgb(42, 151, 212),
    grey_badge: Color32::from_rgb(225, 225, 225),
    banner: Color32::from_rgb(209, 233, 245),
    banner_text: Color32::from_rgb(40, 90, 120),
    master: Color32::from_rgb(230, 244, 251),
    master_hover: Color32::from_rgb(204, 216, 224),
    totals: Color32::from_rgb(238, 245, 231),
    red_pill: Color32::from_rgb(248, 228, 225),
    red_text: Color32::from_rgb(156, 75, 73),
    balance: Color32::from_rgb(51, 51, 51),
    chart_grid: Color32::from_rgb(236, 236, 236),
    chart_axis: Color32::from_rgb(170, 170, 170),
    title: Color32::from_rgb(78, 78, 78),
    income_band: Color32::from_rgb(239, 245, 231),
    expense_band: Color32::from_rgb(253, 238, 236),
};

pub static DARK: Ink = Ink {
    dark: true,
    side_text: Color32::from_rgb(236, 238, 240),
    side_negative: Color32::from_rgb(255, 170, 160),
    frame: Color32::from_rgb(44, 48, 52),
    frame_edge: Color32::from_rgb(70, 76, 82),
    header: Color32::from_rgb(58, 66, 72),
    header_sorted: Color32::from_rgb(40, 46, 51),
    header_text: Color32::from_rgb(236, 238, 240),
    surface: Color32::from_rgb(30, 33, 36),
    row_a: Color32::from_rgb(37, 42, 47),
    control: Color32::from_rgb(52, 57, 62),
    control_hover: Color32::from_rgb(64, 70, 76),
    line: Color32::from_rgb(56, 61, 66),
    text: Color32::from_rgb(226, 229, 232),
    text_weak: Color32::from_rgb(160, 166, 172),
    muted: Color32::from_rgb(120, 126, 132),
    negative: Color32::from_rgb(255, 128, 112),
    green: Color32::from_rgb(130, 196, 60),
    button_green: Color32::from_rgb(70, 140, 25),
    info: Color32::from_rgb(90, 180, 235),
    grey_badge: Color32::from_rgb(80, 86, 92),
    banner: Color32::from_rgb(30, 60, 80),
    banner_text: Color32::from_rgb(190, 225, 245),
    master: Color32::from_rgb(40, 52, 61),
    master_hover: Color32::from_rgb(54, 68, 78),
    totals: Color32::from_rgb(38, 50, 36),
    red_pill: Color32::from_rgb(88, 36, 34),
    red_text: Color32::from_rgb(255, 170, 160),
    balance: Color32::from_rgb(226, 229, 232),
    chart_grid: Color32::from_rgb(52, 57, 62),
    chart_axis: Color32::from_rgb(110, 116, 122),
    title: Color32::from_rgb(214, 218, 222),
    income_band: Color32::from_rgb(38, 50, 36),
    expense_band: Color32::from_rgb(62, 36, 36),
};

/// Black on white with strong edges; every text pair meets WCAG AAA (7:1).
pub static CONTRAST: Ink = Ink {
    dark: false,
    side_text: Color32::WHITE,
    side_negative: Color32::from_rgb(255, 205, 200),
    frame: Color32::from_rgb(235, 235, 235),
    frame_edge: Color32::from_rgb(0, 0, 0),
    header: Color32::from_rgb(0, 0, 0),
    header_sorted: Color32::from_rgb(40, 40, 40),
    header_text: Color32::WHITE,
    surface: Color32::WHITE,
    row_a: Color32::from_rgb(232, 240, 255),
    control: Color32::WHITE,
    control_hover: Color32::from_rgb(225, 235, 255),
    line: Color32::from_rgb(90, 90, 90),
    text: Color32::BLACK,
    text_weak: Color32::from_rgb(40, 40, 40),
    muted: Color32::from_rgb(70, 70, 70),
    negative: Color32::from_rgb(160, 0, 0),
    green: Color32::from_rgb(0, 100, 0),
    button_green: Color32::from_rgb(0, 100, 0),
    info: Color32::from_rgb(0, 70, 160),
    grey_badge: Color32::from_rgb(60, 60, 60),
    banner: Color32::from_rgb(255, 245, 160),
    banner_text: Color32::BLACK,
    master: Color32::from_rgb(210, 225, 245),
    master_hover: Color32::from_rgb(185, 205, 235),
    totals: Color32::from_rgb(225, 240, 210),
    red_pill: Color32::from_rgb(255, 215, 210),
    red_text: Color32::from_rgb(140, 0, 0),
    balance: Color32::BLACK,
    chart_grid: Color32::from_rgb(200, 200, 200),
    chart_axis: Color32::from_rgb(60, 60, 60),
    title: Color32::BLACK,
    income_band: Color32::from_rgb(225, 240, 210),
    expense_band: Color32::from_rgb(255, 225, 220),
};

static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The mode in use.
pub fn mode() -> Mode {
    match MODE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Mode::Dark,
        2 => Mode::HighContrast,
        _ => Mode::Light,
    }
}

/// The colours of the mode in use.
pub fn ink() -> &'static Ink {
    mode().ink()
}

const SECONDARY_INK: Color32 = Color32::from_rgb(70, 66, 61);

/// The bold and italic families (OB Sans, see `assets/fonts/README.md`).
pub const BOLD: &str = "bold";
pub const ITALIC: &str = "italic";

/// OB Sans for Latin, Greek and Cyrillic, and Noto Sans for other scripts, so every language the
/// app offers looks the same on every computer. Characters none of these has, which only turn up
/// in people's own names, come from the system's fonts.
fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts_for(crate::locale::Language::English));
}

/// Loads the fonts again when the language changes: Chinese, Japanese and Korean share characters
/// but draw them differently, so the current language's own font goes first.
pub fn follow_language(ctx: &egui::Context) {
    let language = crate::locale::language();
    let id = egui::Id::unique("font-language");
    let loaded = ctx.data(|d| d.get_temp::<&'static str>(id)).unwrap_or("en");
    if loaded != language.code() {
        ctx.data_mut(|d| d.insert_temp(id, language.code()));
        if shared_script(language) != shared_script_code(loaded) {
            ctx.set_fonts(fonts_for(language));
        }
    }
}

/// Which of the fonts with shared characters goes first.
fn shared_script(language: crate::locale::Language) -> &'static str {
    shared_script_code(language.code())
}

fn shared_script_code(code: &str) -> &'static str {
    match code {
        "ja" => "NotoSansJP",
        "zh-Hant" => "NotoSansTC",
        "ko" => "NotoSansKR",
        _ => "NotoSansSC",
    }
}

fn fonts_for(language: crate::locale::Language) -> egui::FontDefinitions {
    use std::sync::Arc;
    macro_rules! font {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../assets/fonts/", $name, ".ttf")) as &[u8],
            )
        };
    }
    /// Scripts with a semibold: regular and semibold.
    const SCRIPTS: [[(&str, &[u8]); 2]; 6] = [
        [font!("NotoSansArabic-Regular"), font!("NotoSansArabic-Semibold")],
        [font!("NotoSansHebrew-Regular"), font!("NotoSansHebrew-Semibold")],
        [font!("NotoSansDevanagari-Regular"), font!("NotoSansDevanagari-Semibold")],
        [font!("NotoSansBengali-Regular"), font!("NotoSansBengali-Semibold")],
        [font!("NotoSansGurmukhi-Regular"), font!("NotoSansGurmukhi-Semibold")],
        [font!("NotoSansThai-Regular"), font!("NotoSansThai-Semibold")],
    ];
    const SHARED: [(&str, &[u8]); 4] = [
        font!("NotoSansJP-Regular"),
        font!("NotoSansSC-Regular"),
        font!("NotoSansTC-Regular"),
        font!("NotoSansKR-Regular"),
    ];
    let main = [
        font!("OBSans-Regular"),
        font!("OBSans-Semibold"),
        font!("OBSans-Italic"),
    ];
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in main.into_iter().chain(SCRIPTS.into_iter().flatten()).chain(SHARED) {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let first = shared_script(language);
    let mut shared = SHARED.map(|(name, _)| name);
    shared.sort_by_key(|name| !name.starts_with(first));
    let builtin = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, face, weight) in [
        (egui::FontFamily::Proportional, "OBSans-Regular", 0),
        (egui::FontFamily::Name(BOLD.into()), "OBSans-Semibold", 1),
        (egui::FontFamily::Name(ITALIC.into()), "OBSans-Italic", 0),
    ] {
        let mut names = vec![face.to_owned()];
        names.extend(SCRIPTS.iter().map(|script| script[weight].0.to_owned()));
        names.extend(shared.iter().map(|name| (*name).to_owned()));
        names.extend(builtin.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

/// Text in the semibold face.
/// One line of text cut to `width` with "…" at its reading end. egui always cuts the right side,
/// which is where Arabic or Hebrew text starts, so those lose their last words on the left instead.
pub fn cut_short(
    text: String,
    width: f32,
    layout: impl Fn(String) -> std::sync::Arc<egui::Galley>,
) -> std::sync::Arc<egui::Galley> {
    let galley = layout(text.clone());
    let starts_right = text.chars().rev().find(|c| c.is_alphabetic());
    if !galley.elided || !starts_right.is_some_and(crate::locale::is_rtl_char) {
        return galley;
    }
    let mut rest = text.as_str();
    while let Some((_, shorter)) = rest.split_once(' ') {
        rest = shorter;
        let cut = layout(format!("… {rest}"));
        if !cut.elided && cut.size().x <= width {
            return cut;
        }
    }
    galley
}

pub fn bold(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).family(egui::FontFamily::Name(BOLD.into()))
}

/// Text in the italic face.
pub fn italic(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).family(egui::FontFamily::Name(ITALIC.into()))
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(BOLD.into()))
}

/// Switches Light, Dark or High Contrast, keeping the accent scheme.
pub fn set_mode(ctx: &egui::Context, mode: Mode, scheme: ColorScheme) {
    MODE.store(
        match mode {
            Mode::Light => 0,
            Mode::Dark => 1,
            Mode::HighContrast => 2,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
    set_scheme(ctx, scheme);
}

fn blend(a: Color32, b: Color32, toward_b: f32) -> Color32 {
    a.lerp_to_gamma(b, toward_b)
}

/// The scheme as `mode` shows it.
///
/// Blue is YNAB 4's own look and sets the standard: every other scheme, custom accents included,
/// is fitted so that nothing in it has less contrast than the same thing in Blue. The test
/// `every_scheme_has_at_least_the_contrast_of_blue` lists the pairs.
fn adapt(scheme: ColorScheme, mode: Mode) -> AccentPalette {
    let blue = classic(ColorScheme::Blue.seed(), mode);
    if mode == Mode::HighContrast {
        // YNAB 4's white on azure is too faint for this mode, even in Blue.
        let own = classic(scheme.seed(), mode);
        return legible(if scheme == ColorScheme::Blue { blue } else { fit(own, &blue, mode) }, mode);
    }
    if scheme == ColorScheme::Blue {
        return blue;
    }
    legible(fit(classic(scheme.seed(), mode), &blue, mode), mode)
}

/// YNAB 4's arrangement of a scheme's colours, as Blue is drawn.
fn classic(seed: Seed, mode: Mode) -> AccentPalette {
    let ink = mode.ink();
    let night = Color32::from_rgb(16, 18, 20);
    let (seed, zero_text) = match mode {
        Mode::Light => (seed, ink.muted),
        Mode::Dark => {
            let mut action = seed.action;
            // Lighten until it reads on the dark surface.
            while contrast_between(action, ink.surface) < 4.5 {
                action = blend(action, Color32::WHITE, 0.12);
            }
            let seed = Seed {
                page: blend(seed.page, night, 0.72),
                sidebar: blend(seed.sidebar, night, 0.35),
                sidebar_selection: blend(seed.sidebar_selection, night, 0.5),
                row_selection: blend(seed.action, ink.surface, 0.62),
                action,
                rule: blend(seed.rule, ink.surface, 0.3),
            };
            (seed, ink.text_weak)
        }
        Mode::HighContrast => {
            let seed = Seed {
                page: seed.page,
                sidebar: blend(seed.sidebar, Color32::BLACK, 0.6),
                sidebar_selection: Color32::BLACK,
                row_selection: blend(seed.row_selection, seed.action, 0.2),
                action: accessible_tone(seed.action, 7.0),
                rule: accessible_tone(seed.rule, 4.5),
            };
            (seed, Color32::BLACK)
        }
    };
    let light = mode == Mode::Light;
    let lift = |amount| seed.page.lerp_to_gamma(Color32::WHITE, amount);
    AccentPalette {
        page: seed.page,
        page_text: ink.side_text,
        pill: Color32::from_white_alpha(30),
        pill_hover: Color32::from_white_alpha(52),
        disc: Color32::WHITE,
        plus: seed.page,
        panel_edge: ink.frame_edge,
        sidebar: seed.sidebar,
        sidebar_selection: seed.sidebar_selection,
        row_selection: seed.row_selection,
        group: if light { ink.master } else { seed.row_selection },
        group_hover: if light { ink.master_hover } else { blend(seed.row_selection, seed.page, 0.30) },
        zero_text,
        action: seed.action,
        rule: seed.rule,
        badge: [lift(0.2), seed.action.lerp_to_gamma(seed.page, 0.25)],
        button: lift(0.25),
        month: seed.action.lerp_to_gamma(Color32::WHITE, 0.1),
    }
}

/// The nearest shade of `colour` that passes `enough`, moving towards `end`.
fn shade(colour: Color32, end: Color32, enough: impl Fn(Color32) -> bool) -> Color32 {
    (0..=200)
        .map(|step| colour.lerp_to_gamma(end, step as f32 / 200.0))
        .find(|shade| enough(*shade))
        .unwrap_or(end)
}

/// `colour` made as light or dark as `model`, keeping its hue, and never on the wrong side of it
/// for text in `text`.
fn as_light_as(colour: Color32, model: Color32, text: Color32) -> Color32 {
    let target = contrast_between(text, model);
    let darker = luminance(text) > luminance(model);
    let (away, near) = if darker {
        (Color32::BLACK, Color32::WHITE)
    } else {
        (Color32::WHITE, Color32::BLACK)
    };
    // Past the target first, then back to the last shade that still meets it.
    let start = shade(colour, away, |c| contrast_between(text, c) >= target);
    (0..=400)
        .map(|step| start.lerp_to_gamma(near, step as f32 / 400.0))
        .take_while(|c| contrast_between(text, *c) >= target)
        .last()
        .unwrap_or(start)
}

/// Shades a scheme until it matches Blue wherever text or an edge depends on it.
fn fit(own: AccentPalette, blue: &AccentPalette, mode: Mode) -> AccentPalette {
    let ink = mode.ink();
    let between = contrast_between;
    let sidebar = match mode {
        Mode::Light => {
            // Not so dark that the selected row has no room to be darker still.
            let room = 1.1 * between(blue.sidebar_selection, blue.sidebar);
            let sidebar = shade(own.sidebar, Color32::WHITE, |c| between(Color32::BLACK, c) >= room);
            shade(sidebar, Color32::BLACK, |c| {
                between(ink.side_text, c) >= between(ink.side_text, blue.sidebar)
            })
        }
        _ => as_light_as(own.sidebar, blue.sidebar, ink.side_text),
    };
    let page = match mode {
        Mode::Dark => shade(own.page, Color32::BLACK, |c| {
            between(ink.text, c) >= between(ink.text, blue.page)
                && between(sidebar, c) >= between(blue.sidebar, blue.page)
                && between(ink.frame, c) >= between(ink.frame, blue.page)
        }),
        _ => own.page,
    };
    let sidebar_selection = shade(own.sidebar_selection, Color32::BLACK, |c| {
        between(c, sidebar) >= between(blue.sidebar_selection, blue.sidebar)
            && between(ink.side_text, c) >= between(ink.side_text, blue.sidebar_selection)
    });
    // In Light and High Contrast every scheme keeps YNAB 4's yellow, which stands apart from the
    // pale stripes of the register whatever the scheme.
    let row_selection = match mode {
        Mode::Dark => as_light_as(own.row_selection, blue.row_selection, ink.text),
        _ => blue.row_selection,
    };
    let tint = match mode {
        Mode::Light => own.row_selection,
        Mode::Dark => row_selection,
        Mode::HighContrast => own.row_selection,
    };
    AccentPalette {
        page,
        plus: page,
        sidebar,
        sidebar_selection,
        row_selection,
        group: as_light_as(tint, blue.group, ink.text),
        group_hover: as_light_as(blend(tint, own.page, 0.3), blue.group_hover, ink.text),
        zero_text: if mode == Mode::Light { SECONDARY_INK } else { own.zero_text },
        action: shade(own.action, if ink.dark { Color32::WHITE } else { Color32::BLACK }, |c| {
            between(c, ink.surface) >= between(blue.action, ink.surface)
        }),
        rule: shade(own.rule, if ink.dark { Color32::WHITE } else { Color32::BLACK }, |c| {
            let dotted = |rule: Color32| between(rule.lerp_to_gamma(ink.surface, 0.45), ink.surface);
            between(c, ink.surface) >= between(blue.rule, ink.surface) && dotted(c) >= dotted(blue.rule)
        }),
        month: if ink.dark {
            accessible_tone(own.action, 4.5)
        } else {
            as_light_as(own.action, blue.month, Color32::WHITE)
        },
        ..own
    }
}

/// Redraws what sits straight on the workspace so that it reads on a pale one, where YNAB 4's
/// white on azure would vanish.
fn legible(own: AccentPalette, mode: Mode) -> AccentPalette {
    let ink = mode.ink();
    let solid = accessible_tone(own.action, 7.0);
    let on_page = AccentPalette {
        badge: [solid; 2],
        button: solid,
        ..own
    };
    if ink.dark {
        return on_page;
    }
    // Against both the page and the grey panel, as strongly as Blue's page meets the panel.
    let edge = contrast_between(ColorScheme::Blue.seed().page, ink.frame);
    AccentPalette {
        page_text: ink.text,
        pill: Color32::from_white_alpha(110),
        pill_hover: Color32::from_white_alpha(170),
        disc: solid,
        plus: Color32::WHITE,
        panel_edge: match mode {
            Mode::HighContrast => ink.frame_edge,
            _ => shade(own.page, Color32::BLACK, |c| {
                contrast_between(c, own.page) >= edge && contrast_between(c, ink.frame) >= edge
            }),
        },
        ..on_page
    }
}

/// A pressed control, such as the selected report tab: YNAB 4 shows it darker grey.
pub fn pressed() -> Color32 {
    let ink = ink();
    if ink.dark {
        ink.control.lerp_to_gamma(Color32::WHITE, 0.15)
    } else {
        ink.control.lerp_to_gamma(Color32::BLACK, 0.12)
    }
}

/// Text on a button filled with the action colour: white, or near-black on a light accent.
pub fn on_action(ctx: &egui::Context) -> Color32 {
    let action = accents(ctx).action;
    if contrast_between(Color32::WHITE, action) >= 4.5 {
        Color32::WHITE
    } else {
        Color32::from_rgb(16, 18, 20)
    }
}

fn contrast_between(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub fn set_scheme(ctx: &egui::Context, scheme: ColorScheme) {
    let mode = mode();
    let ink = mode.ink();
    let palette = adapt(scheme, mode);
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("accent_palette"), palette));
    let mut v = if ink.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = palette.page;
    v.window_fill = ink.surface;
    v.extreme_bg_color = ink.surface;
    v.faint_bg_color = ink.row_a;
    v.override_text_color = Some(ink.text);
    v.error_fg_color = ink.negative;
    v.hyperlink_color = palette.action;
    v.selection.bg_fill = palette.row_selection;
    v.selection.stroke = Stroke::new(1.0, palette.sidebar_selection);
    // Rounded controls throughout, like the dialogs and panels they sit in.
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        // YNAB 4's fields, lists and buttons are only slightly rounded.
        widget.corner_radius = CornerRadius::same(4);
    }
    v.menu_corner_radius = CornerRadius::same(5);
    v.window_corner_radius = CornerRadius::same(5);
    // Menus and lists float on the soft shadow YNAB 4's (macOS's) menus have.
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(70),
    };
    v.widgets.inactive.weak_bg_fill = ink.control;
    v.widgets.inactive.bg_fill = ink.control;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, ink.frame_edge);
    v.widgets.hovered.weak_bg_fill = ink.control_hover;
    v.widgets.hovered.bg_fill = ink.control_hover;
    v.window_stroke = Stroke::new(1.0, ink.frame_edge);
    if mode == Mode::HighContrast {
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::BLACK);
        v.widgets.hovered.bg_stroke = Stroke::new(2.0, Color32::BLACK);
        v.selection.stroke = Stroke::new(2.0, Color32::BLACK);
    }
    // The register and budget measure their own rows and columns to YNAB 4's sizes.
    v.table.cell_margin = egui::Margin::ZERO;
    v.table.striped = false;
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.request_repaint();
}

pub fn apply(ctx: &egui::Context, scheme: ColorScheme) {
    install_fonts(ctx);
    set_scheme(ctx, scheme);
    ctx.global_style_mut(|s| {
        use egui::TextStyle;
        s.spacing.button_padding = Vec2::new(10.0, 4.0);
        // Every screen is laid out around these gaps, so don't follow egui's own defaults.
        s.spacing.item_spacing = Vec2::new(8.0, 3.0);
        // Text isn't selectable in YNAB 4, and selectable labels would swallow clicks meant for
        // the header or row behind them.
        s.interaction.selectable_labels = false;
        // egui fades scrolled edges into the window colour (blue here), which YNAB 4 never does.
        s.spacing.scroll.fade.strength = 0.0;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.5));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.0));
        s.text_styles
            .insert(TextStyle::Heading, FontId::proportional(21.0));
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(12.5));
    });
}

/// The space around each cell of a dialog's table.
pub const CELL_MARGIN: egui::Margin = egui::Margin {
    left: 4,
    right: 4,
    top: 1,
    bottom: 2,
};

/// The space inside a dialog's or popover's edge. The title and button bands reach out over it
/// to the edge, as YNAB 4's do.
pub const OVERLAY_MARGIN: f32 = 16.0;

/// Shared surface for desktop dialogs and anchored editors: YNAB 4's white sheet with a grey
/// edge and a soft shadow, a grey title band on top and a grey button band below.
pub fn overlay_frame(_ctx: &egui::Context) -> egui::Frame {
    egui::Frame::new()
        .fill(ink().surface)
        .stroke(Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3)))
        .corner_radius(5)
        .inner_margin(egui::Margin::same(OVERLAY_MARGIN as i8))
        .shadow(egui::epaint::Shadow {
            offset: [0, 4],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(100),
        })
}

pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let mut modal = egui::Modal::new(id).frame(overlay_frame(ctx));
    // YNAB 4 dims everything behind a dialog under a slate veil.
    modal.backdrop_color = Color32::from_rgba_unmultiplied(60, 74, 82, 175);
    modal
}

/// Dims the window behind a dialog shown as an egui window (not a modal), as YNAB 4 dims
/// everything behind its dialogs. Call [`raise`] with the window once it is shown.
pub fn dim_behind(ctx: &egui::Context) {
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("jb-dialog-dim"));
    ctx.layer_painter(layer).rect_filled(
        ctx.content_rect(),
        0,
        Color32::from_rgba_unmultiplied(60, 74, 82, 175),
    );
    ctx.memory_mut(|m| m.areas_mut().move_to_top(layer));
}

/// Brings a dialog window back above the veil [`dim_behind`] laid down.
pub fn raise<R>(ctx: &egui::Context, shown: &Option<egui::InnerResponse<R>>) {
    if let Some(shown) = shown {
        let layer = shown.response.layer_id;
        ctx.memory_mut(|m| m.areas_mut().move_to_top(layer));
    }
}

/// YNAB 4's band grey, behind dialog titles and buttons.
pub fn band_grey() -> Color32 {
    if ink().dark {
        ink().frame
    } else {
        Color32::from_rgb(231, 231, 231)
    }
}

/// The line under a title band and over a button band.
fn band_line() -> Color32 {
    ink().frame_edge
}

/// The frame's edge around `ui`'s content, for bands that run to it.
fn overlay_edges(ui: &egui::Ui) -> (f32, f32) {
    let r = ui.max_rect();
    (r.min.x - OVERLAY_MARGIN + 1.0, r.max.x + OVERLAY_MARGIN - 1.0)
}

/// A dialog's title: regular dark grey text on a grey band across the top, ruled off below.
pub fn overlay_heading(ui: &mut egui::Ui, title: impl Into<String>) {
    let (left, right) = overlay_edges(ui);
    // From the frame's own edge: the cursor has already moved on by the spacing after `set_width`.
    let content_top = ui.max_rect().min.y;
    let top = content_top - OVERLAY_MARGIN + 1.0;
    let slot = ui.painter().add(egui::Shape::Noop);
    // The title sits up in the margin, centred on its band. It is painted rather than laid out
    // there: moving the cursor above the content would make the frame itself taller.
    let title = title.into();
    let mut job = egui::text::LayoutJob::simple(
        title.clone(),
        FontId::proportional(17.0),
        ink().title,
        ui.available_width(),
    );
    job.wrap.break_anywhere = false;
    let galley = ui.painter().layout_job(job);
    let bottom = top + galley.size().y + 14.0;
    let (_, heading) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), (bottom - ui.cursor().min.y).max(0.0)),
        Sense::hover(),
    );
    crate::access::text(&heading, &title);
    let text_top = top + (bottom - top - galley.size().y) / 2.0;
    let band = Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::epaint::RectShape::filled(
                band,
                CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: 0,
                    se: 0,
                },
                band_grey(),
            )
            .into(),
            egui::Shape::line_segment(
                [band.left_bottom(), band.right_bottom()],
                Stroke::new(1.0, band_line()),
            ),
        ]),
    );
    ui.painter()
        .galley(egui::pos2(ui.max_rect().min.x, text_top), galley, ink().title);
    ui.add_space(14.0);
}

/// A thin rule between sections of a dialog, as YNAB 4 separates its questions.
pub fn overlay_rule(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, ink().line));
    ui.add_space(6.0);
}

pub const ACTION_BUTTON_HEIGHT: f32 = 26.0;
/// Dialog buttons are at least this wide, so short labels such as "OK" don't look cramped.
pub const ACTION_BUTTON_MIN_WIDTH: f32 = 64.0;

/// What a [`Glass`] button is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GlassKind {
    Primary,
    Secondary,
    Danger,
}

/// A [`tick_box`] with its label beside it; clicking either ticks it.
pub fn tick_label(ui: &mut egui::Ui, ticked: &mut bool, label: impl Into<egui::WidgetText>) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let mut resp = tick_box(ui, ticked);
        let text = ui.add(egui::Label::new(label).sense(Sense::click()));
        if text.clicked() {
            *ticked = !*ticked;
            resp.mark_changed();
        }
        resp | text
    })
    .inner
}

/// The small round badge YNAB 4 puts on some buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GlassIcon {
    /// A white tick on green: Done, Save.
    Check,
    /// A white cross on red: Cancel in a popover.
    Cross,
    /// A white cross on dark grey: Cancel under a new transaction.
    Dismiss,
    /// A white plus on green: Add Category.
    Plus,
}

/// YNAB 4's button: a glass face with semibold dark grey text, sometimes led by a badge.
#[must_use]
pub struct Glass {
    text: String,
    kind: GlassKind,
    icon: Option<GlassIcon>,
    min: Vec2,
}

impl Glass {
    pub fn new(text: impl Into<String>, kind: GlassKind) -> Self {
        Self {
            text: text.into(),
            kind,
            icon: None,
            min: Vec2::new(ACTION_BUTTON_MIN_WIDTH, ACTION_BUTTON_HEIGHT),
        }
    }
    pub fn min_size(mut self, min: Vec2) -> Self {
        self.min = min;
        self
    }
    pub fn icon(mut self, icon: GlassIcon) -> Self {
        self.icon = Some(icon);
        self
    }
}

fn paint_badge(p: &egui::Painter, c: egui::Pos2, icon: GlassIcon, enabled: bool) {
    let fill = match icon {
        GlassIcon::Check | GlassIcon::Plus => Color32::from_rgb(70, 160, 45),
        GlassIcon::Cross => Color32::from_rgb(205, 52, 45),
        GlassIcon::Dismiss => Color32::from_rgb(70, 72, 74),
    };
    let fill = if enabled { fill } else { fill.gamma_multiply(0.45) };
    p.circle_filled(c, 7.0, fill);
    let s = Stroke::new(1.9, Color32::WHITE);
    match icon {
        GlassIcon::Check => {
            p.add(egui::Shape::line(
                vec![c + Vec2::new(-3.5, 0.2), c + Vec2::new(-1.0, 2.8), c + Vec2::new(3.6, -2.6)],
                s,
            ));
        }
        GlassIcon::Plus => {
            p.line_segment([c - Vec2::new(3.6, 0.0), c + Vec2::new(3.6, 0.0)], s);
            p.line_segment([c - Vec2::new(0.0, 3.6), c + Vec2::new(0.0, 3.6)], s);
        }
        GlassIcon::Cross | GlassIcon::Dismiss => {
            p.line_segment([c + Vec2::new(-2.8, -2.8), c + Vec2::new(2.8, 2.8)], s);
            p.line_segment([c + Vec2::new(-2.8, 2.8), c + Vec2::new(2.8, -2.8)], s);
        }
    }
}

impl egui::Widget for Glass {
    fn ui(self, ui: &mut egui::Ui) -> Response {
        let enabled = ui.is_enabled();
        let colour = match (enabled, self.kind) {
            (false, _) => ink().muted,
            (true, GlassKind::Danger) => ink().negative,
            (true, _) => ink().text,
        };
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.clone(), bold_font(14.0), colour);
        let badge = if self.icon.is_some() { 20.0 } else { 0.0 };
        let size = Vec2::new(
            (12.0 + badge + galley.size().x + 12.0).max(self.min.x),
            self.min.y.max(22.0),
        );
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &self.text));
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let down = resp.is_pointer_button_down_on();
            let top = if down { pressed() } else { glass_top(resp.hovered(), enabled) };
            gloss(p, rect, 4, top, Shade::Glass);
            let edge = if resp.has_focus() {
                Stroke::new(2.0, accents(ui.ctx()).action)
            } else {
                Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3))
            };
            p.rect_stroke(rect, 4, edge, StrokeKind::Inside);
            let content = badge + galley.size().x;
            let mut x = rect.center().x - content / 2.0;
            if let Some(icon) = self.icon {
                paint_badge(p, egui::pos2(x + 7.0, rect.center().y), icon, enabled);
                x += badge;
            }
            p.galley(
                egui::pos2(x, rect.center().y - galley.size().y / 2.0),
                galley,
                colour,
            );
        }
        resp.on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Default
        })
    }
}

/// The main action of a dialog or banner.
pub fn primary_button(_ui: &egui::Ui, label: &str) -> Glass {
    Glass::new(label, GlassKind::Primary)
}

/// Any other dialog action, such as Cancel.
pub fn secondary_button(label: &str) -> Glass {
    Glass::new(label, GlassKind::Secondary)
}

/// An action that removes or replaces data: red words on the same glass.
pub fn danger_button(label: &str) -> Glass {
    Glass::new(label, GlassKind::Danger)
}

/// The main action inside a grid row or popover, where a full-height button would not fit.
pub fn compact_primary_button(ui: &egui::Ui, label: &str) -> Glass {
    primary_button(ui, label).min_size(Vec2::new(48.0, 22.0))
}

/// Any other action inside a grid row or popover.
pub fn compact_secondary_button(label: &str) -> Glass {
    secondary_button(label).min_size(Vec2::new(48.0, 22.0))
}

/// A popover's Done or Save: YNAB 4 leads it with a green tick.
pub fn done_button(label: &str) -> Glass {
    Glass::new(label, GlassKind::Primary)
        .icon(GlassIcon::Check)
        .min_size(Vec2::new(56.0, 24.0))
}

/// A popover's Cancel: led by a red cross.
pub fn cancel_button(label: &str) -> Glass {
    Glass::new(label, GlassKind::Secondary)
        .icon(GlassIcon::Cross)
        .min_size(Vec2::new(56.0, 24.0))
}

/// A red link with a red minus badge, like YNAB 4's "Delete this category".
pub fn danger_link(ui: &mut egui::Ui, label: &str) -> Response {
    badge_link(ui, label, ink().negative, |p, c| {
        p.circle_filled(c, 6.5, Color32::from_rgb(205, 52, 45));
        p.line_segment(
            [c - Vec2::new(3.2, 0.0), c + Vec2::new(3.2, 0.0)],
            Stroke::new(1.8, Color32::WHITE),
        );
    })
}

/// A blue link with an eye badge, like YNAB 4's "Hide this category".
pub fn hide_link(ui: &mut egui::Ui, label: &str) -> Response {
    let blue = accents(ui.ctx()).action;
    badge_link(ui, label, blue, |p, c| {
        p.circle_filled(c, 6.5, blue);
        p.add(egui::epaint::EllipseShape::filled(c, Vec2::new(4.4, 2.8), Color32::WHITE));
        p.circle_filled(c, 1.5, blue);
    })
}

/// An underlined link in `colour`, led by a round badge that `badge` paints around its centre.
fn badge_link(
    ui: &mut egui::Ui,
    label: &str,
    colour: Color32,
    badge: impl FnOnce(&egui::Painter, egui::Pos2),
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(13.5), colour);
    let size = Vec2::new(20.0 + galley.size().x, galley.size().y.max(16.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, ui.is_enabled(), label));
    let p = ui.painter();
    badge(p, egui::pos2(rect.min.x + 7.0, rect.center().y));
    let text_pos = egui::pos2(rect.min.x + 18.0, rect.center().y - galley.size().y / 2.0);
    let under = text_pos.y + galley.size().y - 2.0;
    let width = galley.size().x;
    p.galley(text_pos, galley, colour);
    p.line_segment(
        [egui::pos2(text_pos.x, under), egui::pos2(text_pos.x + width, under)],
        Stroke::new(1.0, colour),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The row of buttons that ends a dialog: a grey band across the bottom, ruled off above, the
/// buttons against its right edge eight points apart. Add them right to left, the main action
/// first.
pub fn dialog_footer<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(14.0);
    let (left, right) = overlay_edges(ui);
    let top = ui.cursor().min.y;
    let slot = ui.painter().add(egui::Shape::Noop);
    ui.add_space(10.0);
    // One button high: a right-to-left layout otherwise takes all the height it is offered,
    // which in an auto-sized window leaves a gap above and below the buttons.
    let inner = ui
        .allocate_ui_with_layout(
            Vec2::new(ui.available_width(), ACTION_BUTTON_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui)
            },
        )
        .inner;
    let bottom = ui.min_rect().max.y + OVERLAY_MARGIN - 1.0;
    let band = Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::epaint::RectShape::filled(
                band,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 4,
                    se: 4,
                },
                band_grey(),
            )
            .into(),
            egui::Shape::line_segment(
                [band.left_top(), band.right_top()],
                Stroke::new(1.0, band_line()),
            ),
        ]),
    );
    inner
}

/// A popover's pointer: a small triangle from the frame's edge to `tip`, in the frame's colours.
pub fn popover_arrow(p: &egui::Painter, tip: egui::Pos2, up: bool, fill: Color32) {
    let h = 9.0;
    let (base_y, dir) = if up { (tip.y + h, 1.0) } else { (tip.y - h, -1.0) };
    let pts = vec![
        tip,
        egui::pos2(tip.x + h, base_y),
        egui::pos2(tip.x - h, base_y),
    ];
    p.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    let edge = Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3));
    p.line_segment([egui::pos2(tip.x - h, base_y), tip], edge);
    p.line_segment([tip, egui::pos2(tip.x + h, base_y)], edge);
    // Cover the frame's edge where the arrow joins it.
    p.line_segment(
        [
            egui::pos2(tip.x - h + 1.5, base_y + dir * 0.5),
            egui::pos2(tip.x + h - 1.5, base_y + dir * 0.5),
        ],
        Stroke::new(2.0, fill),
    );
}

/// The grey bar heading a drop-down list, like YNAB 4's "Memorized Payees". It reaches the
/// popup's edges over its margin.
pub fn list_header(ui: &mut egui::Ui, title: &str) {
    let m = ui.style().spacing.menu_margin;
    let width = ui.available_width().max(160.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let band = Rect::from_min_max(
        egui::pos2(r.min.x - f32::from(m.left), r.min.y - f32::from(m.top)),
        egui::pos2(r.max.x + f32::from(m.right), r.max.y),
    );
    let p = ui.painter();
    p.rect_filled(
        band,
        CornerRadius {
            nw: 4,
            ne: 4,
            sw: 0,
            se: 0,
        },
        if ink().dark { ink().frame } else { Color32::from_rgb(223, 223, 225) },
    );
    p.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(1.0, ink().frame_edge));
    p.text(
        egui::pos2(r.min.x + 2.0, r.center().y - 2.0),
        Align2::LEFT_CENTER,
        title,
        bold_font(13.0),
        ink().text,
    );
    ui.add_space(3.0);
    // The list under it is set small and tight, as YNAB 4's are.
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.5));
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.5));
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.spacing_mut().button_padding.y = 1.0;
}

/// The grey strip closing a drop-down list, holding a small button such as YNAB 4's
/// "Edit Payees". It reaches the popup's edges over its margin.
pub fn list_footer<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let m = ui.style().spacing.menu_margin;
    ui.add_space(3.0);
    let top = ui.cursor().min.y;
    let slot = ui.painter().add(egui::Shape::Noop);
    ui.add_space(4.0);
    let inner = ui.horizontal(|ui| add(ui)).inner;
    let r = ui.min_rect();
    let band = Rect::from_min_max(
        egui::pos2(r.min.x - f32::from(m.left), top),
        egui::pos2(r.max.x + f32::from(m.right), r.max.y + f32::from(m.bottom)),
    );
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::epaint::RectShape::filled(
                band,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 4,
                    se: 4,
                },
                if ink().dark { ink().frame } else { Color32::from_rgb(231, 231, 233) },
            )
            .into(),
            egui::Shape::line_segment([band.left_top(), band.right_top()], Stroke::new(1.0, ink().frame_edge)),
        ]),
    );
    inner
}

/// A greyed heading inside a menu, like YNAB 4's "Fill in all empty budget cells with:".
pub fn menu_heading(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(13.5)
            .color(ink().muted),
    );
}

/// YNAB 4's orange for the row being entered or edited.
pub fn entry_orange() -> Color32 {
    Color32::from_rgb(244, 168, 92)
}

/// The pale orange stripes under the row being entered or edited, drawn in window coordinates
/// so neighbouring cells line up.
pub fn hatch(p: &egui::Painter, r: Rect) {
    p.add(egui::Shape::Vec(hatch_shapes(r)));
}

/// [`hatch`] as shapes, for painting into a slot reserved before the content on top.
pub fn hatch_shapes(r: Rect) -> Vec<egui::Shape> {
    let (a, b) = if ink().dark {
        (Color32::from_rgb(70, 56, 40), Color32::from_rgb(58, 47, 36))
    } else {
        (Color32::from_rgb(255, 247, 233), Color32::from_rgb(254, 236, 214))
    };
    let mut shapes = vec![egui::Shape::rect_filled(r, 0, a)];
    let step = 12.0;
    let lean = r.height();
    let mut x = (r.min.x / step).floor() * step - lean;
    while x < r.max.x {
        // Each stripe: a band 6 points wide leaning right, cut to the rectangle.
        let stripe = clip_to(
            &[
                egui::pos2(x, r.max.y),
                egui::pos2(x + 6.0, r.max.y),
                egui::pos2(x + 6.0 + lean, r.min.y),
                egui::pos2(x + lean, r.min.y),
            ],
            r,
        );
        if stripe.len() >= 3 {
            shapes.push(egui::Shape::convex_polygon(stripe, b, Stroke::NONE));
        }
        x += step;
    }
    shapes
}

/// Cuts a convex polygon to a rectangle (Sutherland–Hodgman).
fn clip_to(points: &[egui::Pos2], r: Rect) -> Vec<egui::Pos2> {
    let mut out = points.to_vec();
    type Inside = fn(egui::Pos2, Rect) -> bool;
    type Cross = fn(egui::Pos2, egui::Pos2, Rect) -> egui::Pos2;
    let edges: [(Inside, Cross); 4] = [
        (|p, r| p.x >= r.min.x, |a, b, r| a + (b - a) * ((r.min.x - a.x) / (b.x - a.x))),
        (|p, r| p.x <= r.max.x, |a, b, r| a + (b - a) * ((r.max.x - a.x) / (b.x - a.x))),
        (|p, r| p.y >= r.min.y, |a, b, r| a + (b - a) * ((r.min.y - a.y) / (b.y - a.y))),
        (|p, r| p.y <= r.max.y, |a, b, r| a + (b - a) * ((r.max.y - a.y) / (b.y - a.y))),
    ];
    for (inside, cross) in edges {
        let input = std::mem::take(&mut out);
        for (i, &cur) in input.iter().enumerate() {
            let prev = input[(i + input.len() - 1) % input.len()];
            match (inside(prev, r), inside(cur, r)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cross(prev, cur, r)),
                (false, true) => {
                    out.push(cross(prev, cur, r));
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

pub fn guide_frame(ctx: &egui::Context) -> egui::Frame {
    overlay_frame(ctx)
        .fill(blend(ink().surface, accents(ctx).action, 0.08))
        .inner_margin(egui::Margin::symmetric(16, 10))
        .corner_radius(8)
        .shadow(egui::epaint::Shadow::NONE)
}

/// A rounded light-grey panel like YNAB 4's register frame.
pub fn panel(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::new()
        .fill(ink().frame)
        .stroke(Stroke::new(1.0, accents(ctx).panel_edge))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
}

/// A sidebar block: the darker translucent blue box YNAB 4 groups accounts in.
pub fn side_panel(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::new()
        .fill(accents(ctx).sidebar)
        // YNAB 4 edges each box in a deeper blue.
        .stroke(Stroke::new(1.0, accents(ctx).page.lerp_to_gamma(Color32::BLACK, 0.3)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
}

fn badge_rect(ui: &mut egui::Ui, size: Vec2) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    (rect, resp.on_hover_cursor(egui::CursorIcon::PointingHand))
}

/// The cleared column: a green "C" when cleared, a grey outlined "C" when not, and a green
/// padlock when reconciled.
pub fn cleared_badge(ui: &mut egui::Ui, cleared: bool, reconciled: bool) -> Response {
    let (rect, resp) = badge_rect(ui, Vec2::new(20.0, 18.0));
    let p = ui.painter();
    let r = CornerRadius::same(3);
    if reconciled || cleared {
        p.rect_filled(rect, r, ink().green);
    } else {
        p.rect_filled(rect, r, ink().surface);
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.0, ink().grey_badge),
            StrokeKind::Inside,
        );
    }
    if reconciled {
        // A small padlock: the shackle, then the body.
        let c = rect.center();
        p.circle_stroke(
            c + Vec2::new(0.0, -2.0),
            3.0,
            Stroke::new(1.5, Color32::WHITE),
        );
        p.rect_filled(
            Rect::from_center_size(c + Vec2::new(0.0, 2.0), Vec2::new(9.0, 6.0)),
            CornerRadius::same(1),
            Color32::WHITE,
        );
    } else {
        let colour = if cleared { Color32::WHITE } else { ink().muted };
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "C",
            FontId::proportional(13.0),
            colour,
        );
    }
    if reconciled {
        crate::access::toggle(&resp, crate::locale::tr("Reconciled"), true);
    } else {
        crate::access::toggle(&resp, crate::locale::tr("Cleared"), cleared);
    }
    resp
}

/// YNAB 4's blue ⓘ, shown on transactions waiting for approval.
pub fn info_icon(ui: &mut egui::Ui) -> Response {
    let (rect, resp) = badge_rect(ui, Vec2::new(18.0, 18.0));
    let p = ui.painter();
    p.circle_filled(rect.center(), 8.0, ink().info);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "i",
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    crate::access::button(&resp, crate::locale::tr("Needs approval"));
    resp
}

/// The flag column: a small coloured flag, or nothing.
/// YNAB 4's flag colours, in its order.
pub const FLAGS: [&str; 6] = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple"];

fn flag_colour(colour: Option<&str>) -> Color32 {
    match colour {
        Some("Red") => Color32::from_rgb(214, 54, 45),
        Some("Orange") => Color32::from_rgb(240, 140, 30),
        Some("Yellow") => Color32::from_rgb(245, 205, 40),
        Some("Green") => Color32::from_rgb(90, 170, 40),
        Some("Blue") => Color32::from_rgb(40, 130, 210),
        Some("Purple") => Color32::from_rgb(140, 70, 180),
        _ => ink().grey_badge,
    }
}

/// A transaction's flag: its colour, or grey when it has none. Clicking it opens `flag_menu`.
pub fn flag(ui: &mut egui::Ui, colour: Option<&str>) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(18.0, 14.0), Sense::click());
    paint_pennant(
        ui.painter(),
        Rect::from_min_size(rect.min + Vec2::new(1.0, 2.5), Vec2::new(16.0, 9.0)),
        flag_colour(colour),
    );
    response
}

/// YNAB 4's flag: a small banner with a notch cut into its right end, edged a shade darker.
pub fn paint_pennant(p: &egui::Painter, r: Rect, colour: Color32) {
    let notch = 4.0;
    let (x0, x1, y0, y1, ym) = (r.min.x, r.max.x, r.min.y, r.max.y, r.center().y);
    let mut mesh = egui::Mesh::default();
    for pos in [
        egui::pos2(x0, y0),
        egui::pos2(x1, y0),
        egui::pos2(x1 - notch, ym),
        egui::pos2(x1, y1),
        egui::pos2(x0, y1),
        egui::pos2(x1 - notch, y0),
        egui::pos2(x1 - notch, y1),
    ] {
        mesh.colored_vertex(pos, colour);
    }
    // The body, then the two tails either side of the notch.
    mesh.add_triangle(0, 5, 6);
    mesh.add_triangle(0, 6, 4);
    mesh.add_triangle(5, 1, 2);
    mesh.add_triangle(2, 3, 6);
    p.add(mesh);
    let edge = Stroke::new(1.0, colour.lerp_to_gamma(Color32::BLACK, 0.12));
    p.add(egui::Shape::closed_line(
        vec![
            egui::pos2(x0 + 0.5, y0 + 0.5),
            egui::pos2(x1 - 0.5, y0 + 0.5),
            egui::pos2(x1 - notch, ym),
            egui::pos2(x1 - 0.5, y1 - 0.5),
            egui::pos2(x0 + 0.5, y1 - 0.5),
        ],
        edge,
    ));
}

/// YNAB 4's grey checkbox: a 13-point bead with a dark tick.
pub fn tick_box(ui: &mut egui::Ui, ticked: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::click());
    if resp.clicked() {
        *ticked = !*ticked;
        resp.mark_changed();
    }
    let on = *ticked;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, ""));
    let p = ui.painter();
    let r = Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    let top = if resp.hovered() {
        Color32::WHITE
    } else {
        ink().control.lerp_to_gamma(Color32::WHITE, 0.6)
    };
    gloss(p, r, 2, top, Shade::Bead);
    p.rect_stroke(
        r,
        2,
        Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.33)),
        StrokeKind::Inside,
    );
    if on {
        let c = r.center();
        p.add(egui::Shape::line(
            vec![c + Vec2::new(-3.5, 0.0), c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.0, -3.5)],
            Stroke::new(2.0, ink().text),
        ));
    }
    resp
}

/// The flag choices, each with its colour, then No flag. Returns the choice, `Some(None)` for
/// No flag.
pub fn flag_menu(ui: &mut egui::Ui, current: Option<&str>) -> Option<Option<String>> {
    let mut chosen = None;
    let choices = FLAGS.iter().map(|f| Some(*f)).chain(std::iter::once(None));
    for choice in choices {
        let label = crate::locale::tr(choice.unwrap_or("Remove Flag"));
        // YNAB 4's flag menu: small rows, each led by its banner, the pointed-at row in blue.
        let (rect, response) = ui.allocate_exact_size(Vec2::new(150.0, 23.0), Sense::click());
        let hot = response.hovered();
        if hot {
            ui.painter().rect_filled(rect, CornerRadius::same(2), accents(ui.ctx()).action);
        } else if choice == current {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), accents(ui.ctx()).row_selection);
        }
        let swatch = Rect::from_min_size(
            egui::pos2(rect.min.x + 6.0, rect.center().y - 4.5),
            Vec2::new(16.0, 9.0),
        );
        paint_pennant(ui.painter(), swatch, flag_colour(choice));
        ui.painter().text(
            egui::pos2(swatch.max.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            if hot { Color32::WHITE } else { ink().text },
        );
        crate::access::button(&response, label);
        if response.clicked() {
            chosen = Some(choice.map(str::to_owned));
        }
    }
    chosen
}

/// A green-edged button with a "+" box, like YNAB 4's "Add a new transaction".
pub fn add_button(ui: &mut egui::Ui, label: &str, symbol: Icon) -> Response {
    add_tab(ui, label, symbol, 4)
}

/// YNAB 4's "Add a new transaction" and "Make a transfer": glass tabs hanging square-topped
/// under the grid, each led by a green square.
pub fn add_tab(ui: &mut egui::Ui, label: &str, symbol: Icon, radius: u8) -> Response {
    let font = bold_font(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, ink().text);
    let size = Vec2::new(32.0 + 12.0 + galley.size().x + 12.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    // Square-topped when hanging off the grid (radius 0); otherwise a rounded button.
    let corners = if radius == 0 {
        CornerRadius::ZERO
    } else {
        CornerRadius::same(radius)
    };
    gloss(p, rect, corners, glass_top(resp.hovered(), true), Shade::Glass);
    let icon = Rect::from_min_size(rect.min, Vec2::new(32.0, rect.height()));
    gloss(
        p,
        icon,
        CornerRadius {
            nw: radius,
            sw: radius,
            ..CornerRadius::ZERO
        },
        ink().button_green.lerp_to_gamma(Color32::WHITE, 0.08),
        Shade::Fall,
    );
    p.rect_stroke(
        rect,
        corners,
        Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.2)),
        StrokeKind::Inside,
    );
    paint_icon(p, icon, symbol, Color32::WHITE);
    p.galley(
        egui::pos2(icon.max.x + 12.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink().text,
    );
    crate::access::button(&resp, label);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Paints a grid cell's background edge to edge, so rows read as bands.
/// YNAB 4's padlock, as on its show/hide reconciled button: a shackle above a body.
pub fn paint_padlock(p: &egui::Painter, c: egui::Pos2, colour: Color32) {
    p.circle_stroke(c + Vec2::new(0.0, -3.0), 4.0, Stroke::new(1.8, colour));
    p.rect_filled(
        Rect::from_center_size(c + Vec2::new(0.0, 3.0), Vec2::new(12.0, 9.0)),
        CornerRadius::same(2),
        colour,
    );
}

/// A grid heading: YNAB 4 shades it from a lighter top to `colour` at the bottom.
pub fn header_fill(ui: &mut egui::Ui, colour: Color32) {
    let rect = ui.max_rect().expand2(Vec2::new(4.0, 2.0));
    let top = colour.lerp_to_gamma(Color32::WHITE, 0.12);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), colour);
    mesh.colored_vertex(rect.left_bottom(), colour);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

/// The fine grain YNAB 4 gives its blue window and sidebar boxes: a tile of faint light and
/// dark specks (drawn here, not taken from YNAB), repeated across `rect` one speck per pixel.
pub fn grain(p: &egui::Painter, rect: Rect, radius: u8, strength: f32) {
    const SIZE: usize = 128;
    let ctx = p.ctx();
    let id = egui::Id::unique("jb-grain-texture");
    let tex = ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        // A small xorshift so the tile is the same on every run.
        let mut seed: u32 = 0x9e37_79b9;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let mut pixels = Vec::with_capacity(SIZE * SIZE);
        for y in 0..SIZE {
            // Faint horizontal and vertical threads, like linen, under the random specks.
            let row = (next() % 3) as i32 - 1;
            for x in 0..SIZE {
                let column = if x % 2 == 0 { 1 } else { -1 };
                let v = (next() % 21) as i32 - 10 + 2 * row + column - if y % 3 == 0 { 1 } else { 0 };
                let a = (v.unsigned_abs().min(12) * 2) as u8;
                pixels.push(if v >= 0 {
                    Color32::from_white_alpha(a)
                } else {
                    Color32::from_black_alpha(a)
                });
            }
        }
        let image = egui::ColorImage::new([SIZE, SIZE], pixels);
        let handle = ctx.load_texture(
            "jb-grain",
            image,
            egui::TextureOptions {
                magnification: egui::TextureFilter::Nearest,
                minification: egui::TextureFilter::Nearest,
                wrap_mode: egui::TextureWrapMode::Repeat,
                mipmap_mode: None,
            },
        );
        ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
        handle
    });
    let ppp = ctx.pixels_per_point();
    let uv = Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        rect.size() * ppp / SIZE as f32,
    );
    // The tile's specks are at most 24/255; `strength` 1.0 scales them to YNAB 4's window grain
    // (about ±2 levels).
    let tint = Color32::from_white_alpha((strength.clamp(0.0, 3.0) * 85.0) as u8);
    p.add(egui::epaint::RectShape::filled(rect, CornerRadius::same(radius), tint).with_texture(tex.id(), uv));
}

/// Which shading `gloss` paints.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shade {
    /// YNAB 4's buttons: light glass, the lower half a step darker.
    Glass,
    /// A plain fall from `colour` to about a fifth darker (selected rows, cards, the month strip).
    Fall,
    /// YNAB 4's checkbox: darkening to two thirds of the way down, then lighter again.
    Bead,
}

fn shade_texture(ctx: &egui::Context, shade: Shade) -> egui::TextureId {
    const H: usize = 64;
    let id = egui::Id::unique(match shade {
        Shade::Glass => "jb-shade-glass",
        Shade::Fall => "jb-shade-fall",
        Shade::Bead => "jb-shade-bead",
    });
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t.id();
    }
    let pixels = (0..H)
        .map(|y| {
            let t = y as f32 / (H - 1) as f32;
            // Measured off YNAB 4's buttons (232 → 215, then 206 → 196) and selected sidebar row.
            let v = match shade {
                Shade::Glass if t < 0.5 => 1.0 - 0.073 * (t / 0.5),
                Shade::Glass => 0.888 - 0.043 * ((t - 0.5) / 0.5),
                Shade::Fall => 1.0 - 0.22 * t,
                // 249 → 171 two thirds down → 213 (YNAB 4's row checkbox).
                Shade::Bead if t < 0.67 => 1.0 - 0.313 * (t / 0.67),
                Shade::Bead => 0.687 + 0.168 * ((t - 0.67) / 0.33),
            };
            let g = (v * 255.0).round() as u8;
            Color32::from_rgb(g, g, g)
        })
        .collect();
    let handle = ctx.load_texture(
        "jb-shade",
        egui::ColorImage::new([1, H], pixels),
        egui::TextureOptions::LINEAR,
    );
    let tex = handle.id();
    ctx.data_mut(|d| d.insert_temp(id, handle));
    tex
}

/// Fills `rect` (with rounded corners) shaded from `colour` at the top.
pub fn gloss(p: &egui::Painter, rect: Rect, radius: impl Into<CornerRadius>, colour: Color32, shade: Shade) {
    let tex = shade_texture(p.ctx(), shade);
    p.add(
        egui::epaint::RectShape::filled(rect, radius, colour)
            .with_texture(tex, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))),
    );
}

/// The top colour of a YNAB 4 glass button: the control grey, lifted when hovered.
pub fn glass_top(hovered: bool, enabled: bool) -> Color32 {
    if hovered && enabled {
        ink().control.lerp_to_gamma(Color32::WHITE, 0.5)
    } else {
        ink().control
    }
}

/// Paints text with the 1-point dark shadow YNAB 4 puts under white sidebar text.
pub fn shadowed(p: &egui::Painter, pos: egui::Pos2, galley: std::sync::Arc<egui::Galley>, colour: Color32) {
    p.galley_with_override_text_color(pos + Vec2::new(0.0, 1.0), galley.clone(), Color32::from_black_alpha(110));
    p.galley(pos, galley, colour);
}

pub fn fill_cell(ui: &egui::Ui, colour: Color32) {
    let r = ui.max_rect().expand2(Vec2::new(4.0, 2.0));
    ui.painter().rect_filled(r, CornerRadius::ZERO, colour);
}

/// Small icons, drawn because egui's fonts lack these symbols.
#[derive(Clone, Copy)]
pub enum Icon {
    Plus,
    Transfer,
    Flag,
    Warning,
    Search,
    Calendar,
    Import,
    Check,
    TriangleDown,
    TriangleRight,
}

/// Draws an icon centred in `rect`.
pub fn paint_icon(p: &egui::Painter, rect: Rect, icon: Icon, colour: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.6, colour);
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    match icon {
        Icon::Plus => {
            p.line_segment([pt(-5.0, 0.0), pt(5.0, 0.0)], Stroke::new(2.4, colour));
            p.line_segment([pt(0.0, -5.0), pt(0.0, 5.0)], Stroke::new(2.4, colour));
        }
        Icon::Transfer => {
            p.line_segment([pt(-6.0, -3.0), pt(6.0, -3.0)], s);
            p.line_segment([pt(3.0, -6.0), pt(6.0, -3.0)], s);
            p.line_segment([pt(6.0, 3.0), pt(-6.0, 3.0)], s);
            p.line_segment([pt(-3.0, 6.0), pt(-6.0, 3.0)], s);
        }
        // YNAB 4 heads the flag column with the same notched banner as the rows.
        Icon::Flag => paint_pennant(p, Rect::from_center_size(c, Vec2::new(16.0, 9.0)), colour),
        Icon::Warning => {
            p.add(egui::Shape::convex_polygon(
                vec![pt(0.0, -7.0), pt(7.5, 6.0), pt(-7.5, 6.0)],
                colour,
                Stroke::NONE,
            ));
            p.line_segment(
                [pt(0.0, -3.0), pt(0.0, 2.0)],
                Stroke::new(1.6, ink().header),
            );
            p.circle_filled(pt(0.0, 4.0), 0.9, ink().header);
        }
        Icon::Search => {
            p.circle_stroke(pt(-1.5, -1.5), 4.5, s);
            p.line_segment([pt(1.8, 1.8), pt(6.0, 6.0)], Stroke::new(2.2, colour));
        }
        Icon::Calendar => {
            let r = Rect::from_center_size(c, Vec2::new(22.0, 20.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            p.rect_filled(
                Rect::from_min_size(r.min, Vec2::new(r.width(), 5.0)),
                CornerRadius::same(2),
                colour,
            );
            for i in 1..4 {
                let x = r.min.x + r.width() * i as f32 / 4.0;
                p.line_segment(
                    [egui::pos2(x, r.min.y + 5.0), egui::pos2(x, r.max.y)],
                    Stroke::new(0.8, colour),
                );
            }
            for i in 1..3 {
                let y = r.min.y + 5.0 + (r.height() - 5.0) * i as f32 / 3.0;
                p.line_segment(
                    [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
                    Stroke::new(0.8, colour),
                );
            }
        }
        Icon::Import => {
            p.line_segment([pt(0.0, -6.0), pt(0.0, 4.0)], s);
            p.line_segment([pt(-4.0, 0.0), pt(0.0, 4.0)], s);
            p.line_segment([pt(4.0, 0.0), pt(0.0, 4.0)], s);
            p.line_segment([pt(-6.0, 7.0), pt(6.0, 7.0)], s);
        }
        Icon::Check => {
            let r = Rect::from_center_size(c, Vec2::new(14.0, 14.0));
            p.rect_filled(r, CornerRadius::same(2), Color32::from_rgb(150, 155, 150));
            p.line_segment(
                [pt(-4.0, 0.0), pt(-1.0, 3.5)],
                Stroke::new(2.0, Color32::WHITE),
            );
            p.line_segment(
                [pt(-1.0, 3.5), pt(4.5, -3.5)],
                Stroke::new(2.0, Color32::WHITE),
            );
        }
        Icon::TriangleDown => {
            p.add(egui::Shape::convex_polygon(
                vec![pt(-5.0, -3.0), pt(5.0, -3.0), pt(0.0, 4.0)],
                colour,
                Stroke::NONE,
            ));
        }
        Icon::TriangleRight => {
            p.add(egui::Shape::convex_polygon(
                vec![pt(-3.0, -5.0), pt(4.0, 0.0), pt(-3.0, 5.0)],
                colour,
                Stroke::NONE,
            ));
        }
    }
}

/// Allocates room for an icon and draws it.
pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, colour: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_icon(ui.painter(), rect, icon, colour);
    resp
}

/// A toolbar button with an icon, like YNAB 4's "Edit Transactions ▾" and "Import".
pub fn tool_button(ui: &mut egui::Ui, lead: Option<Icon>, label: &str, menu: bool) -> Response {
    let font = bold_font(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, ink().text);
    let lead_w = if lead.is_some() { 22.0 } else { 0.0 };
    let tail_w = if menu { 16.0 } else { 0.0 };
    let size = Vec2::new(10.0 + lead_w + galley.size().x + tail_w + 10.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let p = ui.painter();
    gloss(p, rect, 4, glass_top(resp.hovered(), enabled), Shade::Glass);
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3)),
        StrokeKind::Inside,
    );
    let colour = if enabled { ink().text } else { ink().muted };
    let mut x = rect.min.x + 10.0;
    if let Some(i) = lead {
        paint_icon(
            p,
            Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), Vec2::splat(16.0)),
            i,
            colour,
        );
        x += lead_w;
    }
    p.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley.clone(),
        colour,
    );
    if menu {
        paint_icon(
            p,
            Rect::from_center_size(
                egui::pos2(x + galley.size().x + 10.0, rect.center().y),
                Vec2::splat(10.0),
            ),
            Icon::TriangleDown,
            colour,
        );
    }
    crate::access::button(&resp, label);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The sidebar's three icons.
#[derive(Clone, Copy)]
pub enum SideIcon {
    /// A yellow-green price tag.
    Budget,
    /// A bar chart with an orange arrow.
    Reports,
    /// A pale blue bank building.
    Accounts,
}

pub fn paint_side_icon(p: &egui::Painter, r: Rect, icon: SideIcon) {
    let c = r.center();
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    match icon {
        SideIcon::Budget => {
            let tag = Color32::from_rgb(214, 226, 60);
            p.add(egui::Shape::convex_polygon(
                vec![
                    pt(-10.0, -10.0),
                    pt(1.0, -10.0),
                    pt(11.0, 0.0),
                    pt(1.0, 10.0),
                    pt(-10.0, -1.0),
                ],
                tag,
                Stroke::new(1.0, Color32::from_rgb(150, 160, 30)),
            ));
            p.circle_filled(pt(-5.0, -5.0), 2.2, Color32::from_rgb(60, 120, 160));
        }
        SideIcon::Reports => {
            for (x, top) in [(-9.0, 4.0), (-4.0, 0.0), (1.0, -3.0), (6.0, -7.0)] {
                p.rect_filled(
                    Rect::from_min_max(pt(x, top), pt(x + 3.5, 10.0)),
                    CornerRadius::ZERO,
                    Color32::from_rgb(250, 200, 60),
                );
            }
            p.line_segment(
                [pt(-10.0, 0.0), pt(9.0, -10.0)],
                Stroke::new(2.0, Color32::from_rgb(240, 120, 40)),
            );
        }
        SideIcon::Accounts => {
            let w = Color32::from_rgb(200, 235, 250);
            p.add(egui::Shape::convex_polygon(
                vec![pt(-11.0, -4.0), pt(0.0, -11.0), pt(11.0, -4.0)],
                w,
                Stroke::NONE,
            ));
            for x in [-8.0, -3.0, 2.0, 7.0] {
                p.rect_filled(
                    Rect::from_min_max(pt(x, -3.0), pt(x + 2.5, 7.0)),
                    CornerRadius::ZERO,
                    w,
                );
            }
            p.rect_filled(
                Rect::from_min_max(pt(-11.0, 7.0), pt(11.0, 10.0)),
                CornerRadius::ZERO,
                w,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_schemes_restore_the_workspace_and_selection() {
        let ctx = egui::Context::default();
        for scheme in ColorScheme::OPTIONS {
            let restored = ColorScheme::from_saved(scheme.label());
            assert!(restored == scheme);
            set_scheme(&ctx, restored);
            assert_eq!(ctx.global_style().visuals.panel_fill, accents(&ctx).page);
            assert_eq!(
                ctx.global_style().visuals.selection.bg_fill,
                accents(&ctx).row_selection
            );
            assert_eq!(
                ctx.global_style().visuals.hyperlink_color,
                accents(&ctx).action
            );
        }
        assert!(ColorScheme::from_saved("unknown") == ColorScheme::Blue);
    }

    /// Everything drawn in a scheme's colours: a name, what is drawn and what it is drawn on.
    fn pairs(p: &AccentPalette, ink: &Ink) -> Vec<(&'static str, Color32, Color32)> {
        // Colours with alpha, as they come out over the page.
        let over = |c: Color32| p.page.lerp_to_gamma(Color32::WHITE, f32::from(c.a()) / 255.0);
        let selected = p.sidebar_selection.lerp_to_gamma(Color32::WHITE, 0.04);
        let white = Color32::WHITE;
        let mut pairs = vec![
            ("menu bar", ink.text, p.page),
            ("Add Account", p.page_text, over(p.pill)),
            ("Add Account, hovered", p.page_text, over(p.pill_hover)),
            ("Add Account's plus", p.plus, p.disc),
            ("approval count, top", white, p.badge[0]),
            ("approval count, bottom", white, p.badge[1]),
            ("approval count's edge", white, p.sidebar),
            ("banner button", white, p.button),
            ("shown month", white, p.month),
            ("account", ink.side_text, p.sidebar),
            ("negative account", ink.side_negative, p.sidebar),
            ("selected account", ink.side_text, selected),
            ("selected negative account", ink.side_negative, selected),
            ("sidebar box", p.sidebar, p.page),
            ("zero in a group", p.zero_text, p.group),
            ("zero", p.zero_text, ink.surface),
            ("link", p.action, ink.surface),
            ("link on the panel", p.action, ink.frame),
            ("link on a stripe", p.action, ink.row_a),
            ("cell edge", p.rule, ink.surface),
            ("dotted rule", p.rule.lerp_to_gamma(ink.surface, 0.45), ink.surface),
        ];
        // High Contrast outlines the selected row in white.
        let band = if std::ptr::eq(ink, &CONTRAST) { white } else { p.sidebar_selection };
        pairs.push(("selected row", band, p.sidebar));
        for fill in [p.row_selection, p.group, p.group_hover] {
            pairs.extend([
                ("text on a row", ink.text, fill),
                ("weak text on a row", ink.text_weak, fill),
                ("negative on a row", ink.negative, fill),
                ("overspent on a row", ink.red_text, fill),
                ("green on a row", ink.green, fill),
            ]);
        }
        pairs
    }

    #[test]
    fn every_scheme_has_at_least_the_contrast_of_blue() {
        let mut schemes = ColorScheme::OPTIONS.to_vec();
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    schemes.push(ColorScheme::Custom([r, g, b]));
                }
            }
        }
        let mut failures = Vec::new();
        for mode in Mode::OPTIONS {
            let ink = mode.ink();
            let blue = adapt(ColorScheme::Blue, mode);
            let standard = pairs(&blue, ink);
            for scheme in &schemes {
                let own = adapt(*scheme, mode);
                for ((name, fg, bg), (_, blue_fg, blue_bg)) in pairs(&own, ink).into_iter().zip(&standard) {
                    let (ours, least) = (contrast_between(fg, bg), contrast_between(*blue_fg, *blue_bg));
                    if ours < least {
                        failures.push(format!("{mode:?} {} {name}: {ours:.2} < {least:.2}", scheme.saved()));
                    }
                }
                // The panel meets the workspace as clearly as it does in Blue, by its fill or edge.
                let edge = |p: &AccentPalette| {
                    contrast_between(p.page, ink.frame)
                        .max(contrast_between(p.panel_edge, p.page).min(contrast_between(p.panel_edge, ink.frame)))
                };
                if edge(&own) < edge(&blue) {
                    failures.push(format!("{mode:?} {} panel edge: {:.2} < {:.2}", scheme.saved(), edge(&own), edge(&blue)));
                }
                // A band as pale as Blue's, give or take the rounding of a colour channel.
                for (name, own, blue) in [("group", own.group, blue.group), ("selection", own.row_selection, blue.row_selection)] {
                    let (ours, least) = (contrast_between(own, ink.surface), contrast_between(blue, ink.surface));
                    if ours < least - 0.03 {
                        failures.push(format!("{mode:?} {} {name} band: {ours:.2} < {least:.2}", scheme.saved()));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{} failures: {:#?}", failures.len(), &failures[..failures.len().min(40)]);
    }

    /// The default theme is YNAB 4's and stays as it was sampled.
    #[test]
    fn blue_keeps_ynab_4s_colours() {
        let blue = adapt(ColorScheme::Blue, Mode::Light);
        for (colour, expected) in [
            (blue.page, (44, 150, 198)),
            (blue.sidebar, (26, 111, 156)),
            (blue.sidebar_selection, (29, 77, 113)),
            (blue.row_selection, (250, 242, 175)),
            (blue.action, (10, 120, 189)),
            (blue.rule, (71, 191, 234)),
        ] {
            assert_eq!(colour, Color32::from_rgb(expected.0, expected.1, expected.2));
        }
        assert_eq!(blue.page_text, Color32::WHITE);
        assert_eq!(blue.zero_text, LIGHT.muted);
        assert_eq!((blue.group, blue.group_hover), (LIGHT.master, LIGHT.master_hover));
        assert_eq!(blue.panel_edge, LIGHT.frame_edge);
    }

    #[test]
    fn every_mode_keeps_text_readable() {
        for mode in Mode::OPTIONS {
            let ink = mode.ink();
            let minimum = if mode == Mode::HighContrast { 7.0 } else { 4.5 };
            for (name, fg, bg) in [
                ("text", ink.text, ink.surface),
                ("text on rows", ink.text, ink.row_a),
                ("text on masters", ink.text, ink.master),
                ("text on controls", ink.text, ink.control),
                ("header", ink.header_text, ink.header),
                ("negative", ink.negative, ink.surface),
                ("banner", ink.banner_text, ink.banner),
                ("overspent", ink.red_text, ink.red_pill),
            ] {
                let contrast = contrast_between(fg, bg);
                assert!(contrast >= minimum, "{mode:?} {name}: {contrast:.2}");
            }
            // Light keeps YNAB 4's own weak grey (4.3:1); the new modes meet 4.5:1.
            if mode != Mode::Light {
                assert!(
                    contrast_between(ink.text_weak, ink.surface) >= 4.5,
                    "{mode:?}"
                );
            }
            for scheme in ColorScheme::OPTIONS {
                let palette = adapt(scheme, mode);
                assert!(
                    contrast_between(palette.action, ink.surface) >= 4.5,
                    "{mode:?} {}",
                    scheme.label()
                );
                assert!(contrast_between(ink.text, palette.row_selection) >= 4.5);
            }
            assert!(Mode::from_saved(mode.label()) == mode);
        }
        assert!(Mode::from_saved("Sepia") == Mode::Light);
    }

    #[test]
    fn custom_hex_round_trips_and_rejects_invalid_values() {
        let custom = ColorScheme::parse_custom("#9c20af").unwrap();
        assert_eq!(custom.saved(), "#9C20AF");
        assert!(ColorScheme::from_saved(&custom.saved()) == custom);
        for invalid in ["#FFF", "#fffffg", "#é1234", "#ffffff00"] {
            assert!(ColorScheme::parse_custom(invalid).is_none());
            assert!(ColorScheme::from_saved(invalid) == ColorScheme::Blue);
        }
    }

    #[test]
    fn bundled_fonts_draw_every_translation() {
        use crate::locale::Language;
        for language in Language::AVAILABLE.iter().copied() {
            let ctx = eframe::egui::Context::default();
            ctx.set_fonts(super::fonts_for(language));
            ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
            let used: std::collections::BTreeSet<char> = crate::locale::catalog(language)
                .chars()
                .chain(language.picker_label_plain(language).chars())
                .filter(|c| !c.is_whitespace() && !c.is_control() && !is_invisible(*c))
                .collect();
            for family in [
                eframe::egui::FontFamily::Proportional,
                eframe::egui::FontFamily::Name(super::BOLD.into()),
            ] {
                let font = eframe::egui::FontId::new(14.0, family);
                let missing: String = used
                    .iter()
                    .filter(|c| !ctx.fonts_mut(|fonts| fonts.has_glyph(&font, **c)))
                    .collect();
                assert!(missing.is_empty(), "{}: no glyphs for {missing}", language.code());
            }
        }
    }

    /// Joiners and direction marks shape the text around them and draw nothing.
    fn is_invisible(c: char) -> bool {
        matches!(c, '\u{200b}'..='\u{200f}' | '\u{2066}'..='\u{2069}')
    }

    /// The phone app reads its schemes from a file written here, so the two always look alike.
    /// After changing a scheme, run this test with `UPDATE_PHONE_SCHEMES=1` to write it again.
    #[test]
    fn the_phone_app_has_the_same_schemes() {
        use std::fmt::Write;
        let mut dart = String::from(
            "// Written by the desktop app's test `the_phone_app_has_the_same_schemes`.\n\
             // Change the schemes in crates/ob-desktop/src/theme.rs, not here.\n\
             part of 'scheme_colors.dart';\n\n\
             /// Each scheme in Light, then in Dark mode.\n\
             const _schemePalettes = <String, (SchemeColors, SchemeColors)>{\n",
        );
        for scheme in ColorScheme::OPTIONS {
            writeln!(dart, "  '{}': (", scheme.label()).unwrap();
            for mode in [Mode::Light, Mode::Dark] {
                let own = adapt(scheme, mode);
                dart.push_str("    SchemeColors(\n");
                for (name, colour) in [
                    ("page", own.page),
                    ("sidebar", own.sidebar),
                    ("sidebarSelection", own.sidebar_selection),
                    ("selection", own.row_selection),
                    ("group", own.group),
                    ("action", own.action),
                ] {
                    let [r, g, b, _] = colour.to_array();
                    writeln!(dart, "      {name}: Color(0xff{r:02x}{g:02x}{b:02x}),").unwrap();
                }
                dart.push_str("    ),\n");
            }
            dart.push_str("  ),\n");
        }
        dart.push_str("};\n");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../mobile/lib/scheme_palettes.dart");
        if std::env::var_os("UPDATE_PHONE_SCHEMES").is_some() {
            std::fs::write(&path, &dart).unwrap();
        }
        let phone = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(phone == dart, "run this test with UPDATE_PHONE_SCHEMES=1");
    }
}
