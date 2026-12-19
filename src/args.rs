use clap::{Parser, ValueEnum};

pub use crate::app::ScheduleTypeArg;
use crate::truchet::{motif_index, Gradient, CARLSON_MOTIF_NAMES};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum GradientArg {
    None,
    Left,
    Right,
    Radius,
    RadiusInv,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ThemeArg {
    #[value(name = "nord")]
    Nord,
    #[value(name = "nord-dark")]
    NordDark,
    #[value(name = "nord-light")]
    NordLight,
    #[value(name = "catppuccin-mocha")]
    CatppuccinMocha,
    #[value(name = "catppuccin-macchiato")]
    CatppuccinMacchiato,
    #[value(name = "catppuccin-frappe")]
    CatppuccinFrappe,
    #[value(name = "catppuccin-latte")]
    CatppuccinLatte,
    #[value(name = "gruvbox-dark")]
    GruvboxDark,
    #[value(name = "gruvbox-light")]
    GruvboxLight,
    #[value(name = "amoled-black-dark")]
    AmoledBlackDark,
    #[value(name = "amoled-black-light")]
    AmoledBlackLight,
    #[value(name = "amoled-noir-night-dark")]
    AmoledNoirNightDark,
    #[value(name = "amoled-noir-paper-light")]
    AmoledNoirPaperLight,
    #[value(name = "arc-darkest-dark")]
    ArcDarkestDark,
    #[value(name = "arc-darkest-light")]
    ArcDarkestLight,
    #[value(name = "astral-journey-blackhole-dark")]
    AstralJourneyBlackholeDark,
    #[value(name = "astral-journey-supernova-light")]
    AstralJourneySupernovaLight,
    #[value(name = "bru-espresso-dark")]
    BruEspressoDark,
    #[value(name = "bru-latte-light")]
    BruLatteLight,
    #[value(name = "caelus-dark")]
    CaelusDark,
    #[value(name = "caelus-light")]
    CaelusLight,
    #[value(name = "creamy-schedule-dark")]
    CreamyScheduleDark,
    #[value(name = "creamy-schedule-light")]
    CreamyScheduleLight,
    #[value(name = "crimson-voltage-dark")]
    CrimsonVoltageDark,
    #[value(name = "crimson-voltage-light")]
    CrimsonVoltageLight,
    #[value(name = "cyberdream-dark")]
    CyberdreamDark,
    #[value(name = "cyberdream-muted-dark")]
    CyberdreamMutedDark,
    #[value(name = "cyberdream-light")]
    CyberdreamLight,
    #[value(name = "dank-violet-dark")]
    DankVioletDark,
    #[value(name = "dank-violet-light")]
    DankVioletLight,
    #[value(name = "darkmatter-dark")]
    DarkmatterDark,
    #[value(name = "darkmatter-light")]
    DarkmatterLight,
    #[value(name = "deep-dark-voltage-dark")]
    DeepDarkVoltageDark,
    #[value(name = "deep-dark-voltage-light")]
    DeepDarkVoltageLight,
    #[value(name = "deepmono-mono-dark")]
    DeepmonoMonoDark,
    #[value(name = "deepmono-mono-light")]
    DeepmonoMonoLight,
    #[value(name = "deep-sage-dark")]
    DeepSageDark,
    #[value(name = "deep-sage-light")]
    DeepSageLight,
    #[value(name = "detroit67-dark")]
    Detroit67Dark,
    #[value(name = "detroit67-light")]
    Detroit67Light,
    #[value(name = "detroit87-dark")]
    Detroit87Dark,
    #[value(name = "detroit87-light")]
    Detroit87Light,
    #[value(name = "dracula-dark")]
    DraculaDark,
    #[value(name = "dracula-light")]
    DraculaLight,
    #[value(name = "everforest-hard-dark")]
    EverforestHardDark,
    #[value(name = "everforest-hard-light")]
    EverforestHardLight,
    #[value(name = "everforest-medium-dark")]
    EverforestMediumDark,
    #[value(name = "everforest-medium-light")]
    EverforestMediumLight,
    #[value(name = "everforest-soft-dark")]
    EverforestSoftDark,
    #[value(name = "everforest-soft-light")]
    EverforestSoftLight,
    #[value(name = "flexoki-dark")]
    FlexokiDark,
    #[value(name = "flexoki-light")]
    FlexokiLight,
    #[value(name = "gnome-adwaita-dark")]
    GnomeAdwaitaDark,
    #[value(name = "gnome-adwaita-light")]
    GnomeAdwaitaLight,
    #[value(name = "gruvbox-material-hard-dark")]
    GruvboxMaterialHardDark,
    #[value(name = "gruvbox-material-hard-light")]
    GruvboxMaterialHardLight,
    #[value(name = "gruvbox-material-medium-dark")]
    GruvboxMaterialMediumDark,
    #[value(name = "gruvbox-material-medium-light")]
    GruvboxMaterialMediumLight,
    #[value(name = "gruvbox-material-soft-dark")]
    GruvboxMaterialSoftDark,
    #[value(name = "gruvbox-material-soft-light")]
    GruvboxMaterialSoftLight,
    #[value(name = "gruvbox-multi-material-hard-dark")]
    GruvboxMultiMaterialHardDark,
    #[value(name = "gruvbox-multi-material-medium-dark")]
    GruvboxMultiMaterialMediumDark,
    #[value(name = "gruvbox-multi-material-soft-dark")]
    GruvboxMultiMaterialSoftDark,
    #[value(name = "gruvbox-multi-classic-hard-dark")]
    GruvboxMultiClassicHardDark,
    #[value(name = "gruvbox-multi-classic-medium-dark")]
    GruvboxMultiClassicMediumDark,
    #[value(name = "gruvbox-multi-classic-soft-dark")]
    GruvboxMultiClassicSoftDark,
    #[value(name = "gruvbox-multi-material-hard-light")]
    GruvboxMultiMaterialHardLight,
    #[value(name = "gruvbox-multi-material-medium-light")]
    GruvboxMultiMaterialMediumLight,
    #[value(name = "gruvbox-multi-material-soft-light")]
    GruvboxMultiMaterialSoftLight,
    #[value(name = "gruvbox-multi-classic-hard-light")]
    GruvboxMultiClassicHardLight,
    #[value(name = "gruvbox-multi-classic-medium-light")]
    GruvboxMultiClassicMediumLight,
    #[value(name = "gruvbox-multi-classic-soft-light")]
    GruvboxMultiClassicSoftLight,
    #[value(name = "jozi-city-nights-dark")]
    JoziCityNightsDark,
    #[value(name = "jozi-city-nights-midnight-dark")]
    JoziCityNightsMidnightDark,
    #[value(name = "jozi-city-nights-morning-light")]
    JoziCityNightsMorningLight,
    #[value(name = "kanagawa-wave-lotus-dark")]
    KanagawaWaveLotusDark,
    #[value(name = "kanagawa-wave-lotus-light")]
    KanagawaWaveLotusLight,
    #[value(name = "milk-outside-a-bag-of-milk-dark")]
    MilkOutsideABagOfMilkDark,
    #[value(name = "milk-outside-a-bag-of-milk-light")]
    MilkOutsideABagOfMilkLight,
    #[value(name = "modus-operandi-light")]
    ModusOperandiLight,
    #[value(name = "modus-operandi-tinted-light")]
    ModusOperandiTintedLight,
    #[value(name = "modus-operandi-deuteranopia-light")]
    ModusOperandiDeuteranopiaLight,
    #[value(name = "modus-operandi-tritanopia-light")]
    ModusOperandiTritanopiaLight,
    #[value(name = "modus-vivendi-dark")]
    ModusVivendiDark,
    #[value(name = "modus-vivendi-tinted-dark")]
    ModusVivendiTintedDark,
    #[value(name = "modus-vivendi-deuteranopia-dark")]
    ModusVivendiDeuteranopiaDark,
    #[value(name = "modus-vivendi-tritanopia-dark")]
    ModusVivendiTritanopiaDark,
    #[value(name = "monokai-pro-dark")]
    MonokaiProDark,
    #[value(name = "monokai-pro-classic-dark")]
    MonokaiProClassicDark,
    #[value(name = "monokai-pro-spectrum-dark")]
    MonokaiProSpectrumDark,
    #[value(name = "monokai-pro-octagon-dark")]
    MonokaiProOctagonDark,
    #[value(name = "monokai-pro-ristretto-dark")]
    MonokaiProRistrettoDark,
    #[value(name = "monokai-pro-machine-dark")]
    MonokaiProMachineDark,
    #[value(name = "monokai-pro-light")]
    MonokaiProLight,
    #[value(name = "monokai-pro-sun-light")]
    MonokaiProSunLight,
    #[value(name = "neofusion-dark")]
    NeofusionDark,
    #[value(name = "neofusion-light")]
    NeofusionLight,
    #[value(name = "okabe-ito-dark")]
    OkabeItoDark,
    #[value(name = "okabe-ito-light")]
    OkabeItoLight,
    #[value(name = "oxeo-dark")]
    OxeoDark,
    #[value(name = "oxeo-light")]
    OxeoLight,
    #[value(name = "oxeo-deep-dark")]
    OxeoDeepDark,
    #[value(name = "oxeo-deep-light")]
    OxeoDeepLight,
    #[value(name = "oxocarbon-dark")]
    OxocarbonDark,
    #[value(name = "oxocarbon-light")]
    OxocarbonLight,
    #[value(name = "peace-and-quiet-dark")]
    PeaceAndQuietDark,
    #[value(name = "peace-and-quiet-light")]
    PeaceAndQuietLight,
    #[value(name = "petrichor-dark")]
    PetrichorDark,
    #[value(name = "petrichor-light")]
    PetrichorLight,
    #[value(name = "poimandres-m3e-dark")]
    PoimandresM3eDark,
    #[value(name = "poimandres-m3e-light")]
    PoimandresM3eLight,
    #[value(name = "poimandres-colorful-dark")]
    PoimandresColorfulDark,
    #[value(name = "poimandres-colorful-light")]
    PoimandresColorfulLight,
    #[value(name = "retrobox-dark")]
    RetroboxDark,
    #[value(name = "retrobox-light")]
    RetroboxLight,
    #[value(name = "rose-pine-dark")]
    RosePineDark,
    #[value(name = "rose-pine-light")]
    RosePineLight,
    #[value(name = "rose-pine-moon-dark")]
    RosePineMoonDark,
    #[value(name = "rose-pine-moon-light")]
    RosePineMoonLight,
    #[value(name = "rose-pine-dawn-dark")]
    RosePineDawnDark,
    #[value(name = "rose-pine-dawn-light")]
    RosePineDawnLight,
    #[value(name = "sayafushi-dark")]
    SayafushiDark,
    #[value(name = "sayafushi-light")]
    SayafushiLight,
    #[value(name = "solarized-osaka-night-dark")]
    SolarizedOsakaNightDark,
    #[value(name = "solarized-osaka-night-light")]
    SolarizedOsakaNightLight,
    #[value(name = "steam-deck-dark")]
    SteamDeckDark,
    #[value(name = "steam-deck-light")]
    SteamDeckLight,
    #[value(name = "synthwave-electric-dark")]
    SynthwaveElectricDark,
    #[value(name = "synthwave-electric-light")]
    SynthwaveElectricLight,
    #[value(name = "teenkoii-dark")]
    TeenkoiiDark,
    #[value(name = "teenkoii-light")]
    TeenkoiiLight,
    #[value(name = "tokyo-night-dark")]
    TokyoNightDark,
    #[value(name = "tokyo-night-light")]
    TokyoNightLight,
    #[value(name = "tokyonight-dark")]
    TokyonightDark,
    #[value(name = "tokyonight-dark-light")]
    TokyonightDarkLight,
    #[value(name = "tokyonight-night-and-moon-dark")]
    TokyonightNightAndMoonDark,
    #[value(name = "tokyonight-night-and-moon-light")]
    TokyonightNightAndMoonLight,
    #[value(name = "tokyonight-storm-dark")]
    TokyonightStormDark,
    #[value(name = "tokyonight-storm-light")]
    TokyonightStormLight,
    #[value(name = "umbrella-corporation-dark")]
    UmbrellaCorporationDark,
    #[value(name = "umbrella-corporation-light")]
    UmbrellaCorporationLight,
    #[value(name = "valua-dark")]
    ValuaDark,
    #[value(name = "valua-light")]
    ValuaLight,
}

impl From<GradientArg> for Gradient {
    fn from(g: GradientArg) -> Self {
        match g {
            GradientArg::None => Gradient::None,
            GradientArg::Left => Gradient::Left,
            GradientArg::Right => Gradient::Right,
            GradientArg::Radius => Gradient::Radius,
            GradientArg::RadiusInv => Gradient::RadiusInv,
        }
    }
}

impl ThemeArg {
    pub fn colors(self) -> (&'static str, &'static str) {
        match self {
            Self::Nord => ("#2e3440", "#3b4252"),
            Self::NordDark => ("#2e3440", "#3b4252"),
            Self::NordLight => ("#c2d0e7", "#e5e9f0"),
            Self::CatppuccinMocha => ("#181825", "#1e1e2e"),
            Self::CatppuccinMacchiato => ("#1e2030", "#24273a"),
            Self::CatppuccinFrappe => ("#292c3c", "#303446"),
            Self::CatppuccinLatte => ("#e6e9ef", "#eff1f5"),
            Self::GruvboxDark => ("#d7a657", "#1d2021"),
            Self::GruvboxLight => ("#f3eac7", "#f9f5d7"),
            Self::AmoledBlackDark => ("#e6f0ff", "#000000"),
            Self::AmoledBlackLight => ("#e6f0ff", "#000000"),
            Self::AmoledNoirNightDark => ("#e8e8e8", "#000000"),
            Self::AmoledNoirPaperLight => ("#fffbf2", "#f7f2e6"),
            Self::ArcDarkestDark => ("#1d2027", "#1c1f26"),
            Self::ArcDarkestLight => ("#2b2f38", "#242730"),
            Self::AstralJourneyBlackholeDark => ("#14172a", "#0d0f1e"),
            Self::AstralJourneySupernovaLight => ("#f6f0dc", "#fdf9ec"),
            Self::BruEspressoDark => ("#26211c", "#1c1814"),
            Self::BruLatteLight => ("#f3ead0", "#faf3e0"),
            Self::CaelusDark => ("#0f0f0f", "#191a19"),
            Self::CaelusLight => ("#f5f2eb", "#ebe4d6"),
            Self::CreamyScheduleDark => ("#12262b", "#0d1b1f"),
            Self::CreamyScheduleLight => ("#002b36", "#fdf6e3"),
            Self::CrimsonVoltageDark => ("#0b0f1a", "#070b14"),
            Self::CrimsonVoltageLight => ("#f1f5f9", "#ffffff"),
            Self::CyberdreamDark => ("#ffffff", "#16181a"),
            Self::CyberdreamMutedDark => ("#ffffff", "#16181a"),
            Self::CyberdreamLight => ("#16181a", "#ffffff"),
            Self::DankVioletDark => ("#1f1f28", "#090415"),
            Self::DankVioletLight => ("#f6f4ff", "#ffffff"),
            Self::DarkmatterDark => ("#1c1b1d", "#121113"),
            Self::DarkmatterLight => ("#f0eff0", "#faf9fa"),
            Self::DeepDarkVoltageDark => ("#0b0f1a", "#070b14"),
            Self::DeepDarkVoltageLight => ("#f5f5f5", "#ffffff"),
            Self::DeepmonoMonoDark => ("#161616", "#101010"),
            Self::DeepmonoMonoLight => ("#fafafa", "#f4f4f4"),
            Self::DeepSageDark => ("#121915", "#0d120f"),
            Self::DeepSageLight => ("#eef3ee", "#f4f7f4"),
            Self::Detroit67Dark => ("#fffdf9", "#161514"),
            Self::Detroit67Light => ("#161514", "#d9cfc3"),
            Self::Detroit87Dark => ("#f2f4f5", "#101214"),
            Self::Detroit87Light => ("#f3f4f2", "#e3e4e2"),
            Self::DraculaDark => ("#21222c", "#282a36"),
            Self::DraculaLight => ("#f8f8f2", "#f5f6fa"),
            Self::EverforestHardDark => ("#1e2326", "#272e33"),
            Self::EverforestHardLight => ("#f2efdf", "#fffbef"),
            Self::EverforestMediumDark => ("#232a2e", "#2d353b"),
            Self::EverforestMediumLight => ("#efebd4", "#fdf6e3"),
            Self::EverforestSoftDark => ("#293136", "#333c43"),
            Self::EverforestSoftLight => ("#e5dfc5", "#f3ead3"),
            Self::FlexokiDark => ("#cecdc3", "#100f0f"),
            Self::FlexokiLight => ("#100f0f", "#fffcf0"),
            Self::GnomeAdwaitaDark => ("#1d1d20", "#222226"),
            Self::GnomeAdwaitaLight => ("#ffffff", "#f2f1ef"),
            Self::GruvboxMaterialHardDark => ("#141617", "#1d2021"),
            Self::GruvboxMaterialHardLight => ("#f3eac7", "#f9f5d7"),
            Self::GruvboxMaterialMediumDark => ("#1b1b1b", "#282828"),
            Self::GruvboxMaterialMediumLight => ("#f2e5bc", "#fbf1c7"),
            Self::GruvboxMaterialSoftDark => ("#252423", "#32302f"),
            Self::GruvboxMaterialSoftLight => ("#ebdbb2", "#f2e5bc"),
            Self::GruvboxMultiMaterialHardDark => ("#141617", "#1d2021"),
            Self::GruvboxMultiMaterialMediumDark => ("#1b1b1b", "#282828"),
            Self::GruvboxMultiMaterialSoftDark => ("#252423", "#32302f"),
            Self::GruvboxMultiClassicHardDark => ("#ebdbb2", "#1d2021"),
            Self::GruvboxMultiClassicMediumDark => ("#ebdbb2", "#282828"),
            Self::GruvboxMultiClassicSoftDark => ("#ebdbb2", "#32302f"),
            Self::GruvboxMultiMaterialHardLight => ("#f3eac7", "#f9f5d7"),
            Self::GruvboxMultiMaterialMediumLight => ("#f2e5bc", "#fbf1c7"),
            Self::GruvboxMultiMaterialSoftLight => ("#ebdbb2", "#f2e5bc"),
            Self::GruvboxMultiClassicHardLight => ("#3c3836", "#f9f5d7"),
            Self::GruvboxMultiClassicMediumLight => ("#3c3836", "#fbf1c7"),
            Self::GruvboxMultiClassicSoftLight => ("#3c3836", "#f2e5bc"),
            Self::JoziCityNightsDark => ("#1f2335", "#1b1e2e"),
            Self::JoziCityNightsMidnightDark => ("#16161e", "#101014"),
            Self::JoziCityNightsMorningLight => ("#c8c9d1", "#d5d6db"),
            Self::KanagawaWaveLotusDark => ("#1f1f28", "#16161d"),
            Self::KanagawaWaveLotusLight => ("#1f1f28", "#f2ecbc"),
            Self::MilkOutsideABagOfMilkDark => ("#0d0d14", "#000000"),
            Self::MilkOutsideABagOfMilkLight => ("#f5e9e9", "#ffffff"),
            Self::ModusOperandiLight => ("#ffffff", "#f2f2f2"),
            Self::ModusOperandiTintedLight => ("#fbf7f0", "#efe9dd"),
            Self::ModusOperandiDeuteranopiaLight => ("#ffffff", "#f2f2f2"),
            Self::ModusOperandiTritanopiaLight => ("#ffffff", "#f2f2f2"),
            Self::ModusVivendiDark => ("#000000", "#1e1e1e"),
            Self::ModusVivendiTintedDark => ("#0d0e1c", "#1d2235"),
            Self::ModusVivendiDeuteranopiaDark => ("#000000", "#1e1e1e"),
            Self::ModusVivendiTritanopiaDark => ("#000000", "#1e1e1e"),
            Self::MonokaiProDark => ("#2d2a2e", "#19181a"),
            Self::MonokaiProClassicDark => ("#272822", "#1e1f19"),
            Self::MonokaiProSpectrumDark => ("#252326", "#1a181b"),
            Self::MonokaiProOctagonDark => ("#242029", "#19151d"),
            Self::MonokaiProRistrettoDark => ("#2a2527", "#1c191b"),
            Self::MonokaiProMachineDark => ("#2b2d30", "#1c1d1f"),
            Self::MonokaiProLight => ("#e0dad9", "#faf4f2"),
            Self::MonokaiProSunLight => ("#ded5d0", "#f8efe7"),
            Self::NeofusionDark => ("#0c1828", "#070f1c"),
            Self::NeofusionLight => ("#dce4ee", "#ccd8e8"),
            Self::OkabeItoDark => ("#14171a", "#101316"),
            Self::OkabeItoLight => ("#f7f9fb", "#f2f5f8"),
            Self::OxeoDark => ("#c2c2b0", "#000000"),
            Self::OxeoLight => ("#1a1f1a", "#ffffff"),
            Self::OxeoDeepDark => ("#c2c2b0", "#000000"),
            Self::OxeoDeepLight => ("#1a1f1a", "#ffffff"),
            Self::OxocarbonDark => ("#161616", "#121212"),
            Self::OxocarbonLight => ("#f6f6f6", "#ffffff"),
            Self::PeaceAndQuietDark => ("#130f1a", "#09070d"),
            Self::PeaceAndQuietLight => ("#ede8f5", "#f5f0fa"),
            Self::PetrichorDark => ("#1a1b26", "#16161e"),
            Self::PetrichorLight => ("#e1e2e7", "#dedede"),
            Self::PoimandresM3eDark => ("#1b1e28", "#0f1018"),
            Self::PoimandresM3eLight => ("#e3f0fd", "#ffffff"),
            Self::PoimandresColorfulDark => ("#1b1e28", "#0d0e1a"),
            Self::PoimandresColorfulLight => ("#e3f0fd", "#dbfbff"),
            Self::RetroboxDark => ("#fbf1c7", "#1c1c1c"),
            Self::RetroboxLight => ("#fbf1c7", "#e5d4b1"),
            Self::RosePineDark => ("#1f1d2e", "#191724"),
            Self::RosePineLight => ("#fffaf3", "#faf4ed"),
            Self::RosePineMoonDark => ("#2a273f", "#232136"),
            Self::RosePineMoonLight => ("#f2e9de", "#faf4ed"),
            Self::RosePineDawnDark => ("#26233a", "#191724"),
            Self::RosePineDawnLight => ("#fffaf3", "#faf4ed"),
            Self::SayafushiDark => ("#040012", "#070b14"),
            Self::SayafushiLight => ("#f1f5f9", "#ffffff"),
            Self::SolarizedOsakaNightDark => ("#001419", "#000c10"),
            Self::SolarizedOsakaNightLight => ("#ede7d3", "#fdf5e2"),
            Self::SteamDeckDark => ("#fefefe", "#0e131a"),
            Self::SteamDeckLight => ("#23262e", "#b9bfca"),
            Self::SynthwaveElectricDark => ("#e6f0ff", "#0a0a15"),
            Self::SynthwaveElectricLight => ("#fff8f0", "#ffffff"),
            Self::TeenkoiiDark => ("#5a5a58", "#686866"),
            Self::TeenkoiiLight => ("#c8c8c6", "#dcdcda"),
            Self::TokyoNightDark => ("#1a1b26", "#16161e"),
            Self::TokyoNightLight => ("#e1e2e7", "#cbccd1"),
            Self::TokyonightDark => ("#1a1b26", "#16161e"),
            Self::TokyonightDarkLight => ("#f7f8fc", "#fdfdff"),
            Self::TokyonightNightAndMoonDark => ("#1a1b26", "#16161e"),
            Self::TokyonightNightAndMoonLight => ("#222436", "#191b29"),
            Self::TokyonightStormDark => ("#24283b", "#1f2335"),
            Self::TokyonightStormLight => ("#f0f2f7", "#eceef4"),
            Self::UmbrellaCorporationDark => ("#0a0a0b", "#070708"),
            Self::UmbrellaCorporationLight => ("#18181a", "#e8e8ea"),
            Self::ValuaDark => ("#213132", "#131f1f"),
            Self::ValuaLight => ("#e8f0ed", "#f4f8f6"),
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "carlson-smith-wayland-live-wallpaper")]
#[command(about = "Wayland layer-shell background with a Carlson multi-scale Truchet pattern")]
pub struct Args {
    /// Write a debug contact sheet of Carlson's 15 tile motifs to this PNG and exit.
    #[arg(long)]
    pub sheet: Option<String>,

    /// Render a single static frame to this PNG and exit (uses --width/--height).
    #[arg(long)]
    pub dump: Option<String>,

    /// Width for --dump (pixels).
    #[arg(long, default_value_t = 1920)]
    pub width: usize,

    /// Height for --dump (pixels).
    #[arg(long, default_value_t = 1080)]
    pub height: usize,

    /// Gradient controlling subdivision probability: horizontal (left/right) or radial (radius/radius-inv).
    #[arg(long, value_enum, default_value_t = GradientArg::None)]
    pub gradient: GradientArg,

    /// Base subdivision probability (0.0-1.0), multiplied by gradient factor.
    #[arg(long, default_value_t = 0.5)]
    pub probability: f64,

    /// Size of the largest (level 0) tile in pixels.
    #[arg(long, default_value_t = 128)]
    pub tile_size: usize,

    /// Color theme (sets default fg/bg colors).
    #[arg(long, value_enum)]
    pub theme: Option<ThemeArg>,

    /// Foreground (ink/shape) color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    pub fg: Option<String>,

    /// Background color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    pub bg: Option<String>,

    /// Number of subdivision passes (levels added beyond the base grid).
    #[arg(long, default_value_t = 3)]
    pub passes: usize,

    /// Random tiles to rotate 90 degrees per second (0 = static).
    #[arg(long, default_value_t = 0)]
    pub rotation_rate: usize,

    /// How rotations are scheduled: `batch` (all per second at once) or
    /// `continuous` (one tile at a time, evenly spaced).
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    pub rotation_type: ScheduleTypeArg,

    /// Tiles to mutate per second (subdivide or rejoin; 0 = disabled).
    #[arg(long, default_value_t = 0)]
    pub mutation_rate: usize,

    /// How mutations are scheduled: `batch` or `continuous`.
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    pub mutation_type: ScheduleTypeArg,

    /// Draw a 1px red border around tiles that have been rotated.
    #[arg(long, default_value_t = false)]
    pub debug_tiles: bool,

    /// Comma-separated tile names to exclude from the background (and their inverses).
    ///
    /// A leading comma is ignored, so `--exclude ,-` excludes only the `-` tile.
    #[arg(long)]
    pub exclude: Option<String>,

    /// Ask a running instance (via D-Bus) to show the Settings GUI, then exit.
    #[arg(long, conflicts_with = "gui_hide")]
    pub gui_show: bool,

    /// Ask a running instance (via D-Bus) to hide the Settings GUI, then exit.
    #[arg(long, conflicts_with = "gui_show")]
    pub gui_hide: bool,
}

/// The CLI name of a theme (as accepted by `--theme`).
pub fn theme_name(t: ThemeArg) -> String {
    t.to_possible_value()
        .expect("ThemeArg variant has a value name")
        .get_name()
        .to_string()
}

/// Look up a theme by its CLI name.
pub fn theme_from_name(s: &str) -> Option<ThemeArg> {
    <ThemeArg as clap::ValueEnum>::from_str(s, true).ok()
}

/// All theme CLI names, in declaration order (for the Settings combo box).
pub fn all_theme_names() -> Vec<String> {
    <ThemeArg as clap::ValueEnum>::value_variants()
        .iter()
        .map(|&t| theme_name(t))
        .collect()
}

impl Args {
    /// Parse `--exclude` into a motif bitmask. Kept as the canonical parser for
    /// the leading-comma form; exercised by the unit tests below.
    #[allow(dead_code)]
    pub fn resolve_excluded(&self) -> Result<u16, String> {
        let Some(list) = self.exclude.as_deref() else {
            return Ok(0);
        };
        let mut mask = 0u16;
        for raw in list.split(',') {
            let name = raw.trim();
            if name.is_empty() {
                // Allows `--exclude ,-` so the `-` tile is not parsed as a flag.
                continue;
            }
            let index = motif_index(name).ok_or_else(|| {
                format!(
                    "unknown tile name '{name}' in --exclude (expected one of: {})",
                    CARLSON_MOTIF_NAMES.join(", ")
                )
            })?;
            mask |= 1u16 << index;
        }
        let all = (1u16 << CARLSON_MOTIF_NAMES.len()) - 1;
        if mask == all {
            return Err("cannot exclude all tile motifs".to_string());
        }
        Ok(mask)
    }
}

#[cfg(test)]
mod tests {
    use super::Args;
    use clap::Parser;

    #[test]
    fn exclude_supports_lists_and_a_leading_comma() {
        let args = Args::parse_from(["prog", "--exclude", ",-"]);
        assert_eq!(args.resolve_excluded().unwrap(), 1u16 << 4); // "-"

        let args = Args::parse_from(["prog", "--exclude", "+,-"]);
        assert_eq!(args.resolve_excluded().unwrap(), (1u16 << 9) | (1u16 << 4));

        let args = Args::parse_from(["prog", "--exclude", "fnw,,fse,"]);
        assert_eq!(args.resolve_excluded().unwrap(), (1u16 << 1) | (1u16 << 5));
    }

    #[test]
    fn exclude_rejects_unknown_names_and_excluding_everything() {
        let args = Args::parse_from(["prog", "--exclude", "bogus"]);
        assert!(args.resolve_excluded().is_err());

        let all = super::CARLSON_MOTIF_NAMES.join(",");
        let args = Args::parse_from(["prog", "--exclude", all.as_str()]);
        assert!(args.resolve_excluded().is_err());
    }
}
