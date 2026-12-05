//! The generated `system` theme.
//!
//! Ported from Pi's `theme/system-theme.ts`: the terminal background sets the
//! canvas, text is lifted from it at contrast levels fitted to the reference
//! theme, and colors are either anchored to the terminal's reported ANSI
//! palette or use the built-in family hues when no palette is reported.
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::export::oklab::{
    okhsl_to_rgb, oklab_lightness, oklab_to_okhsl_lightness, oklch_to_rgb, rgb_chroma, rgb_oklch,
    rgb_to_okhsl,
};
use crate::terminal_palette::{Appearance, Rgb, TerminalColors};

#[derive(Clone, Copy)]
struct Family {
    hue: f64,
    min_saturation: f64,
    max_saturation: f64,
    slot: usize,
}

const FAMILIES: &[(&str, Family)] = &[
    (
        "neutral",
        Family {
            hue: 231.49,
            min_saturation: 0.02,
            max_saturation: 0.08,
            slot: 8,
        },
    ),
    (
        "blue",
        Family {
            hue: 231.49,
            min_saturation: 0.10,
            max_saturation: 0.68,
            slot: 4,
        },
    ),
    (
        "green",
        Family {
            hue: 158.68,
            min_saturation: 0.10,
            max_saturation: 0.76,
            slot: 2,
        },
    ),
    (
        "red",
        Family {
            hue: 20.0,
            min_saturation: 0.10,
            max_saturation: 0.92,
            slot: 1,
        },
    ),
    (
        "yellow",
        Family {
            hue: 82.36,
            min_saturation: 0.50,
            max_saturation: 1.0,
            slot: 3,
        },
    ),
    (
        "orange",
        Family {
            hue: 52.0,
            min_saturation: 0.12,
            max_saturation: 0.85,
            slot: 3,
        },
    ),
    (
        "violet",
        Family {
            hue: 295.0,
            min_saturation: 0.20,
            max_saturation: 0.60,
            slot: 5,
        },
    ),
    (
        "calamine",
        Family {
            hue: 202.43,
            min_saturation: 0.10,
            max_saturation: 0.74,
            slot: 6,
        },
    ),
    (
        "thinkingSlate",
        Family {
            hue: 231.49,
            min_saturation: 0.08,
            max_saturation: 0.20,
            slot: 4,
        },
    ),
    (
        "thinkingBlue",
        Family {
            hue: 231.49,
            min_saturation: 0.20,
            max_saturation: 0.45,
            slot: 4,
        },
    ),
    (
        "thinkingPeriwinkle",
        Family {
            hue: 263.25,
            min_saturation: 0.30,
            max_saturation: 0.60,
            slot: 6,
        },
    ),
    (
        "thinkingViolet",
        Family {
            hue: 295.0,
            min_saturation: 0.40,
            max_saturation: 0.75,
            slot: 5,
        },
    ),
    (
        "thinkingMagenta",
        Family {
            hue: 337.5,
            min_saturation: 0.50,
            max_saturation: 0.85,
            slot: 13,
        },
    ),
    (
        "thinkingRed",
        Family {
            hue: 20.0,
            min_saturation: 0.95,
            max_saturation: 1.0,
            slot: 1,
        },
    ),
];

pub(crate) fn is_background_token(token: &str) -> bool {
    token == "background" || PANELS.contains(&token)
}

fn family_name(token: &str) -> &'static str {
    match token {
        "selectedBg" => "blue",
        "searchMatchBg" => "orange",
        "userMessageBg" => "blue",
        "customMessageBg" => "violet",
        "toolPendingBg" => "neutral",
        "toolSuccessBg" => "green",
        "toolErrorBg" => "red",
        "accent" | "borderAccent" | "customMessageLabel" | "mdCode" | "mdListBullet"
        | "syntaxType" => "violet",
        "border" | "mdLink" | "syntaxKeyword" => "blue",
        "syntaxVariable" => "calamine",
        "success" | "mdCodeBlock" | "toolDiffAdded" | "bashMode" | "syntaxNumber" => "green",
        "error" | "toolDiffRemoved" => "red",
        "warning" | "mdHeading" | "syntaxFunction" => "yellow",
        "syntaxString" => "orange",
        "thinkingMinimal" => "thinkingSlate",
        "thinkingLow" => "thinkingBlue",
        "thinkingMedium" => "thinkingPeriwinkle",
        "thinkingHigh" => "thinkingViolet",
        "thinkingXhigh" => "thinkingMagenta",
        "thinkingMax" => "thinkingRed",
        _ => "neutral",
    }
}

