//! Theme color conversion adapted from Pi's implementation of Björn Ottosson's OKHSL.
//! Copyright (c) 2021 Björn Ottosson. Distributed under the MIT license (see LICENSE).
use std::array;

type Triple = [f64; 3];
const RGB: [Triple; 3] = [
    [4.076741636075958, -3.307711539258063, 0.2309699031821043],
    [-1.2684379732850315, 2.609757349287688, -0.341319376002657],
    [-0.0041960761386756, -0.7034186179359362, 1.7076146940746117],
];

fn dot(a: Triple, b: Triple) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

struct Hue {
    a: f64,
    b: f64,
    slopes: Triple,
}

impl Hue {
    fn new(h: f64) -> Self {
        let (b, a) = h.rem_euclid(360.0).to_radians().sin_cos();
        Self {
            a,
            b,
            slopes: [
                0.3963377773761749 * a + 0.2158037573099136 * b,
                -0.1055613458156586 * a - 0.0638541728258133 * b,
                -0.0894841775298119 * a - 1.2914855480194092 * b,
            ],
        }
    }
    fn linear(&self, l: f64, c: f64) -> Triple {
        let cubes = self.slopes.map(|s| (l + c * s).powi(3));
        RGB.map(|row| dot(row, cubes))
    }
    // Halley's method refines the point where an sRGB channel meets 0 or 1.
    fn correction(&self, l: f64, c: f64, row: Triple, target: f64) -> (f64, f64) {
        let base = self.slopes.map(|s| l + c * s);
        let f = dot(row, base.map(|v| v.powi(3))) - target;
        let first = dot(
            row,
            array::from_fn(|i| 3.0 * self.slopes[i] * base[i].powi(2)),
        );
        let second = dot(
            row,
            array::from_fn(|i| 6.0 * self.slopes[i].powi(2) * base[i]),
        );
        let u = first / (first * first - 0.5 * f * second);
        (-f * u, u)
    }
    fn chroma_stops(&self, l: f64) -> Triple {
        let (a, b) = (self.a, self.b);
        let (row, [k0, k1, k2, k3, k4]) = if -1.8817031 * a - 0.80936501 * b > 1.0 {
            (
                RGB[0],
                [1.19086277, 1.76576728, 0.59662641, 0.75515197, 0.56771245],
            )
        } else if 1.8144408 * a - 1.19445267 * b > 1.0 {
            (
                RGB[1],
                [0.73956515, -0.45954404, 0.08285427, 0.12541073, -0.14503204],
            )
        } else {
            (
                RGB[2],
                [1.35733652, -0.00915799, -1.1513021, -0.50559606, 0.00692167],
            )
        };
        let estimate = k0 + k1 * a + k2 * b + k3 * a * a + k4 * a * b;
        let saturation = estimate + self.correction(1.0, estimate, row, 0.0).0;
        let cusp_l = (1.0 / self.linear(1.0, saturation).into_iter().fold(0.0, f64::max)).cbrt();
        let cusp_c = saturation * cusp_l;
        let edge = (l * saturation).min((1.0 - l) * cusp_c / (1.0 - cusp_l));
        let max = if l <= cusp_l {
            edge
        } else {
            edge + RGB
                .into_iter()
                .map(|row| self.correction(l, edge, row, 1.0))
                .filter(|(_, u)| *u >= 0.0)
                .map(|(step, _)| step)
                .fold(f64::MAX, f64::min)
        };
        let mid_s = 0.11516993
            + 1.0
                / (7.4477897
                    + 4.1590124 * b
                    + a * (-2.19557347
                        + 1.75198401 * b
                        + a * (-2.13704948 - 10.02301043 * b
                            + a * (-4.24894561 + 5.38770819 * b + 4.69891013 * a))));
        let mid_t = 0.11239642
            + 1.0
                / (1.6132032 - 0.68124379 * b
                    + a * (0.40370612
                        + 0.90148123 * b
                        + a * (-0.27087943
                            + 0.6122399 * b
                            + a * (0.00299215 - 0.45399568 * b - 0.14661872 * a))));
        let mid =
            0.9 * (max / edge) * ((l * mid_s).powi(-4) + ((1.0 - l) * mid_t).powi(-4)).powf(-0.25);
        let low = ((l * 0.4).powi(-2) + ((1.0 - l) * 0.8).powi(-2))
            .sqrt()
            .recip();
        [low, mid, max]
    }
    fn hsl(&self, s: f64, lightness: f64) -> Triple {
        let l = (lightness * lightness + 0.206 * lightness) / ((1.206 / 1.03) * (lightness + 0.03));
        if !(0.0..1.0).contains(&l) || l == 0.0 || s == 0.0 {
            return self.linear(l, 0.0);
        }
        let [low, mid, max] = self.chroma_stops(l);
        let (t, k, span, start) = if s < 0.8 {
            (1.25 * s, 0.8 * low, mid, 0.0)
        } else {
            (5.0 * (s - 0.8), 0.3125 * mid * mid / low, max - mid, mid)
        };
        self.linear(l, start + t * k / (1.0 - (1.0 - k / span) * t))
    }
    fn lch(&self, l: f64, c: f64) -> Triple {
        let in_gamut = |v: Triple| v.iter().all(|x| (-1e-7..=1.0 + 1e-7).contains(x));
        let direct = self.linear(l, c);
        if in_gamut(direct) {
            return direct;
        }
        let (mut low, mut high) = (0.0, c);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if in_gamut(self.linear(l, mid)) {
                low = mid;
            } else {
                high = mid;
            }
        }
        self.linear(l, low)
    }
}

