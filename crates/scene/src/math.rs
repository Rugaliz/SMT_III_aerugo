//! Vectors, quaternions and 4x4 matrices (column vectors, column-major storage).

pub type Vec3 = [f32; 3];
/// x, y, z, w.
pub type Quat = [f32; 4];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(a: Vec3, s: f32) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub fn quat_normalize(q: Quat) -> Quat {
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n <= f32::EPSILON { [0.0, 0.0, 0.0, 1.0] } else { q.map(|v| v / n) }
}

/// `a * b`: rotate by `b`, then by `a`.
pub fn quat_mul(a: Quat, b: Quat) -> Quat {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Rotation of `degrees` about the y axis.
pub fn quat_y(degrees: f32) -> Quat {
    let h = degrees.to_radians() * 0.5;
    [0.0, h.sin(), 0.0, h.cos()]
}

/// A rotation from angles about the axes (degrees). `order` says in which order they apply: 0 x y z, 1 x z y,
/// 2 y z x, 3 y x z, 4 z x y, 5 z y x.
pub fn quat_euler(angles: Vec3, order: u8) -> Quat {
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 2, 0], [1, 0, 2], [2, 0, 1], [2, 1, 0]];
    let mut q = [0.0, 0.0, 0.0, 1.0];
    for axis in ORDERS[usize::from(order).min(5)] {
        let (s, c) = (angles[axis].to_radians() * 0.5).sin_cos();
        let mut r = [0.0, 0.0, 0.0, c];
        r[axis] = s;
        q = quat_mul(r, q);
    }
    q
}

/// The inverse of a unit quaternion.
pub fn quat_conj(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize3(v: Vec3) -> Option<Vec3> {
    let n = v.iter().map(|c| c * c).sum::<f32>().sqrt();
    (n > f32::EPSILON).then(|| v.map(|c| c / n))
}

/// The rotation whose forward (+z) is `forward` and whose up is as near `up` as can be (the engine's look rotation:
/// right = up × forward, then up = forward × right). None when `forward` is nothing or along `up`.
pub fn look_rotation(forward: Vec3, up: Vec3) -> Option<Quat> {
    let f = normalize3(forward)?;
    let r = normalize3(cross3(up, f))?;
    let u = cross3(f, r);
    // Columns r, u, f to a quaternion.
    let (m00, m11, m22) = (r[0], u[1], f[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(u[2] - f[1]) / s, (f[0] - r[2]) / s, (r[1] - u[0]) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (u[0] + r[1]) / s, (f[0] + r[2]) / s, (u[2] - f[1]) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(u[0] + r[1]) / s, 0.25 * s, (f[1] + u[2]) / s, (f[0] - r[2]) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(f[0] + r[2]) / s, (f[1] + u[2]) / s, 0.25 * s, (r[1] - u[0]) / s]
    };
    Some(quat_normalize(q))
}

/// Normalized linear interpolation along the shorter arc.
pub fn quat_nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let s = if dot < 0.0 { -t } else { t };
    let mut q = [0.0; 4];
    for (i, v) in q.iter_mut().enumerate() {
        *v = a[i] * (1.0 - t) + b[i] * s;
    }
    quat_normalize(q)
}

