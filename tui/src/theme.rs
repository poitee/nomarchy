use ratatui::style::Color;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    TokyoNight,
    CatppuccinMocha,
    GruvboxDark,
    Nord,
    Kanagawa,
    Everforest,
    RosePine,
    MatteBlack,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub header_bg: Color,
    pub sel_bg: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
    pub muted: Color,
    pub text: Color,
    pub subtext: Color,
    pub badge_fg: Color,
    pub gpu: Color,
}

impl ThemeId {
    pub const ALL: &'static [ThemeId] = &[
        ThemeId::TokyoNight,
        ThemeId::CatppuccinMocha,
        ThemeId::GruvboxDark,
        ThemeId::Nord,
        ThemeId::Kanagawa,
        ThemeId::Everforest,
        ThemeId::RosePine,
        ThemeId::MatteBlack,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::TokyoNight => "tokyo-night",
            Self::CatppuccinMocha => "catppuccin-mocha",
            Self::GruvboxDark => "gruvbox-dark",
            Self::Nord => "nord",
            Self::Kanagawa => "kanagawa",
            Self::Everforest => "everforest",
            Self::RosePine => "rose-pine",
            Self::MatteBlack => "matte-black",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::TokyoNight => "Tokyo Night",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::Nord => "Nord",
            Self::Kanagawa => "Kanagawa",
            Self::Everforest => "Everforest",
            Self::RosePine => "Rose Pine",
            Self::MatteBlack => "Matte Black",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::TokyoNight => "Deep slate indigo with crisp cyan & emerald accents (default)",
            Self::CatppuccinMocha => "Warm dark mocha with sapphire, mauve & pastel mint",
            Self::GruvboxDark => "Retro warm charcoal with golden amber & aqua highlights",
            Self::Nord => "Arctic polar night with frost cyan & aurora tones",
            Self::Kanagawa => "Sumi ink dark blue with wave aqua & autumn gold",
            Self::Everforest => "Muted forest dark with sage green & soft coral",
            Self::RosePine => "Soho midnight with foam cyan, gold & muted rose",
            Self::MatteBlack => "Pure black high-contrast minimal Omarchy dark theme",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        let norm = s.trim().to_lowercase();
        Self::ALL.iter().copied().find(|t| t.slug() == norm)
    }

    pub fn next(self) -> Self {
        let pos = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(pos + 1) % Self::ALL.len()]
    }

    pub fn palette(self, ascii_ansi16: bool) -> Palette {
        if ascii_ansi16 {
            return Palette {
                bg: Color::Reset,
                header_bg: Color::Reset,
                sel_bg: Color::DarkGray,
                accent: Color::Cyan,
                accent_alt: Color::Blue,
                ok: Color::Green,
                warn: Color::Yellow,
                err: Color::Red,
                muted: Color::DarkGray,
                text: Color::White,
                subtext: Color::Gray,
                badge_fg: Color::Black,
                gpu: Color::Magenta,
            };
        }

        match self {
            Self::TokyoNight => Palette {
                bg: Color::Rgb(15, 20, 32),
                header_bg: Color::Rgb(20, 26, 42),
                sel_bg: Color::Rgb(34, 44, 68),
                accent: Color::Rgb(45, 212, 232),
                accent_alt: Color::Rgb(122, 162, 247),
                ok: Color::Rgb(115, 218, 134),
                warn: Color::Rgb(224, 175, 104),
                err: Color::Rgb(247, 118, 142),
                muted: Color::Rgb(92, 106, 138),
                text: Color::Rgb(226, 232, 245),
                subtext: Color::Rgb(154, 165, 206),
                badge_fg: Color::Rgb(15, 20, 32),
                gpu: Color::Rgb(187, 154, 247),
            },
            Self::CatppuccinMocha => Palette {
                bg: Color::Rgb(24, 24, 37),
                header_bg: Color::Rgb(30, 30, 46),
                sel_bg: Color::Rgb(49, 50, 68),
                accent: Color::Rgb(137, 220, 235),
                accent_alt: Color::Rgb(137, 180, 250),
                ok: Color::Rgb(166, 227, 161),
                warn: Color::Rgb(249, 226, 175),
                err: Color::Rgb(243, 139, 168),
                muted: Color::Rgb(108, 112, 134),
                text: Color::Rgb(205, 214, 244),
                subtext: Color::Rgb(166, 173, 200),
                badge_fg: Color::Rgb(17, 17, 27),
                gpu: Color::Rgb(203, 166, 247),
            },
            Self::GruvboxDark => Palette {
                bg: Color::Rgb(29, 32, 33),
                header_bg: Color::Rgb(40, 40, 40),
                sel_bg: Color::Rgb(60, 56, 54),
                accent: Color::Rgb(250, 189, 47),
                accent_alt: Color::Rgb(131, 165, 152),
                ok: Color::Rgb(184, 187, 38),
                warn: Color::Rgb(254, 128, 25),
                err: Color::Rgb(251, 73, 52),
                muted: Color::Rgb(146, 131, 116),
                text: Color::Rgb(235, 219, 178),
                subtext: Color::Rgb(189, 174, 147),
                badge_fg: Color::Rgb(29, 32, 33),
                gpu: Color::Rgb(211, 134, 155),
            },
            Self::Nord => Palette {
                bg: Color::Rgb(36, 41, 51),
                header_bg: Color::Rgb(46, 52, 64),
                sel_bg: Color::Rgb(59, 66, 82),
                accent: Color::Rgb(136, 192, 208),
                accent_alt: Color::Rgb(129, 161, 193),
                ok: Color::Rgb(163, 190, 140),
                warn: Color::Rgb(235, 203, 139),
                err: Color::Rgb(191, 97, 106),
                muted: Color::Rgb(105, 118, 140),
                text: Color::Rgb(236, 239, 244),
                subtext: Color::Rgb(216, 222, 233),
                badge_fg: Color::Rgb(36, 41, 51),
                gpu: Color::Rgb(180, 142, 173),
            },
            Self::Kanagawa => Palette {
                bg: Color::Rgb(22, 22, 29),
                header_bg: Color::Rgb(31, 31, 40),
                sel_bg: Color::Rgb(42, 42, 55),
                accent: Color::Rgb(127, 180, 202),
                accent_alt: Color::Rgb(126, 156, 216),
                ok: Color::Rgb(152, 187, 108),
                warn: Color::Rgb(230, 195, 132),
                err: Color::Rgb(228, 104, 118),
                muted: Color::Rgb(114, 113, 105),
                text: Color::Rgb(220, 215, 186),
                subtext: Color::Rgb(200, 192, 147),
                badge_fg: Color::Rgb(22, 22, 29),
                gpu: Color::Rgb(149, 127, 184),
            },
            Self::Everforest => Palette {
                bg: Color::Rgb(35, 42, 46),
                header_bg: Color::Rgb(45, 53, 59),
                sel_bg: Color::Rgb(61, 72, 77),
                accent: Color::Rgb(131, 192, 146),
                accent_alt: Color::Rgb(127, 187, 179),
                ok: Color::Rgb(167, 192, 128),
                warn: Color::Rgb(219, 188, 127),
                err: Color::Rgb(230, 126, 128),
                muted: Color::Rgb(122, 132, 120),
                text: Color::Rgb(211, 198, 170),
                subtext: Color::Rgb(157, 169, 160),
                badge_fg: Color::Rgb(35, 42, 46),
                gpu: Color::Rgb(214, 153, 182),
            },
            Self::RosePine => Palette {
                bg: Color::Rgb(25, 23, 36),
                header_bg: Color::Rgb(31, 29, 46),
                sel_bg: Color::Rgb(38, 35, 58),
                accent: Color::Rgb(156, 207, 216),
                accent_alt: Color::Rgb(196, 167, 231),
                ok: Color::Rgb(110, 190, 178),
                warn: Color::Rgb(246, 193, 119),
                err: Color::Rgb(235, 111, 146),
                muted: Color::Rgb(110, 106, 134),
                text: Color::Rgb(224, 222, 244),
                subtext: Color::Rgb(144, 140, 170),
                badge_fg: Color::Rgb(25, 23, 36),
                gpu: Color::Rgb(235, 188, 186),
            },
            Self::MatteBlack => Palette {
                bg: Color::Rgb(10, 10, 12),
                header_bg: Color::Rgb(18, 18, 22),
                sel_bg: Color::Rgb(34, 34, 40),
                accent: Color::Rgb(240, 240, 245),
                accent_alt: Color::Rgb(148, 163, 184),
                ok: Color::Rgb(74, 222, 128),
                warn: Color::Rgb(250, 204, 21),
                err: Color::Rgb(248, 113, 113),
                muted: Color::Rgb(100, 100, 112),
                text: Color::Rgb(245, 245, 247),
                subtext: Color::Rgb(168, 168, 180),
                badge_fg: Color::Rgb(10, 10, 12),
                gpu: Color::Rgb(192, 132, 252),
            },
        }
    }
}

fn theme_config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/nomarchy/theme"))
}

pub fn load_saved_theme() -> ThemeId {
    if let Some(p) = theme_config_path()
        && let Ok(txt) = fs::read_to_string(p)
        && let Some(t) = ThemeId::from_slug(&txt)
    {
        return t;
    }
    ThemeId::TokyoNight
}

pub fn save_theme(theme: ThemeId) -> Result<(), String> {
    let Some(p) = theme_config_path() else {
        return Err("HOME is not set".into());
    };
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(p, format!("{}\n", theme.slug())).map_err(|e| e.to_string())
}
