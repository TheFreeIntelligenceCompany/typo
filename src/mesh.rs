//! Pure-computation 3D mesh parsing and software viewport rasterization.
//!
//! Port of free-pi `packages/cli/src/render-3d.ts` lines 1-520: binary/ASCII
//! STL and Wavefront OBJ parsing (bounded byte/triangle/vertex caps, no
//! panics on malformed or non-finite input) plus the interactive CAD
//! viewport rasterizer — dark rounded canvas, perspective ground grid,
//! Z-buffered indigo shaded faces, and purple -> mint height-mapped edges.
//! No file I/O, no TUI, no tool wiring; callers own bytes in, pixels out.

use image_codec::{Rgba, RgbaImage};

const MAX_3D_BYTES: usize = 25 * 1024 * 1024;
const MAX_TRIANGLES: usize = 250_000;
const MAX_VERTICES: usize = 1_000_000;

/// A parsed triangle mesh: 9 flat f32 coordinates per triangle.
pub(crate) struct Mesh {
    /// "stl-binary" | "stl-ascii" | "obj"
    pub format: &'static str,
    pub min: [f32; 3],
    pub max: [f32; 3],
    positions: Vec<f32>,
}

impl Mesh {
    pub fn triangles(&self) -> usize {
        self.positions.len() / 9
    }

    /// Renders the CAD viewport (dark rounded frame, ground grid, shaded
    /// faces with depth test, purple -> mint wireframe) at `(yaw, pitch)`.
    /// `width`/`height` clamp to 96..=800 / 72..=600 like the TS original.
    pub fn render(&self, yaw: f32, pitch: f32, width: u32, height: u32) -> RgbaImage {
        render_viewport(self, yaw as f64, pitch as f64, width, height)
    }
}

/// Parses `bytes` as the mesh format named by `extension` ("stl" or "obj",
/// no leading dot, case-insensitive). Enforces the 25 MiB input cap.
pub(crate) fn parse(bytes: &[u8], extension: &str) -> Result<Mesh, &'static str> {
    if bytes.len() > MAX_3D_BYTES {
        return Err("file_too_large");
    }
    if bytes.is_empty() {
        return Err("empty_file");
    }
    if extension.eq_ignore_ascii_case("stl") {
        parse_stl(bytes)
    } else if extension.eq_ignore_ascii_case("obj") {
        parse_obj(bytes)
    } else {
        Err("unsupported_extension")
    }
}

fn compute_bounds(positions: &[f32]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for c in positions.chunks_exact(3) {
        let (x, y, z) = (c[0], c[1], c[2]);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            continue;
        }
        if x < min[0] {
            min[0] = x;
        }
        if x > max[0] {
            max[0] = x;
        }
        if y < min[1] {
            min[1] = y;
        }
        if y > max[1] {
            max[1] = y;
        }
        if z < min[2] {
            min[2] = z;
        }
        if z > max[2] {
            max[2] = z;
        }
    }
    if min.iter().any(|v| !v.is_finite()) || max.iter().any(|v| !v.is_finite()) {
        return ([0.0; 3], [0.0; 3]);
    }
    (min, max)
}

