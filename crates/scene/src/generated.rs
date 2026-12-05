//! Textures the game generates at start: the toon ramps and the distortion noise.

/// Ken Perlin's permutation.
const PERMUTATION: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69, 142, 8, 99,
    37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32,
    57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175, 74, 165, 71, 134, 139, 48, 27,
    166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230, 220, 105, 92, 41, 55, 46, 245, 40, 244,
    102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76, 132, 187, 208, 89, 18, 169, 200, 196, 135, 130,
    116, 188, 159, 86, 164, 100, 109, 198, 173, 186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147,
    118, 126, 255, 82, 85, 212, 207, 206, 59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119,
    248, 152, 2, 44, 154, 163, 70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110,
    79, 113, 224, 232, 178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179,
    162, 241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204, 176,
    115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141, 128, 195, 78,
    66, 215, 61, 156, 180,
];

fn perm(i: usize) -> usize {
    usize::from(PERMUTATION[i & 255])
}

/// Improved Perlin noise in two dimensions, scaled to about 0..1.
pub fn perlin(x: f32, y: f32) -> f32 {
    let grad = |hash: usize, x: f32, y: f32| {
        let h = hash & 15;
        let u = if h < 8 { x } else { y };
        let v = if h < 4 {
            y
        } else if h == 12 || h == 14 {
            x
        } else {
            0.0
        };
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let lerp = |t: f32, a: f32, b: f32| a + t * (b - a);
    let (x, y) = (x.abs(), y.abs());
    let (ix, iy) = (x.floor() as usize, y.floor() as usize);
    let (x, y) = (x - x.floor(), y - y.floor());
    let (u, v) = (fade(x), fade(y));
    let corner = |dx: usize, dy: usize| perm(perm(perm(ix + dx) + iy + dy));
    let n = lerp(
        v,
        lerp(u, grad(corner(0, 0), x, y), grad(corner(1, 0), x - 1.0, y)),
        lerp(u, grad(corner(0, 1), x, y - 1.0), grad(corner(1, 1), x - 1.0, y - 1.0)),
    );
    (n + 0.69) / 1.483
}

/// Four octaves.
fn fractal(u: f32, v: f32, size: f32) -> f32 {
    [(2.0, 0.5), (4.0, 0.25), (8.0, 0.125), (16.0, 0.0625)]
        .iter()
        .map(|&(f, k)| perlin(size * u * f, size * v * f) * k)
        .sum()
}

/// Width of the ripple's wave texture (one row).
pub const RIPPLE_WAVE_WIDTH: usize = 2048;
/// The wave across a ripple, as (time, value) keys with flat tangents.
const RIPPLE_WAVE: [(f32, f32); 7] =
    [(0.0, 0.2), (0.05, 0.6), (0.1, 1.0), (0.15, 0.6), (0.18, 0.2), (0.2, 0.01), (0.99, 0.0)];

/// The wave at `t`: between keys a cubic with flat ends, held before the first and after the last.
fn ripple_wave_at(t: f32) -> f32 {
    let k = &RIPPLE_WAVE;
    if t <= k[0].0 {
        return k[0].1;
    }
    for w in k.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t <= t1 {
            let s = (t - t0) / (t1 - t0);
            let h = s * s * (3.0 - 2.0 * s);
            return v0 + (v1 - v0) * h;
        }
    }
    k[k.len() - 1].1
}

/// The ripple's wave texture (RGBA, one row): the wave in every channel.
pub fn ripple_wave_texture() -> Vec<u8> {
    (0..RIPPLE_WAVE_WIDTH)
        .flat_map(|x| [byte(ripple_wave_at(x as f32 / RIPPLE_WAVE_WIDTH as f32)); 4])
        .collect()
}