fn family(name: &str) -> Family {
    FAMILIES
        .iter()
        .find_map(|(candidate, family)| (*candidate == name).then_some(*family))
        .unwrap_or(FAMILIES[0].1)
}

fn token_family(token: &str) -> Family {
    family(family_name(token))
}

fn token_slot(token: &str) -> usize {
    match token {
        "syntaxString" => 2,
        "syntaxNumber" => 5,
        "searchMatchBg" => 3,
        _ => token_family(token).slot,
    }
}

const TOKEN_ORDER: &[&str] = &[
    "selectedBg",
    "searchMatchBg",
    "userMessageBg",
    "customMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
    "text",
    "userMessageText",
    "customMessageText",
    "toolTitle",
    "syntaxOperator",
    "syntaxPunctuation",
    "muted",
    "dim",
    "thinkingText",
    "toolOutput",
    "mdLinkUrl",
    "mdQuote",
    "mdQuoteBorder",
    "mdHr",
    "mdCodeBlockBorder",
    "toolDiffContext",
    "syntaxComment",
    "scrollbarTrack",
    "scrollbarThumb",
    "searchMatchText",
    "borderMuted",
    "accent",
    "borderAccent",
    "customMessageLabel",
    "mdCode",
    "mdListBullet",
    "syntaxType",
    "border",
    "mdLink",
    "syntaxKeyword",
    "syntaxVariable",
    "success",
    "mdCodeBlock",
    "toolDiffAdded",
    "bashMode",
    "syntaxNumber",
    "error",
    "toolDiffRemoved",
    "warning",
    "mdHeading",
    "syntaxFunction",
    "syntaxString",
    "thinkingOff",
    "thinkingMinimal",
    "thinkingLow",
    "thinkingMedium",
    "thinkingHigh",
    "thinkingXhigh",
    "thinkingMax",
];

const FOREGROUND_TOKENS: &[&str] = &["text", "userMessageText", "toolTitle"];

#[derive(Clone, Copy)]
struct Curve {
    coefficients: [f64; 6],
    reachable: [f64; 2],
}

macro_rules! curve {
    ($coeff:expr, $reachable:expr) => {
        Curve {
            coefficients: $coeff,
            reachable: $reachable,
        }
    };
}