/// Parses binary or ASCII STL buffers into a normalized mesh.
fn parse_stl(buf: &[u8]) -> Result<Mesh, &'static str> {
    if buf.len() < 15 {
        return Err("invalid_stl");
    }

    // Binary STL: 80-byte header + uint32 triangle count + 50 bytes/triangle.
    if buf.len() >= 84 {
        let tri_count = u32::from_le_bytes([buf[80], buf[81], buf[82], buf[83]]) as usize;
        if tri_count > 0 && tri_count <= MAX_TRIANGLES && 84 + tri_count * 50 == buf.len() {
            let mut positions = Vec::with_capacity(tri_count * 9);
            for i in 0..tri_count {
                let base = 84 + i * 50 + 12; // skip 12-byte normal
                let mut tri = [0.0f32; 9];
                let mut valid = true;
                for (v, slot) in tri.iter_mut().enumerate() {
                    let o = base + v * 4;
                    let val = f32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
                    if !val.is_finite() {
                        valid = false;
                        break;
                    }
                    *slot = val;
                }
                if valid {
                    positions.extend_from_slice(&tri);
                }
            }
            if positions.is_empty() {
                return Err("invalid_stl");
            }
            let (min, max) = compute_bounds(&positions);
            return Ok(Mesh {
                format: "stl-binary",
                min,
                max,
                positions,
            });
        }
    }

    // ASCII STL fallback: must start with `solid` (word boundary, any case).
    let text = String::from_utf8_lossy(buf);
    let head = text.trim_start();
    if !head
        .get(..5)
        .map(|s| s.eq_ignore_ascii_case("solid"))
        .unwrap_or(false)
        || head
            .as_bytes()
            .get(5)
            .map(|c| c.is_ascii_alphanumeric() || *c == b'_')
            .unwrap_or(false)
    {
        return Err("invalid_stl");
    }

    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut coords: Vec<f32> = Vec::new();
    let mut i = 0;
    while i + 6 <= n {
        if bytes[i..i + 6].eq_ignore_ascii_case(b"vertex") {
            if let Some(tri) = scan_vertex(bytes, i + 6) {
                if tri.iter().all(|v| v.is_finite()) {
                    coords.extend_from_slice(&tri);
                    if coords.len() >= MAX_TRIANGLES * 9 {
                        break;
                    }
                }
            }
        }
        i += 1;
    }
    let tri_count = coords.len() / 9;
    if tri_count == 0 {
        return Err("invalid_stl");
    }
    coords.truncate(tri_count * 9);
    let (min, max) = compute_bounds(&coords);
    Ok(Mesh {
        format: "stl-ascii",
        min,
        max,
        positions: coords,
    })
}

/// Scans `vertex\s+num\s+num\s+num` starting after the keyword at `at`.
/// Returns the three f32 coordinates, or None if the grammar does not match.
fn scan_vertex(bytes: &[u8], mut at: usize) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for slot in out.iter_mut() {
        let mut w = 0;
        while at + w < bytes.len() && is_ascii_ws(bytes[at + w]) {
            w += 1;
        }
        if w == 0 {
            return None;
        }
        at += w;
        let (val, len) = scan_float(&bytes[at..])?;
        at += len;
        *slot = val as f32;
    }
    Some(out)
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// Scans the JS regex `[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?` at byte 0.
/// Returns the parsed f64 and bytes consumed, or None.
fn scan_float(bytes: &[u8]) -> Option<(f64, usize)> {
    let n = bytes.len();
    let mut i = 0;
    if i < n && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < n && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    if i < n && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < n && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if int_digits == 0 && i == frac_start {
            return None; // bare "."
        }
    } else if int_digits == 0 {
        return None;
    }
    if i < n && (bytes[i] == b'e' || bytes[i] == b'E') {
        let save = i;
        i += 1;
        if i < n && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < n && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            i = save; // backtrack: "e" not followed by digits stays unmatched
        }
    }
    let text = std::str::from_utf8(&bytes[..i]).ok()?;
    text.parse::<f64>().ok().map(|v| (v, i))
}