/// Side of the distortion texture.
pub const DISTORTION_SIZE: usize = 512;
/// Scale of its offsets' noise.
const OFFSET_NOISE: f32 = 1.3;
/// Scales of its two haze channels.
const HAZE_BLUE: f32 = 7.0;
const HAZE_ALPHA: f32 = 10.0;

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The distortion texture (RGBA): offsets in red and green, haze in blue and alpha.
pub fn distortion_texture() -> Vec<u8> {
    const N: usize = DISTORTION_SIZE;
    let uv = |i: usize| (1.0 / N as f32) * i as f32;
    let offset = |x: usize, y: usize| {
        [fractal(uv(x), uv(y), OFFSET_NOISE), fractal(uv(x) + 2.0, uv(y) + 2.0, OFFSET_NOISE)]
    };
    // A quadrant, mirrored to the others, so that the texture tiles.
    let mut mirrored = vec![[0.0f32; 2]; N * N];
    for y in 0..N / 2 {
        for x in 0..N / 2 {
            let c = offset(x, y);
            for (mx, my) in [(x, y), (N - 1 - x, y), (x, N - 1 - y), (N - 1 - x, N - 1 - y)] {
                mirrored[my * N + mx] = c;
            }
        }
    }
    let mut out = Vec::with_capacity(N * N * 4);
    let half = (N / 2) as f32;
    for y in 0..N {
        for x in 0..N {
            // Plain noise in the middle, the mirrored one towards the edges.
            let (dx, dy) = (x as f32 - half, y as f32 - half);
            let t = 1.0 - (dx * dx + dy * dy).sqrt().min(half) / half;
            let (m, n) = (mirrored[y * N + x], offset(x, y));
            out.push(byte(m[0] * (1.0 - t) + n[0] * t));
            out.push(byte(m[1] * (1.0 - t) + n[1] * t));
            out.push(byte(perlin(uv(x) * HAZE_BLUE, uv(y) * HAZE_BLUE)));
            out.push(byte(perlin(uv(x) * HAZE_ALPHA, uv(y) * HAZE_ALPHA)));
        }
    }
    out
}

/// Side of the toon ramp texture, and rows per ramp.
pub const TOON_SIZE: usize = 256;
const ROWS_PER_RAMP: usize = 8;