fn srgb_to_linear(value: f64) -> f64 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(value: f64) -> f64 {
    if value > 0.0031308 {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    } else {
        12.92 * value
    }
}

fn encode(linear: Triple) -> [u8; 3] {
    linear.map(|value| (linear_to_srgb(value).clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub(crate) fn oklab_lightness(rgb: [u8; 3]) -> f64 {
    let [r, g, b] = rgb.map(|channel| srgb_to_linear(f64::from(channel) / 255.0));
    let l = (0.4122214694707629 * r + 0.5363325372617349 * g + 0.0514459932675022 * b)
        .cbrt();
    let m = (0.2119034958178251 * r + 0.6806995506452344 * g + 0.1073969535369405 * b)
        .cbrt();
    let s = (0.0883024591900564 * r + 0.2817188391361215 * g + 0.6299787016738222 * b)
        .cbrt();
    0.210454268309314 * l + 0.793617774702305 * m - 0.0040720430116193 * s
}

pub(crate) fn oklab_to_okhsl_lightness(value: f64) -> f64 {
    const K1: f64 = 0.206;
    const K2: f64 = 0.03;
    const K3: f64 = (1.0 + K1) / (1.0 + K2);
    let base = K3 * value - K1;
    0.5 * (base + (base * base + 4.0 * K2 * K3 * value).sqrt())
}

fn rgb_to_oklab(rgb: [u8; 3]) -> Triple {
    let [r, g, b] = rgb.map(|channel| srgb_to_linear(f64::from(channel) / 255.0));
    let l = (0.4122214694707629 * r + 0.5363325372617349 * g + 0.0514459932675022 * b)
        .cbrt();
    let m = (0.2119034958178251 * r + 0.6806995506452344 * g + 0.1073969535369405 * b)
        .cbrt();
    let s = (0.0883024591900564 * r + 0.2817188391361215 * g + 0.6299787016738222 * b)
        .cbrt();
    [
        0.210454268309314 * l + 0.793617774702305 * m - 0.0040720430116193 * s,
        1.9779985324311684 * l - 2.42859224204858 * m + 0.450593709617411 * s,
        0.0259040424655478 * l + 0.7827717124575296 * m - 0.8086757549230774 * s,
    ]
}

/// OKHSL hue, saturation and lightness for an sRGB color.
pub(crate) fn rgb_to_okhsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let [l, a, b] = rgb_to_oklab(rgb);
    let chroma = a.hypot(b);
    let lightness = oklab_to_okhsl_lightness(l);
    if chroma < 1e-9 || !(0.0..1.0).contains(&lightness) || lightness == 0.0 || lightness == 1.0 {
        return (0.0, 0.0, lightness);
    }
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    let [c0, c_mid, c_max] = Hue::new(hue).chroma_stops(l);
    let saturation = if chroma < c_mid {
        let k1 = 0.8 * c0;
        0.8 * (chroma / (k1 + (1.0 - k1 / c_mid) * chroma))
    } else {
        let k1 = 0.2 * c_mid * c_mid * 1.25 * 1.25 / c0;
        let offset = chroma - c_mid;
        0.8 + 0.2 * (offset / (k1 + (1.0 - k1 / (c_max - c_mid)) * offset))
    };
    (hue, saturation.clamp(0.0, 1.0), lightness)
}

/// OKLCH lightness and chroma for an sRGB color.
pub(crate) fn rgb_oklch(rgb: [u8; 3]) -> (f64, f64) {
    let [l, a, b] = rgb_to_oklab(rgb);
    (l, a.hypot(b))
}

/// OKLCH chroma for an sRGB color.
pub(crate) fn rgb_chroma(rgb: [u8; 3]) -> f64 {
    rgb_oklch(rgb).1
}

pub(crate) fn okhsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> [u8; 3] {
    encode(Hue::new(hue).hsl(saturation, lightness))
}

pub(crate) fn oklch_to_rgb(lightness: f64, chroma: f64, hue: f64) -> [u8; 3] {
    encode(Hue::new(hue).lch(lightness, chroma))
}

fn fraction(s: &str) -> Option<f64> {
    let value = if let Some(percent) = s.strip_suffix('%') {
        percent.parse::<f64>().ok()? / 100.0
    } else {
        s.parse().ok()?
    };
    (0.0..=1.0).contains(&value).then_some(value)
}
fn degrees(s: &str) -> Option<f64> {
    s.strip_suffix("deg")
        .unwrap_or(s)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(super) fn parse(input: &str) -> Option<[u8; 3]> {
    let input = input.to_ascii_lowercase();
    let (space, channels) = input.strip_suffix(')')?.split_once('(')?;
    let mut parts = channels.split_whitespace();
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let linear = match space {
        "oklch" => Hue::new(degrees(c)?).lch(
            fraction(a)?,
            b.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)?,
        ),
        "okhsl" => Hue::new(degrees(a)?).hsl(fraction(b)?, fraction(c)?),
        _ => return None,
    };
    Some(encode(linear))
}