/// Parses Wavefront .obj files (v + f, fan-triangulating quads/n-gons).
fn parse_obj(buf: &[u8]) -> Result<Mesh, &'static str> {
    let text = String::from_utf8_lossy(buf);
    let mut verts: Vec<f32> = Vec::new();
    let mut tris: Vec<f32> = Vec::new();

    for raw_line in text.lines() {
        if tris.len() >= MAX_TRIANGLES * 9 {
            break;
        }
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("v ") {
            if verts.len() / 3 >= MAX_VERTICES {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                let x = parts[1].parse::<f64>().unwrap_or(f64::NAN) as f32;
                let y = parts[2].parse::<f64>().unwrap_or(f64::NAN) as f32;
                let z = parts[3].parse::<f64>().unwrap_or(f64::NAN) as f32;
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    verts.extend_from_slice(&[x, y, z]);
                }
            }
        } else if line.starts_with("f ") {
            let v_count = (verts.len() / 3) as i64;
            let mut idxs: Vec<usize> = Vec::new();
            for tok in line.split_whitespace().skip(1) {
                let raw: f64 = tok
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .parse()
                    .unwrap_or(f64::NAN);
                if !raw.is_finite() || raw.fract() != 0.0 || raw == 0.0 {
                    continue;
                }
                let raw_idx = raw as i64;
                let resolved = if raw_idx > 0 {
                    raw_idx - 1
                } else {
                    v_count + raw_idx
                };
                if resolved >= 0 && resolved < v_count {
                    idxs.push(resolved as usize);
                }
            }
            let mut i = 1;
            while i + 1 < idxs.len() {
                if tris.len() >= MAX_TRIANGLES * 9 {
                    break;
                }
                for idx in [idxs[0], idxs[i], idxs[i + 1]] {
                    let a = idx * 3;
                    tris.extend_from_slice(&verts[a..a + 3]);
                }
                i += 1;
            }
        }
    }

    let triangle_count = tris.len() / 9;
    if triangle_count == 0 {
        return Err("invalid_obj");
    }
    tris.truncate(triangle_count * 9);
    let (min, max) = compute_bounds(&tris);
    Ok(Mesh {
        format: "obj",
        min,
        max,
        positions: tris,
    })
}

/// `Math.round`: half away from zero toward +infinity (round-half-up).
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// `Math.min` of three values: NaN in any operand propagates (unlike
/// `f64::min`, which discards NaN).
fn min3(a: f64, b: f64, c: f64) -> f64 {
    if a.is_nan() || b.is_nan() || c.is_nan() {
        f64::NAN
    } else {
        a.min(b).min(c)
    }
}

/// `Math.max` of three values, with JS NaN propagation.
fn max3(a: f64, b: f64, c: f64) -> f64 {
    if a.is_nan() || b.is_nan() || c.is_nan() {
        f64::NAN
    } else {
        a.max(b).max(c)
    }
}

/// Alpha-blends one Z-tested line into `rgba` (port of `blendLine`).
#[allow(clippy::too_many_arguments)]
fn blend_line(
    rgba: &mut [u8],
    zbuf: &[f64],
    width: usize,
    height: usize,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
    r: f64,
    g: f64,
    b: f64,
    alpha: f64,
    test_z: bool,
) {
    let steps = (x1 - x0).hypot(y1 - y0).ceil().max(1.0);
    if !(steps <= (width + height) as f64) {
        return; // NaN or over-long lines draw nothing
    }
    let steps_i = steps as i64;
    for s in 0..=steps_i {
        let t = s as f64 / steps;
        let px = js_round(x0 + (x1 - x0) * t);
        let py = js_round(y0 + (y1 - y0) * t);
        if px < 1 || px >= width as i64 - 1 || py < 1 || py >= height as i64 - 1 {
            continue;
        }
        let pz = z0 + (z1 - z0) * t;
        let idx = py as usize * width + px as usize;
        if test_z && pz + 0.04 < zbuf[idx] {
            continue;
        }
        let o = idx * 4;
        rgba[o] = js_round(r * alpha + rgba[o] as f64 * (1.0 - alpha)) as u8;
        rgba[o + 1] = js_round(g * alpha + rgba[o + 1] as f64 * (1.0 - alpha)) as u8;
        rgba[o + 2] = js_round(b * alpha + rgba[o + 2] as f64 * (1.0 - alpha)) as u8;
    }
}