fn level_curve(level: &str, appearance: Appearance) -> Curve {
    use Appearance::{Dark, Light};
    match (level, appearance) {
        ("panel", Dark) => curve!(
            [0.29131, -0.39746, 2.33185, -0.85524, -1.2076, 0.86276],
            [0.0, 0.979]
        ),
        ("panel", Light) => curve!(
            [-3.74073, 27.94549, -78.44258, 112.6798, -79.60015, 22.11277],
            [0.348, 1.0]
        ),
        ("track", Dark) => curve!(
            [0.39028, -0.23015, 0.83573, 2.43829, -4.38292, 2.01582],
            [0.0, 0.946]
        ),
        ("track", Light) => curve!(
            [
                -5.24921, 38.37322, -107.28833, 152.10005, -106.17127, 29.18061
            ],
            [0.368, 1.0]
        ),
        ("thinking0", Dark) => curve!(
            [0.52988, -0.05809, -0.30924, 4.63567, -6.52933, 2.89108],
            [0.0, 0.873]
        ),
        ("thinking0", Light) => curve!(
            [
                -28.27749, 182.85284, -469.62416, 603.15916, -384.59976, 97.35147
            ],
            [0.51, 1.0]
        ),
        ("thinking1", Dark) => curve!(
            [0.55278, -0.03667, -0.45659, 4.95347, -6.90265, 3.0706],
            [0.0, 0.858]
        ),
        ("thinking1", Light) => curve!(
            [
                -37.10484, 235.86282, -596.62344, 754.3633, -474.00763, 118.3551
            ],
            [0.535, 1.0]
        ),
        ("thinking2", Dark) => curve!(
            [0.57486, -0.01765, -0.58987, 5.25227, -7.27175, 3.25532],
            [0.0, 0.842]
        ),
        ("thinking2", Light) => curve!(
            [
                -59.89653, 377.05024, -945.07843, 1182.03145, -734.96375, 181.68658
            ],
            [0.556, 1.0]
        ),
        ("thinking3", Dark) => curve!(
            [0.59621, -0.00062, -0.71148, 5.53588, -7.6392, 3.44606],
            [0.0, 0.827]
        ),
        ("thinking3", Light) => curve!(
            [
                -72.07122,
                445.84082,
                -1099.57352,
                1353.88793,
                -829.53392,
                202.26164
            ],
            [0.58, 1.0]
        ),
        ("thinking4", Dark) => curve!(
            [0.61691, 0.01462, -0.82288, 5.80651, -8.00641, 3.64333],
            [0.0, 0.811]
        ),
        ("thinking4", Light) => curve!(
            [
                -110.14338,
                674.21488,
                -1645.75941,
                2004.32367,
                -1215.15899,
                293.3183
            ],
            [0.6, 1.0]
        ),
        ("thinking5", Dark) => curve!(
            [0.63702, 0.02826, -0.92498, 6.06465, -8.37246, 3.84651],
            [0.0, 0.795]
        ),
        ("thinking5", Light) => curve!(
            [
                -175.47701,
                1063.54495,
                -2570.70594,
                3098.80776,
                -1860.15527,
                444.76392
            ],
            [0.62, 1.0]
        ),
        ("thinking6", Dark) => curve!(
            [0.65658, 0.04044, -1.01835, 6.30989, -8.73529, 4.05439],
            [0.0, 0.779]
        ),
        ("thinking6", Light) => curve!(
            [
                -183.81712,
                1094.70055,
                -2602.68539,
                3088.71276,
                -1826.91131,
                430.75931
            ],
            [0.643, 1.0]
        ),
        ("subtle", Dark) => curve!(
            [0.56762, -0.02475, -0.5383, 5.12628, -7.10931, 3.17324],
            [0.0, 0.848]
        ),
        ("subtle", Light) => curve!(
            [
                -232.85459,
                1376.54473,
                -3249.11801,
                3827.91186,
                -2248.29472,
                526.55751
            ],
            [0.657, 1.0]
        ),
        ("thumb", Dark) => curve!(
            [0.60323, 0.00278, -0.73328, 5.57157, -7.68067, 3.46933],
            [0.0, 0.823]
        ),
        ("thumb", Light) => curve!(
            [
                -82.89897,
                511.01355,
                -1255.98095,
                1540.76821,
                -940.68087,
                228.58523
            ],
            [0.586, 1.0]
        ),
        ("readable", Dark) => curve!(
            [0.66937, 0.04704, -1.06871, 6.43941, -8.9332, 4.17229],
            [0.0, 0.77]
        ),
        ("readable", Light) => curve!(
            [
                -1554.52576,
                8733.56817,
                -19604.93507,
                21977.72696,
                -12300.99599,
                2749.81288
            ],
            [0.751, 1.0]
        ),
        ("emphasis", Dark) => curve!(
            [0.7303, 0.07695, -1.31626, 7.1681, -10.14436, 4.92846],
            [0.0, 0.712]
        ),
        ("emphasis", Light) => curve!(
            [
                -4948.31942,
                26870.91986,
                -58334.48399,
                63280.17197,
                -34298.01053,
                7430.30146
            ],
            [0.811, 1.0]
        ),
        ("textOnPanel", Dark) => curve!(
            [0.86713, 0.05232, -0.89428, 4.79014, -5.5432, 1.75023],
            [0.0, 0.542]
        ),
        ("textOnPanel", Light) => curve!(
            [
                -8570.89457,
                43954.60805,
                -90084.00702,
                92220.6791,
                -47152.15802,
                9632.27113
            ],
            [0.867, 1.0]
        ),
        ("text", Dark) => curve!(
            [0.89242, 0.02311, -0.44862, 2.34417, -0.06084, -2.63844],
            [0.0, 0.5]
        ),
        ("text", Light) => curve!(
            [
                -2004.67048,
                6664.47299,
                -6060.70202,
                -1792.61209,
                5133.82359,
                -1939.85583
            ],
            [0.894, 1.0]
        ),
        _ => panic!("unknown contrast level {level:?}"),
    }
}

fn evaluate(poly: [f64; 6], x: f64) -> f64 {
    let [a, b, c, d, e, f] = poly;
    a + b * x + c * x.powi(2) + d * x.powi(3) + e * x.powi(4) + f * x.powi(5)
}

fn level_target(level: &str, appearance: Appearance, surface: f64) -> Option<f64> {
    let curve = level_curve(level, appearance);
    if surface < curve.reachable[0] || surface > curve.reachable[1] {
        return None;
    }
    Some(evaluate(curve.coefficients, surface))
}

