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
    Some(linear.map(|v| {
        let encoded = if v > 0.0031308 {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        } else {
            12.92 * v
        };
        (encoded.clamp(0.0, 1.0) * 255.0).round() as u8
    }))
}