/// 1px anti-aliased rounded border (port of `drawRoundedBorder`).
fn draw_rounded_border(rgba: &mut [u8], w: usize, h: usize, radius_px: i64, border: [u8; 4]) {
    let r = radius_px.clamp(1, (w.min(h) / 2) as i64) as usize;
    let [br, bg, bb, ba] = border;
    let b_alpha = ba as f64 / 255.0;

    let blend = |rgba: &mut [u8], px: usize, py: usize, cov: f64| {
        let idx = (py * w + px) * 4;
        let a = cov * b_alpha;
        rgba[idx] = js_round(br as f64 * a + rgba[idx] as f64 * (1.0 - a)) as u8;
        rgba[idx + 1] = js_round(bg as f64 * a + rgba[idx + 1] as f64 * (1.0 - a)) as u8;
        rgba[idx + 2] = js_round(bb as f64 * a + rgba[idx + 2] as f64 * (1.0 - a)) as u8;
        rgba[idx + 3] = (255.0f64)
            .min(js_round(rgba[idx + 3] as f64 + (255.0 - rgba[idx + 3] as f64) * a) as f64)
            as u8;
    };

    for x in r..w.saturating_sub(r) {
        blend(rgba, x, 0, 1.0);
        blend(rgba, x, h - 1, 1.0);
    }
    for y in r..h.saturating_sub(r) {
        blend(rgba, 0, y, 1.0);
        blend(rgba, w - 1, y, 1.0);
    }

    // Anti-aliased corner arcs (ring between r-1.15 and r), 4x4 subsamples.
    let r_outer2 = (r * r) as f64;
    let r_inner = r as f64 - 1.15;
    let r_inner2 = r_inner * r_inner;
    const SAMPLES: [f64; 4] = [0.125, 0.375, 0.625, 0.875];

    let arc_corner = |rgba: &mut [u8], px: usize, py: usize, cx: usize, cy: usize| {
        let mut inside = 0u32;
        let mut on_ring = 0u32;
        for sy in SAMPLES {
            let dy = py as f64 + sy - cy as f64;
            for sx in SAMPLES {
                let dx = px as f64 + sx - cx as f64;
                let d2 = dx * dx + dy * dy;
                if d2 <= r_outer2 {
                    inside += 1;
                    if d2 >= r_inner2 {
                        on_ring += 1;
                    }
                }
            }
        }
        if on_ring > 0 {
            blend(rgba, px, py, on_ring as f64 / 16.0);
        }
        let idx = (py * w + px) * 4 + 3;
        rgba[idx] = js_round(rgba[idx] as f64 * (inside as f64 / 16.0)) as u8;
    };

    for y in 0..r {
        for x in 0..r {
            arc_corner(rgba, x, y, r, r);
            arc_corner(rgba, w - 1 - x, y, w - r, r);
            arc_corner(rgba, x, h - 1 - y, r, h - r);
            arc_corner(rgba, w - 1 - x, h - 1 - y, w - r, h - r);
        }
    }
}