#[derive(Clone, Copy)]
struct Rule {
    token: &'static str,
    surfaces: &'static [&'static str],
    level: &'static str,
}

const BG: &[&str] = &["background"];
const TOOL_PANELS: &[&str] = &["toolPendingBg", "toolSuccessBg", "toolErrorBg"];
const PANELS: &[&str] = &[
    "userMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
    "selectedBg",
    "searchMatchBg",
    "customMessageBg",
];
const SIGNAL_SURFACES: &[&str] = &[
    "background",
    "selectedBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const MUTED_SURFACES: &[&str] = &[
    "background",
    "selectedBg",
    "customMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const LABEL_SURFACES: &[&str] = &[
    "background",
    "customMessageBg",
    "selectedBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const TOOL_OUTPUT_SURFACES: &[&str] = &[
    "background",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const MESSAGE_SURFACES: &[&str] = &["background", "userMessageBg", "customMessageBg"];
const CODE_SURFACES: &[&str] = &[
    "background",
    "userMessageBg",
    "customMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const DIFF_SURFACES: &[&str] = &[
    "background",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const CUSTOM_MESSAGE_SURFACES: &[&str] = &[
    "customMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];
const THINKING_TOKENS: &[&str] = &[
    "thinkingOff",
    "thinkingMinimal",
    "thinkingLow",
    "thinkingMedium",
    "thinkingHigh",
    "thinkingXhigh",
    "thinkingMax",
];
const THINKING_LEVELS: &[&str] = &[
    "thinking0",
    "thinking1",
    "thinking2",
    "thinking3",
    "thinking4",
    "thinking5",
    "thinking6",
];

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        fn each(
            rules: &mut Vec<Rule>,
            tokens: &[&'static str],
            surfaces: &'static [&'static str],
            level: &'static str,
        ) {
            for &token in tokens {
                rules.push(Rule {
                    token,
                    surfaces,
                    level,
                });
            }
        }
        let mut rules = Vec::new();
        each(&mut rules, PANELS, BG, "panel");
        rules.push(Rule {
            token: "text",
            surfaces: BG,
            level: "text",
        });
        rules.push(Rule {
            token: "text",
            surfaces: &["selectedBg"],
            level: "textOnPanel",
        });
        rules.push(Rule {
            token: "userMessageText",
            surfaces: &["userMessageBg"],
            level: "textOnPanel",
        });
        rules.push(Rule {
            token: "toolTitle",
            surfaces: TOOL_PANELS,
            level: "textOnPanel",
        });
        each(
            &mut rules,
            &["accent", "success", "error", "warning"],
            SIGNAL_SURFACES,
            "readable",
        );
        rules.push(Rule {
            token: "muted",
            surfaces: MUTED_SURFACES,
            level: "readable",
        });
        rules.push(Rule {
            token: "dim",
            surfaces: MUTED_SURFACES,
            level: "subtle",
        });
        rules.push(Rule {
            token: "thinkingText",
            surfaces: BG,
            level: "readable",
        });
        rules.push(Rule {
            token: "customMessageText",
            surfaces: CUSTOM_MESSAGE_SURFACES,
            level: "readable",
        });
        rules.push(Rule {
            token: "customMessageLabel",
            surfaces: LABEL_SURFACES,
            level: "readable",
        });
        rules.push(Rule {
            token: "toolOutput",
            surfaces: TOOL_OUTPUT_SURFACES,
            level: "readable",
        });
        each(
            &mut rules,
            &[
                "mdHeading",
                "mdLink",
                "mdLinkUrl",
                "mdCode",
                "mdQuote",
                "mdCodeBlockBorder",
                "mdListBullet",
            ],
            MESSAGE_SURFACES,
            "readable",
        );
        rules.push(Rule {
            token: "mdCodeBlock",
            surfaces: CODE_SURFACES,
            level: "readable",
        });
        each(
            &mut rules,
            &["toolDiffAdded", "toolDiffRemoved", "toolDiffContext"],
            DIFF_SURFACES,
            "readable",
        );
        each(
            &mut rules,
            &[
                "syntaxComment",
                "syntaxKeyword",
                "syntaxFunction",
                "syntaxVariable",
                "syntaxString",
                "syntaxNumber",
                "syntaxType",
                "syntaxOperator",
                "syntaxPunctuation",
            ],
            CODE_SURFACES,
            "readable",
        );
        rules.push(Rule {
            token: "searchMatchText",
            surfaces: &["searchMatchBg"],
            level: "readable",
        });
        each(
            &mut rules,
            &["bashMode", "border", "borderAccent"],
            BG,
            "readable",
        );
        rules.push(Rule {
            token: "borderMuted",
            surfaces: BG,
            level: "subtle",
        });
        each(
            &mut rules,
            &["mdQuoteBorder", "mdHr"],
            CODE_SURFACES,
            "readable",
        );
        rules.push(Rule {
            token: "scrollbarTrack",
            surfaces: BG,
            level: "track",
        });
        rules.push(Rule {
            token: "scrollbarThumb",
            surfaces: &["scrollbarTrack"],
            level: "thumb",
        });
        for (token, level) in THINKING_TOKENS.iter().zip(THINKING_LEVELS) {
            rules.push(Rule {
                token,
                surfaces: BG,
                level,
            });
        }
        rules
    })
}