/// A 4x4 matrix; `c[i]` is column i.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub c: [[f32; 4]; 4],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    pub const IDENTITY: Mat4 =
        Mat4 { c: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]] };

    /// Translation, rotation, scale: `T * R * S`.
    pub fn trs(t: Vec3, q: Quat, s: Vec3) -> Self {
        let [x, y, z, w] = q;
        let r = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
            [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
            [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        let col = |i: usize| [r[i][0] * s[i], r[i][1] * s[i], r[i][2] * s[i], 0.0];
        Mat4 { c: [col(0), col(1), col(2), [t[0], t[1], t[2], 1.0]] }
    }

    /// From rows.
    pub fn from_rows(r: [[f32; 4]; 4]) -> Self {
        let mut c = [[0.0; 4]; 4];
        for (i, col) in c.iter_mut().enumerate() {
            for (j, v) in col.iter_mut().enumerate() {
                *v = r[j][i];
            }
        }
        Mat4 { c }
    }

    pub fn mul(&self, o: &Mat4) -> Mat4 {
        let mut c = [[0.0; 4]; 4];
        for (i, col) in c.iter_mut().enumerate() {
            for (j, v) in col.iter_mut().enumerate() {
                *v = (0..4).map(|k| self.c[k][j] * o.c[i][k]).sum();
            }
        }
        Mat4 { c }
    }

    /// Transform a point (w = 1).
    pub fn point(&self, p: Vec3) -> Vec3 {
        [0, 1, 2].map(|j| self.c[0][j] * p[0] + self.c[1][j] * p[1] + self.c[2][j] * p[2] + self.c[3][j])
    }

    /// Transform a direction (w = 0).
    pub fn vector(&self, p: Vec3) -> Vec3 {
        [0, 1, 2].map(|j| self.c[0][j] * p[0] + self.c[1][j] * p[1] + self.c[2][j] * p[2])
    }

    fn minor(&self) -> [[f32; 3]; 3] {
        let m = |r: usize, c: usize| self.c[c][r];
        let co = |r0, c0, r1, c1| m(r0, c0) * m(r1, c1) - m(r0, c1) * m(r1, c0);
        // Cofactors by row and column.
        [
            [co(1, 1, 2, 2), -co(1, 0, 2, 2), co(1, 0, 2, 1)],
            [-co(0, 1, 2, 2), co(0, 0, 2, 2), -co(0, 0, 2, 1)],
            [co(0, 1, 1, 2), -co(0, 0, 1, 2), co(0, 0, 1, 1)],
        ]
    }

    /// Determinant of the upper 3x3.
    pub fn det3(&self) -> f32 {
        let k = self.minor();
        (0..3).map(|i| self.c[i][0] * k[0][i]).sum()
    }

    /// Inverse of an affine matrix (identity for a singular one).
    pub fn affine_inverse(&self) -> Mat4 {
        let det = self.det3();
        if det.abs() < 1e-30 {
            return Mat4::IDENTITY;
        }
        let k = self.minor();
        let mut out = Mat4::IDENTITY;
        for (r, row) in k.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                // The inverse is the transposed cofactor matrix over the determinant.
                out.c[r][c] = v / det;
            }
        }
        let t = [self.c[3][0], self.c[3][1], self.c[3][2]];
        let it = out.vector(t);
        out.c[3] = [-it[0], -it[1], -it[2], 1.0];
        out
    }

    /// View matrix of a camera at `pos` with rotation `rot`: the camera looks along its +z; view space looks
    /// along -z with y up.
    pub fn view(pos: Vec3, rot: Quat) -> Mat4 {
        let inv = Mat4::trs(pos, quat_normalize(rot), [1.0; 3]).affine_inverse();
        let flip = Mat4::trs([0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, -1.0]);
        flip.mul(&inv)
    }

    /// Orthographic projection of a view space looking along -z, to clip space with y up and depth 0..1.
    pub fn orthographic(half_height: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let h = 1.0 / half_height;
        let a = 1.0 / (near - far);
        Mat4::from_rows([
            [h / aspect, 0.0, 0.0, 0.0],
            [0.0, h, 0.0, 0.0],
            [0.0, 0.0, a, near * a],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Perspective projection of a view space looking along -z, to clip space with y up and depth 0..1.
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fov_y * 0.5).tan();
        let a = far / (near - far);
        Mat4::from_rows([
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, a, near * a],
            [0.0, 0.0, -1.0, 0.0],
        ])
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn look_rotations_turn_forward_to_the_way() {
        let near = |a: Quat, b: Quat| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(near(look_rotation([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]).unwrap(), [0.0, 0.0, 0.0, 1.0]));
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!(near(look_rotation([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap(), [0.0, h, 0.0, h]));
        assert!(near(look_rotation([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]).unwrap(), [0.0, 1.0, 0.0, 0.0]));
        assert!(look_rotation([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]).is_none());
    }

    use super::*;

    fn close(a: &[f32], b: &[f32]) {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-4, "{a:?} {b:?}");
        }
    }

    #[test]
    fn inverse_undoes_a_transform() {
        let m = Mat4::trs([1.0, -2.0, 3.0], quat_normalize([0.3, -0.2, 0.5, 0.8]), [2.0, 0.5, -1.5]);
        let i = m.affine_inverse();
        close(&i.point(m.point([0.3, 4.0, -7.0])), &[0.3, 4.0, -7.0]);
        close(&[m.det3()], &[2.0 * 0.5 * -1.5]);
    }

    #[test]
    fn a_camera_looking_along_z_sees_points_ahead_at_negative_view_z() {
        let v = Mat4::view([0.0, 1.0, -5.0], [0.0, 0.0, 0.0, 1.0]);
        close(&v.point([1.0, 1.0, 0.0]), &[1.0, 0.0, -5.0]);
    }

    #[test]
    fn perspective_maps_near_and_far_to_zero_and_one() {
        let p = Mat4::perspective(1.0, 16.0 / 9.0, 0.16, 800.0);
        let depth = |z: f32| (p.c[2][2] * z + p.c[3][2]) / (p.c[2][3] * z);
        close(&[depth(-0.16), depth(-800.0)], &[0.0, 1.0]);
    }

    #[test]
    fn a_half_turn_about_y_flips_x_and_z() {
        let m = Mat4::trs([0.0; 3], quat_y(180.0), [1.0; 3]);
        close(&m.point([1.0, 2.0, 3.0]), &[-1.0, 2.0, -3.0]);
    }
}