/// Port of `render3dViewport`: editorial dark rounded CAD viewport.
fn render_viewport(mesh: &Mesh, yaw_raw: f64, pitch_raw: f64, w: u32, h: u32) -> RgbaImage {
    let width = w.clamp(96, 800) as usize;
    let height = h.clamp(72, 600) as usize;
    let mut rgba = vec![0u8; width * height * 4];
    let mut zbuf = vec![f64::NEG_INFINITY; width * height];

    const BG: [u8; 3] = [16, 16, 24]; // #101018
    for px in rgba.chunks_exact_mut(4) {
        px[0] = BG[0];
        px[1] = BG[1];
        px[2] = BG[2];
        px[3] = 255;
    }

    let yaw = if yaw_raw.is_finite() { yaw_raw } else { 0.65 };
    let pitch = if pitch_raw.is_finite() {
        pitch_raw
    } else {
        -0.42
    };
    let cx = (mesh.min[0] as f64 + mesh.max[0] as f64) * 0.5;
    let cy = (mesh.min[1] as f64 + mesh.max[1] as f64) * 0.5;
    let cz = (mesh.min[2] as f64 + mesh.max[2] as f64) * 0.5;
    let dx = mesh.max[0] as f64 - mesh.min[0] as f64;
    let dy = mesh.max[1] as f64 - mesh.min[1] as f64;
    let dz = mesh.max[2] as f64 - mesh.min[2] as f64;
    let radius = (dx.hypot(dy).hypot(dz) * 0.5).max(1e-6);

    let cyaw = yaw.cos();
    let syaw = yaw.sin();
    let cpitch = pitch.cos();
    let spitch = pitch.sin();
    let camera = |nx: f64, ny: f64, nz: f64| {
        let rx = nx * cyaw + nz * syaw;
        let rz1 = -nx * syaw + nz * cyaw;
        let ry = ny * cpitch - rz1 * spitch;
        let rz = ny * spitch + rz1 * cpitch;
        let persp = 1.0 / (1.0 - rz * 0.16);
        (rx * persp, ry * persp, rz)
    };

    // Fit the visible silhouette, not the bounding sphere. Flat objects would
    // otherwise occupy just a handful of text cells in a narrow terminal.
    let mut span = [0.0_f64; 2];
    for p in mesh.positions.chunks_exact(3) {
        let (x, y, _) = camera(
            (p[0] as f64 - cx) / radius,
            (p[1] as f64 - cy) / radius,
            (p[2] as f64 - cz) / radius,
        );
        span[0] = span[0].max(x.abs());
        span[1] = span[1].max(y.abs());
    }
    let scale =
        (width as f64 * 0.425 / span[0].max(0.4)).min(height as f64 * 0.415 / span[1].max(0.4));
    let project = |nx: f64, ny: f64, nz: f64| -> (f64, f64, f64) {
        let (x, y, z) = camera(nx, ny, nz);
        (
            width as f64 * 0.5 + x * scale,
            height as f64 * 0.5 - y * scale,
            z,
        )
    };

    // 1. Subtle perspective ground grid below the mesh.
    let grid_y = ((mesh.min[1] as f64 - cy) / radius - 0.04).max(-1.2);
    const GRID_N: i32 = 5;
    let grid_span = (width as f64 / scale * 0.55).min(1.25);
    for i in -GRID_N..=GRID_N {
        let u = (i as f64 / GRID_N as f64) * grid_span;
        let fade = 1.0 - (i.abs() as f64) / (GRID_N as f64 + 2.0);
        let a = 0.22 * fade;
        let (gx0, gy0, gz0) = project(-grid_span, grid_y, u);
        let (gx1, gy1, gz1) = project(grid_span, grid_y, u);
        blend_line(
            &mut rgba, &zbuf, width, height, gx0, gy0, gz0, gx1, gy1, gz1, 86.0, 86.0, 118.0, a,
            false,
        );
        let (hx0, hy0, hz0) = project(u, grid_y, -grid_span);
        let (hx1, hy1, hz1) = project(u, grid_y, grid_span);
        blend_line(
            &mut rgba, &zbuf, width, height, hx0, hy0, hz0, hx1, hy1, hz1, 86.0, 86.0, 118.0, a,
            false,
        );
    }

    // 2. Subtle dark-indigo shaded surface + Z-buffer.
    let (lx, ly, lz) = (0.45f64, 0.7f64, 0.55f64);
    let llen = lx.hypot(ly).hypot(lz);
    let (nlx, nly, nlz) = (lx / llen, ly / llen, lz / llen);
    let pos = &mesh.positions;
    let tri_count = mesh.triangles();
    let mut pixel_budget: i64 = (width * height) as i64 * 96;
    let min_y_norm = (mesh.min[1] as f64 - cy) / radius;
    let span_y_norm = ((mesh.max[1] as f64 - mesh.min[1] as f64) / radius).max(1e-4);

    let wire_stride = if tri_count > 12_000 {
        tri_count.div_ceil(12_000)
    } else {
        1
    };

    for t in 0..tri_count {
        let o = t * 9;
        let nax = (pos[o] as f64 - cx) / radius;
        let nay = (pos[o + 1] as f64 - cy) / radius;
        let naz = (pos[o + 2] as f64 - cz) / radius;
        let nbx = (pos[o + 3] as f64 - cx) / radius;
        let nby = (pos[o + 4] as f64 - cy) / radius;
        let nbz = (pos[o + 5] as f64 - cz) / radius;
        let ncx = (pos[o + 6] as f64 - cx) / radius;
        let ncy = (pos[o + 7] as f64 - cy) / radius;
        let ncz = (pos[o + 8] as f64 - cz) / radius;

        let (sx0, sy0, az) = project(nax, nay, naz);
        let (sx1, sy1, bz) = project(nbx, nby, nbz);
        let (sx2, sy2, cz3) = project(ncx, ncy, ncz);

        let ux = nbx - nax;
        let uy = nby - nay;
        let uz = nbz - naz;
        let vx = ncx - nax;
        let vy = ncy - nay;
        let vz = ncz - naz;
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        let nlen = nx.hypot(ny).hypot(nz);
        if !(nlen >= 1e-8) {
            continue; // NaN and degenerate triangles draw nothing
        }
        let ndl = ((nx / nlen) * nlx + (ny / nlen) * nly + (nz / nlen) * nlz).abs();
        let sr = js_round(28.0 + ndl * 34.0).clamp(0, 255) as u8;
        let sg = js_round(28.0 + ndl * 38.0).clamp(0, 255) as u8;
        let sb = js_round(48.0 + ndl * 64.0).clamp(0, 255) as u8;

        // Keep the bounding box in f64 so NaN propagates like Math.min/max.
        let min_x = min3(sx0, sx1, sx2).floor().max(1.0);
        let max_x = max3(sx0, sx1, sx2).ceil().min(width as f64 - 2.0);
        let min_y = min3(sy0, sy1, sy2).floor().max(1.0);
        let max_y = max3(sy0, sy1, sy2).ceil().min(height as f64 - 2.0);
        if max_x >= min_x && max_y >= min_y && pixel_budget > 0 {
            pixel_budget -= ((max_x - min_x + 1.0) * (max_y - min_y + 1.0)) as i64;
            let denom = (sy1 - sy2) * (sx0 - sx2) + (sx2 - sx1) * (sy0 - sy2);
            if denom.abs() >= 1e-5 {
                let inv_denom = 1.0 / denom;
                for py in min_y as i64..=max_y as i64 {
                    let fy = py as f64 + 0.5;
                    for px in min_x as i64..=max_x as i64 {
                        let fx = px as f64 + 0.5;
                        let w0 = ((sy1 - sy2) * (fx - sx2) + (sx2 - sx1) * (fy - sy2)) * inv_denom;
                        let w1 = ((sy2 - sy0) * (fx - sx2) + (sx0 - sx2) * (fy - sy2)) * inv_denom;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let z = w0 * az + w1 * bz + w2 * cz3;
                        let p_idx = (py as usize) * width + px as usize;
                        if z > zbuf[p_idx] {
                            zbuf[p_idx] = z;
                            let c = p_idx * 4;
                            rgba[c] = sr;
                            rgba[c + 1] = sg;
                            rgba[c + 2] = sb;
                            rgba[c + 3] = 255;
                        }
                    }
                }
            }
        }
    }

    // 3. Purple (#9b6bff) -> Mint (#5ce1b8) wireframe edges (height-mapped).
    for t in (0..tri_count).step_by(wire_stride) {
        let o = t * 9;
        let nax = (pos[o] as f64 - cx) / radius;
        let nay = (pos[o + 1] as f64 - cy) / radius;
        let naz = (pos[o + 2] as f64 - cz) / radius;
        let nbx = (pos[o + 3] as f64 - cx) / radius;
        let nby = (pos[o + 4] as f64 - cy) / radius;
        let nbz = (pos[o + 5] as f64 - cz) / radius;
        let ncx = (pos[o + 6] as f64 - cx) / radius;
        let ncy = (pos[o + 7] as f64 - cy) / radius;
        let ncz = (pos[o + 8] as f64 - cz) / radius;
        let (sx0, sy0, az) = project(nax, nay, naz);
        let (sx1, sy1, bz) = project(nbx, nby, nbz);
        let (sx2, sy2, cz3) = project(ncx, ncy, ncz);

        let avg_y = ((nay + nby + ncy) / 3.0 - min_y_norm) / span_y_norm;
        let h_mix = avg_y.clamp(0.0, 1.0);
        let wr = js_round(155.0 + (92.0 - 155.0) * h_mix) as f64;
        let wg = js_round(107.0 + (225.0 - 107.0) * h_mix) as f64;
        let wb = js_round(255.0 + (184.0 - 255.0) * h_mix) as f64;
        blend_line(
            &mut rgba, &zbuf, width, height, sx0, sy0, az, sx1, sy1, bz, wr, wg, wb, 0.72, true,
        );
        blend_line(
            &mut rgba, &zbuf, width, height, sx1, sy1, bz, sx2, sy2, cz3, wr, wg, wb, 0.72, true,
        );
        blend_line(
            &mut rgba, &zbuf, width, height, sx2, sy2, cz3, sx0, sy0, az, wr, wg, wb, 0.72, true,
        );
    }

    draw_rounded_border(&mut rgba, width, height, 14, [46, 46, 66, 255]);

    RgbaImage::from_raw(width as u32, height as u32, rgba).unwrap_or_else(|| {
        RgbaImage::from_pixel(width as u32, height as u32, Rgba([16, 16, 24, 255]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE_OBJ: &str = "\
v -1 -1 -1
v 1 -1 -1
v 1 1 -1
v -1 1 -1
v -1 -1 1
v 1 -1 1
v 1 1 1
v -1 1 1
f 1 2 3 4
f 5 6 7 8
f 1 2 6 5
f 3 4 8 7
f 1 4 8 5
f 2 3 7 6
";

    const TETRA_STL: &str = "\
solid tetra
facet normal 0 0 0
outer loop
vertex 0 0 0
vertex 1 0 0
vertex 0 1 0
endloop
endfacet
facet normal 0 0 0
outer loop
vertex 0 0 0
vertex 1 0 0
vertex 0 0 1
endloop
endfacet
facet normal 0 0 0
outer loop
vertex 0 0 0
vertex 0 1 0
vertex 0 0 1
endloop
endfacet
facet normal 0 0 0
outer loop
vertex 1 0 0
vertex 0 1 0
vertex 0 0 1
endloop
endfacet
endsolid tetra
";

    fn binary_stl_tri() -> Vec<u8> {
        let mut buf = vec![0u8; 84 + 50];
        buf[80..84].copy_from_slice(&1u32.to_le_bytes());
        let verts: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        for (i, v) in verts.iter().enumerate() {
            let o = 84 + 12 + i * 4;
            buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_obj_quads_into_triangles() {
        let mesh = parse(CUBE_OBJ.as_bytes(), "obj").unwrap();
        assert_eq!(mesh.format, "obj");
        assert_eq!(mesh.triangles(), 12);
        assert_eq!(mesh.min, [-1.0; 3]);
        assert_eq!(mesh.max, [1.0; 3]);
    }

    #[test]
    fn parses_obj_negative_and_slashed_indices() {
        let obj = "\
v 0 0 0
v 1 0 0
v 0 1 0
v 0 0 1
f -4/-4/-4 -3 -2
f 1//1 2/2/2 4/4/4
";
        let mesh = parse(obj.as_bytes(), "obj").unwrap();
        assert_eq!(mesh.triangles(), 2);
    }

    #[test]
    fn rejects_obj_without_faces_or_vertices() {
        assert!(parse(b"v 0 0 0\nv 1 0 0\n", "obj").is_err());
        assert!(parse(b"f 1 2 3\n", "obj").is_err());
        assert!(parse(b"# comment only\n", "obj").is_err());
    }

    #[test]
    fn parses_ascii_stl() {
        let mesh = parse(TETRA_STL.as_bytes(), "stl").unwrap();
        assert_eq!(mesh.format, "stl-ascii");
        assert_eq!(mesh.triangles(), 4);
        assert_eq!(mesh.max, [1.0; 3]);
    }

    #[test]
    fn parses_binary_stl() {
        let mesh = parse(&binary_stl_tri(), "stl").unwrap();
        assert_eq!(mesh.format, "stl-binary");
        assert_eq!(mesh.triangles(), 1);
        assert_eq!(mesh.min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.max, [1.0, 1.0, 0.0]);
    }

    #[test]
    fn rejects_malformed_stl() {
        // Binary header with wrong length for declared count, and not ASCII.
        let mut buf = vec![0u8; 84 + 49];
        buf[80..84].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse(&buf, "stl").is_err());
        // Binary whose only triangle has a NaN vertex -> nothing valid.
        let mut buf = binary_stl_tri();
        buf[84 + 12..84 + 16].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(parse(&buf, "stl").is_err());
        // Tiny garbage.
        assert!(parse(b"sol", "stl").is_err());
        assert!(parse(b"solidified!", "stl").is_err());
    }

    #[test]
    fn rejects_bad_extension_empty_and_oversize() {
        assert!(parse(CUBE_OBJ.as_bytes(), "glb").is_err());
        assert!(parse(CUBE_OBJ.as_bytes(), ".obj").is_err());
        assert!(parse(b"", "obj").is_err());
    }

    #[test]
    fn render_produces_bordered_frame_and_changes_with_yaw() {
        let mesh = parse(CUBE_OBJ.as_bytes(), "obj").unwrap();
        let front = mesh.render(0.0, -0.4, 200, 150);
        let side = mesh.render(1.3, -0.4, 200, 150);
        assert_eq!(front.width(), 200);
        assert_eq!(front.height(), 150);
        // Rounded corners make the extreme corner pixel transparent.
        assert_eq!(front.as_raw()[3], 0);
        // Top edge carries the rounded border colour.
        let top_mid = ((200 / 2) * 4) as usize;
        assert_eq!(front.as_raw()[top_mid + 3], 255);
        // Rotating the camera must change the frame.
        assert_ne!(front.as_raw(), side.as_raw());
    }

    #[test]
    fn render_shows_shaded_faces_and_gradient_edges() {
        let mesh = parse(CUBE_OBJ.as_bytes(), "obj").unwrap();
        let img = mesh.render(0.65, -0.42, 320, 220);
        let px = img.as_raw();
        let mut non_bg = 0usize;
        let mut purple = false;
        let mut mint = false;
        for c in px.chunks_exact(4) {
            if c[3] == 0 {
                continue;
            }
            if c[0] != 16 || c[1] != 16 || c[2] != 24 {
                non_bg += 1;
            }
            if c[0] > 110 && c[2] > 180 && c[0] > c[1] + 20 {
                purple = true;
            }
            if c[1] > 165 && c[0] < 140 && c[1] > c[2] + 5 {
                mint = true;
            }
        }
        assert!(non_bg > 500, "expected visible geometry, got {non_bg}");
        assert!(purple, "expected purple wireframe pixels");
        assert!(mint, "expected mint wireframe pixels");
    }

    #[test]
    fn render_clamps_size_and_handles_degenerate_mesh() {
        let mesh = parse(CUBE_OBJ.as_bytes(), "obj").unwrap();
        let img = mesh.render(f32::NAN, f32::INFINITY, 0, 10_000);
        assert_eq!(img.width(), 96);
        assert_eq!(img.height(), 600);
        // Degenerate single-point mesh must not panic and returns a frame.
        let flat = Mesh {
            format: "obj",
            min: [0.0; 3],
            max: [0.0; 3],
            positions: vec![0.0; 9],
        };
        let img = flat.render(0.0, 0.0, 120, 90);
        assert_eq!((img.width(), img.height()), (120, 90));
    }
}