fn solve_order() -> &'static [&'static str] {
    static ORDER: OnceLock<Vec<&'static str>> = OnceLock::new();
    ORDER.get_or_init(|| {
        fn visit(token: &'static str, rules: &'static [Rule], order: &mut Vec<&'static str>) {
            if order.contains(&token) {
                return;
            }
            for rule in rules.iter().filter(|rule| rule.token == token) {
                for &surface in rule.surfaces {
                    if surface != "background" {
                        visit(surface, rules, order);
                    }
                }
            }
            order.push(token);
        }
        let rules = rules();
        let mut order = Vec::with_capacity(TOKEN_ORDER.len());
        for rule in rules {
            visit(rule.token, rules, &mut order);
        }
        order
    })
}

fn oklab_lightness_of(rgb: Rgb) -> f64 {
    oklab_lightness(rgb.array())
}

fn relative_luminance(rgb: Rgb) -> f64 {
    let channel = |c: u8| {
        let value = f64::from(c) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
}

fn wcag_contrast(first: Rgb, second: Rgb) -> f64 {
    let a = relative_luminance(first);
    let b = relative_luminance(second);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(crate) fn terminal_appearance(background: Rgb, foreground: Option<Rgb>) -> Appearance {
    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    let white_contrast = wcag_contrast(white, background);
    let black_contrast = wcag_contrast(black, background);
    if let Some(foreground) = foreground {
        let foreground_l = oklab_lightness_of(foreground);
        let background_l = oklab_lightness_of(background);
        if (foreground_l - background_l).abs() > 0.05 {
            let appearance = if foreground_l > background_l {
                Appearance::Dark
            } else {
                Appearance::Light
            };
            let best = if appearance == Appearance::Dark {
                white_contrast
            } else {
                black_contrast
            };
            if best >= 4.5 {
                return appearance;
            }
        }
    }
    if white_contrast >= black_contrast {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

fn gaussian(value: f64, center: f64, width: f64) -> f64 {
    (-((value - center).powi(2)) / (2.0 * width.powi(2))).exp()
}

fn bell_weight(lightness: f64) -> f64 {
    let gaussian = |value: f64| gaussian(value, 0.5, 0.25);
    (gaussian(lightness) - gaussian(0.0)) / (1.0 - gaussian(0.0))
}

fn saturation_curve(family: Family, lightness: f64) -> f64 {
    let floor = if family.max_saturation > 0.0 {
        family.min_saturation / family.max_saturation
    } else {
        1.0
    };
    floor + (1.0 - floor) * bell_weight(lightness)
}

#[derive(Clone, Copy)]
struct Source {
    h: f64,
    s: f64,
    l: f64,
    chroma: f64,
}

fn source_of(rgb: Rgb) -> Source {
    let (h, s, l) = rgb_to_okhsl(rgb.array());
    Source {
        h,
        s,
        l,
        chroma: rgb_chroma(rgb.array()),
    }
}

fn okhsl_of(rgb: Rgb) -> (f64, f64, f64) {
    rgb_to_okhsl(rgb.array())
}

fn anchored(source: Source, family: Family, lightness: f64, saturation: f64) -> Rgb {
    let anchor = saturation_curve(family, source.l);
    let falloff = if anchor > 0.0 {
        (saturation_curve(family, lightness) / anchor).min(1.0)
    } else {
        1.0
    };
    let color = okhsl_to_rgb(source.h, source.s * falloff * saturation, lightness);
    let cap = source.chroma * falloff * saturation;
    let (l, c) = rgb_oklch(color);
    if c <= cap {
        color.into()
    } else {
        oklch_to_rgb(l, cap, source.h).into()
    }
}

fn paint(token: &str, oklab_l: f64, palette: Option<&[Source]>, saturation: f64) -> Rgb {
    let lightness = oklab_to_okhsl_lightness(oklab_l);
    let family = token_family(token);
    if palette.is_none() {
        let saturation_here = (family.min_saturation
            + (family.max_saturation - family.min_saturation) * bell_weight(lightness))
            * saturation;
        return okhsl_to_rgb(family.hue, saturation_here, lightness).into();
    }
    anchored(
        palette.unwrap()[token_slot(token)],
        family,
        lightness,
        saturation,
    )
}

fn hex_of(rgb: Rgb) -> String {
    rgb.hex()
}

fn with_text_contrast(color: Rgb, surfaces: &[Rgb], lighter: bool) -> Rgb {
    let meets = |candidate: Rgb| {
        surfaces
            .iter()
            .all(|surface| wcag_contrast(candidate, *surface) >= 4.5)
    };
    if meets(color) {
        return color;
    }
    let (h, s, l) = okhsl_of(color);
    let at = |lightness: f64| Rgb::from(okhsl_to_rgb(h, s, lightness));
    let extreme = if lighter { 1.0 } else { 0.0 };
    if !meets(at(extreme)) {
        return at(extreme);
    }
    let mut low = l;
    let mut high = extreme;
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if meets(at(middle)) {
            high = middle
        } else {
            low = middle
        }
    }
    at(high)
}

fn target(level: &str, appearance: Appearance, surface_lightness: f64, t: f64) -> Option<f64> {
    let extreme = if appearance == Appearance::Dark {
        1.0
    } else {
        0.0
    };
    let reached = level_target(level, appearance, surface_lightness);
    if reached.is_none() && t == 0.0 {
        return None;
    }
    let distance = reached.unwrap_or(extreme) - surface_lightness;
    let floor_level = if appearance == Appearance::Dark {
        "readable"
    } else {
        "subtle"
    };
    let floor = level_target(floor_level, appearance, surface_lightness).unwrap_or(extreme)
        - surface_lightness;
    let compressed = if distance.abs() > floor.abs() {
        distance - (distance - floor) * t.min(1.0)
    } else {
        distance
    };
    Some(surface_lightness + compressed * (1.0 - (t - 1.0).max(0.0)))
}

fn solve(
    appearance: Appearance,
    background: Rgb,
    palette: Option<&[Source]>,
    saturation: f64,
    t: f64,
) -> Option<HashMap<&'static str, Rgb>> {
    let lighter = appearance == Appearance::Dark;
    let background_l = oklab_lightness_of(background);
    let extreme_text = if lighter {
        Rgb::new(255, 255, 255)
    } else {
        Rgb::new(0, 0, 0)
    };
    let readable = |color: Rgb| wcag_contrast(extreme_text, color) >= 4.5;
    let limit_panel = |token: &str, lightness: f64| -> Rgb {
        let color = paint(token, lightness, palette, saturation);
        if readable(color) {
            return color;
        }
        let (mut low, mut high) = (background_l, lightness);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            if readable(paint(token, middle, palette, saturation)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        paint(token, low, palette, saturation)
    };
    let mut colors: HashMap<&'static str, Rgb> = HashMap::new();
    colors.insert("background", background);
    for &token in solve_order() {
        let mut targets = Vec::new();
        for rule in rules().iter().filter(|rule| rule.token == token) {
            for &surface in rule.surfaces {
                let surface_color = colors.get(surface).copied().unwrap_or(background);
                let value = target(rule.level, appearance, oklab_lightness_of(surface_color), t)?;
                if !(0.0..=1.0).contains(&value) {
                    return None;
                }
                targets.push(value);
            }
        }
        let lightness = if lighter {
            targets.iter().copied().fold(f64::MIN, f64::max)
        } else {
            targets.iter().copied().fold(f64::MAX, f64::min)
        };
        let color = if PANELS.contains(&token) {
            limit_panel(token, lightness)
        } else {
            paint(token, lightness, palette, saturation)
        };
        colors.insert(token, color);
    }
    Some(colors)
}

fn solve_theme(
    appearance: Appearance,
    background: Rgb,
    palette: Option<&[Source]>,
    saturation: f64,
) -> (HashMap<&'static str, Rgb>, f64) {
    let mut relaxation = 0.0;
    let mut colors = solve(appearance, background, palette, saturation, relaxation);
    if colors.is_none() {
        let mut low = 0.0;
        let mut high = 2.0;
        colors = solve(appearance, background, palette, saturation, high);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            match solve(appearance, background, palette, saturation, middle) {
                Some(attempt) => {
                    high = middle;
                    colors = Some(attempt);
                }
                None => low = middle,
            }
        }
        relaxation = high;
    }
    (colors.unwrap_or_default(), relaxation)
}

fn indexed_colors(appearance: Appearance) -> Generated {
    let mut colors = Vec::with_capacity(TOKEN_ORDER.len());
    let mut dim = Vec::new();
    for &token in TOKEN_ORDER {
        if PANELS.contains(&token) {
            colors.push((token, String::new()));
            continue;
        }
        let neutral = family_name(token) == "neutral";
        let color = if !neutral {
            token_slot(token).to_string()
        } else {
            String::new()
        };
        colors.push((token, color));
        if neutral && !FOREGROUND_TOKENS.contains(&token) {
            dim.push(token);
        }
    }
    Generated {
        colors,
        dim,
        appearance: Some(appearance),
    }
}

pub(crate) struct Generated {
    pub(crate) colors: Vec<(&'static str, String)>,
    #[allow(dead_code)]
    pub(crate) dim: Vec<&'static str>,
    #[allow(dead_code)]
    pub(crate) appearance: Option<Appearance>,
}

pub(crate) fn generate(reported: &TerminalColors, appearance_hint: Appearance) -> Generated {
    let saturation = 1.0_f64.clamp(0.0, 1.0);
    let Some(background) = reported.background else {
        return indexed_colors(appearance_hint);
    };
    let appearance = terminal_appearance(background, reported.foreground);
    let lighter = appearance == Appearance::Dark;
    let palette: Option<Vec<Source>> = reported
        .palette
        .as_ref()
        .filter(|palette| palette.len() == 16)
        .map(|palette| palette.iter().copied().map(source_of).collect());
    let (solved, relaxation) = solve_theme(appearance, background, palette.as_deref(), saturation);
    let mut colors: Vec<(&'static str, String)> = TOKEN_ORDER
        .iter()
        .map(|&token| {
            (
                token,
                solved.get(token).copied().map(hex_of).unwrap_or_default(),
            )
        })
        .collect();
    for &token in FOREGROUND_TOKENS {
        let surfaces: Vec<Rgb> = rules()
            .iter()
            .filter(|rule| rule.token == token)
            .flat_map(|rule| rule.surfaces.iter())
            .map(|surface| solved.get(surface).copied().unwrap_or(background))
            .collect();
        let mut text = solved.get(token).copied();
        if let Some(foreground) = reported.foreground {
            let targets: Vec<Option<f64>> = surfaces
                .iter()
                .map(|surface| {
                    target(
                        "emphasis",
                        appearance,
                        oklab_lightness_of(*surface),
                        relaxation,
                    )
                })
                .collect();
            if targets
                .iter()
                .all(|value| value.is_some_and(|value| (0.0..=1.0).contains(&value)))
            {
                let needed = if lighter {
                    targets.iter().flatten().copied().fold(f64::MIN, f64::max)
                } else {
                    targets.iter().flatten().copied().fold(f64::MAX, f64::min)
                };
                let foreground_l = oklab_lightness_of(foreground);
                if (lighter && foreground_l >= needed) || (!lighter && foreground_l <= needed) {
                    if let Some(position) = colors.iter().position(|(key, _)| *key == token) {
                        colors[position].1 = String::new();
                    }
                    continue;
                }
                text = Some(anchored(
                    source_of(foreground),
                    family("neutral"),
                    oklab_to_okhsl_lightness(needed),
                    saturation,
                ));
            }
        }
        if let Some(text) = text {
            let text = with_text_contrast(text, &surfaces, lighter);
            if let Some(position) = colors.iter().position(|(key, _)| *key == token) {
                colors[position].1 = hex_of(text);
            }
        }
    }
    Generated {
        colors,
        dim: Vec::new(),
        appearance: Some(appearance),
    }
}

pub(crate) fn css_line(token: &str, color: &str) -> String {
    format!("--{token}: {color};")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TerminalColors {
        let colors = [
            0x45475a, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xca9ee6, 0x81c8be, 0xbabfc6,
            0x515467, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xca9ee6, 0x81c8be, 0xbabfc6,
        ];
        TerminalColors {
            foreground: Some(Rgb::new(0xcd, 0xd6, 0xf4)),
            background: Some(Rgb::new(0x1e, 0x1e, 0x2e)),
            palette: Some(
                colors
                    .into_iter()
                    .map(|color| {
                        Rgb::new((color >> 16) as u8, ((color >> 8) & 255) as u8, color as u8)
                    })
                    .collect(),
            ),
        }
    }

    #[test]
    fn matches_the_reference_system_theme() {
        let generated = generate(&sample(), Appearance::Dark);
        let expected = [
            ("selectedBg", "#203056"),
            ("searchMatchBg", "#3d3014"),
            ("userMessageBg", "#203056"),
            ("customMessageBg", "#402350"),
            ("toolPendingBg", "#30313a"),
            ("toolSuccessBg", "#27381a"),
            ("toolErrorBg", "#4a2626"),
            ("text", ""),
            ("userMessageText", ""),
            ("customMessageText", "#9b9fb3"),
            ("toolTitle", ""),
            ("syntaxOperator", "#9b9fb3"),
            ("syntaxPunctuation", "#9b9fb3"),
            ("muted", "#9b9fb3"),
            ("dim", "#7e8196"),
            ("thinkingText", "#9498ad"),
            ("toolOutput", "#9b9fb3"),
            ("mdLinkUrl", "#9b9fb3"),
            ("mdQuote", "#9b9fb3"),
            ("mdQuoteBorder", "#9b9fb3"),
            ("mdHr", "#9b9fb3"),
            ("mdCodeBlockBorder", "#9b9fb3"),
            ("toolDiffContext", "#9b9fb3"),
            ("syntaxComment", "#9b9fb3"),
            ("scrollbarTrack", "#454857"),
            ("scrollbarThumb", "#9598ad"),
            ("searchMatchText", "#9b9fb3"),
            ("borderMuted", "#76798d"),
            ("accent", "#b78cd2"),
            ("borderAccent", "#b085cb"),
            ("customMessageLabel", "#b78cd2"),
            ("mdCode", "#b78cd2"),
            ("mdListBullet", "#b78cd2"),
            ("syntaxType", "#b78cd2"),
            ("border", "#7a97da"),
            ("mdLink", "#819ee2"),
            ("syntaxKeyword", "#819fe2"),
            ("syntaxVariable", "#68afa5"),
            ("success", "#85af68"),
            ("mdCodeBlock", "#85af68"),
            ("toolDiffAdded", "#85af68"),
            ("bashMode", "#7ea761"),
            ("syntaxNumber", "#b78cd2"),
            ("error", "#e37e81"),
            ("toolDiffRemoved", "#e37e81"),
            ("warning", "#b89c65"),
            ("mdHeading", "#b89c65"),
            ("syntaxFunction", "#b89c65"),
            ("syntaxString", "#85af68"),
            ("thinkingOff", "#6b6e82"),
            ("thinkingMinimal", "#5974b4"),
            ("thinkingLow", "#5f7bbb"),
            ("thinkingMedium", "#519188"),
            ("thinkingHigh", "#a075ba"),
            ("thinkingXhigh", "#a67bc1"),
            ("thinkingMax", "#d77476"),
        ];
        assert_eq!(generated.colors.len(), TOKEN_ORDER.len());
        for (token, color) in expected {
            assert_eq!(
                generated.colors.iter().find(|(key, _)| *key == token),
                Some(&(token, color.to_owned())),
                "{token}"
            );
        }
    }

    #[test]
    fn background_without_a_palette_uses_family_hues() {
        let generated = generate(
            &TerminalColors {
                foreground: None,
                background: Some(Rgb::new(0x1e, 0x1e, 0x2e)),
                palette: None,
            },
            Appearance::Dark,
        );
        assert_eq!(
            generated.colors.iter().find(|(key, _)| *key == "text"),
            Some(&("text", "#dddfe0".to_owned()))
        );
        assert_eq!(
            generated
                .colors
                .iter()
                .find(|(key, _)| *key == "warning")
                .unwrap()
                .1,
            "#ca961d"
        );
    }

    #[test]
    fn no_reported_background_uses_indexed_colors() {
        let generated = generate(&TerminalColors::default(), Appearance::Light);
        assert_eq!(generated.appearance, Some(Appearance::Light));
        assert_eq!(
            generated.colors.iter().find(|(key, _)| *key == "error"),
            Some(&("error", "1".to_owned()))
        );
        assert_eq!(
            generated
                .colors
                .iter()
                .find(|(key, _)| *key == "selectedBg"),
            Some(&("selectedBg", String::new()))
        );
        assert!(generated.dim.contains(&"dim"));
    }
}