/// The toon ramps: pieces (first column, value there, value at the piece's last column), linear in between.
#[rustfmt::skip]
const TOON_RAMPS: [&[(usize, f32, f32)]; TOON_SIZE / ROWS_PER_RAMP] = [
    &[(0, 1.0, 1.0), (103, 0.984792, 0.650208), (126, 0.624, 0.253869)],
    &[(0, 1.0, 0.0)],
    &[(0, 1.0, 1.0), (8, 0.987719, 0.324561), (63, 0.3, 0.003922), (215, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (100, 0.990323, 0.119355), (191, 0.1, 0.1)],
    &[(0, 1.0, 1.0), (132, 0.990323, 0.119355), (223, 0.1, 0.1)],
    &[(0, 1.0, 1.0), (90, 0.988889, 0.922222), (97, 0.9, 0.245161), (127, 0.2, 0.104878), (167, 0.1, 0.1)],
    &[(0, 1.0, 1.0), (95, 0.987, 0.896), (103, 0.87, 0.308936), (149, 0.284, 0.159926), (175, 0.15, 0.15)],
    &[(0, 1.0, 1.0), (95, 0.990625, 0.86875), (109, 0.85, 0.31161), (149, 0.284, 0.206222), (175, 0.2, 0.2)],
    &[(0, 1.0, 1.0), (103, 0.9875, 0.875), (113, 0.85, 0.31161), (153, 0.284, 0.159926), (179, 0.15, 0.15)],
    &[(0, 1.0, 1.0), (103, 0.9875, 0.875), (113, 0.85, 0.31161), (153, 0.284, 0.11363), (179, 0.1, 0.1)],
    &[(0, 1.0, 1.0), (105, 0.997222, 0.955556), (121, 0.95, 0.32), (157, 0.284, 0.067333), (183, 0.05, 0.05)],
    &[(0, 1.0, 1.0), (103, 0.990625, 0.86875), (117, 0.85, 0.31161), (157, 0.284, 0.021037), (183, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (104, 0.990625, 0.86875), (118, 0.85, 0.319375), (149, 0.284, 0.021037), (175, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (105, 0.990625, 0.86875), (119, 0.85, 0.333217), (141, 0.284, 0.021037), (167, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (106, 0.990625, 0.86875), (120, 0.85, 0.364857), (133, 0.284, 0.021037), (159, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (106, 0.947368, 0.105263), (123, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (72, 0.966667, 0.266667), (94, 0.2, 0.2)],
    &[(0, 1.0, 1.0), (106, 0.947368, 0.105263), (123, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (106, 0.947368, 0.105263), (123, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (106, 0.947368, 0.105263), (123, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (106, 0.947368, 0.105263), (123, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (64, 0.978571, 0.892857), (69, 0.85, 0.273529), (119, 0.25, 0.203226), (149, 0.2, 0.2)],
    &[(0, 1.0, 1.0), (80, 0.992857, 0.864286), (99, 0.85, 0.296154), (124, 0.25, 0.203846), (149, 0.2, 0.2)],
    &[(0, 1.0, 1.0), (80, 0.992857, 0.864286), (99, 0.85, 0.065385), (124, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (8, 0.983333, 0.883333), (15, 0.85, 0.347826), (37, 0.3, 0.006593), (127, 0.0, 0.0)],
    &[(0, 1.0, 1.0), (1, 1.0, 0.87), (15, 0.85, 0.211304), (129, 0.2, 0.102817), (199, 0.1, 0.1)],
    &[(0, 0.0, 0.0)],
    &[(0, 0.0, 0.5), (191, 0.508333, 1.0), (251, 1.0, 1.0)],
    &[(0, 0.0, 0.0)],
    &[(0, 0.0, 0.0)],
    &[(0, 1.0, 0.0), (129, 0.0, 0.0)],
    &[(0, 1.0, 0.0), (81, 0.0, 0.0)],
];

/// The toon ramp texture (RGBA, grey), first ramp in the first rows.
pub fn toon_texture() -> Vec<u8> {
    let mut out = Vec::with_capacity(TOON_SIZE * TOON_SIZE * 4);
    for ramp in TOON_RAMPS {
        let mut row = [0u8; TOON_SIZE];
        for (i, &(first, from, to)) in ramp.iter().enumerate() {
            let end = ramp.get(i + 1).map_or(TOON_SIZE, |n| n.0);
            let last = end - 1;
            for (x, v) in row.iter_mut().enumerate().take(end).skip(first) {
                let t = if last > first { (x - first) as f32 / (last - first) as f32 } else { 0.0 };
                *v = byte(from + (to - from) * t);
            }
        }
        for _ in 0..ROWS_PER_RAMP {
            out.extend(row.iter().flat_map(|&v| [v, v, v, 255]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_zero_at_lattice_points() {
        assert!((perlin(3.0, 7.0) - 0.69 / 1.483).abs() < 1e-6);
    }

    #[test]
    fn noise_matches_known_values() {
        for (x, y, n) in [(13.404_285, 12.095_555, -0.255_174_5), (18.252_857, 18.794_445, 0.122_739_82)] {
            assert!((perlin(x, y) - (n + 0.69) / 1.483).abs() < 1e-5);
        }
    }

    #[test]
    fn textures_have_their_sizes() {
        assert_eq!(distortion_texture().len(), 512 * 512 * 4);
        let w = ripple_wave_texture();
        assert_eq!(w.len(), RIPPLE_WAVE_WIDTH * 4);
        assert_eq!((w[0], w[(RIPPLE_WAVE_WIDTH / 10) * 4], w[(RIPPLE_WAVE_WIDTH - 1) * 4]), (51, 255, 0));
        let t = toon_texture();
        assert_eq!(t.len(), 256 * 256 * 4);
        // The fifth ramp is fully lit on its left and 0.1 on its right.
        let row = 4 * 8 * 256 * 4;
        assert_eq!((t[row], t[row + 255 * 4]), (255, 26));
    }
}
