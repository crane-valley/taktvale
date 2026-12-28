//! Matrices as four rows, in the conventions of the contract: x right, y up,
//! z from 1 at the near plane to 0 at the far plane.

pub type Point = [f32; 3];
pub type Rows = [[f32; 4]; 4];

pub fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn unit(a: Point) -> Point {
    let k = 1. / dot(a, a).sqrt();
    a.map(|v| v * k)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Axes {
    pub at: Point,
    pub right: Point,
    pub up: Point,
    pub ahead: Point,
}

impl Axes {
    fn row(&self, axis: Point, k: f32) -> [f32; 4] {
        [
            axis[0] * k,
            axis[1] * k,
            axis[2] * k,
            -dot(axis, self.at) * k,
        ]
    }
    pub fn perspective(&self, slope: [f32; 2], near: f32, far: f32) -> Rows {
        let mut z = self.row(self.ahead, -near / (far - near));
        z[3] += far * near / (far - near);
        [
            self.row(self.right, 1. / slope[0]),
            self.row(self.up, 1. / slope[1]),
            z,
            self.row(self.ahead, 1.),
        ]
    }
    pub fn parallel(&self, size: f32, depth: f32) -> Rows {
        let mut z = self.row(self.ahead, -1. / depth);
        z[3] += 0.5;
        [
            self.row(self.right, 2. / size),
            self.row(self.up, 2. / size),
            z,
            [0., 0., 0., 1.],
        ]
    }
}

pub fn jittered(rows: &Rows, pixels: [f32; 2], size: [u32; 2]) -> Rows {
    let mut out = *rows;
    for i in 0..4 {
        out[0][i] += rows[3][i] * 2. * pixels[0] / size[0] as f32;
        // Pixels count downward and clip space upward.
        out[1][i] -= rows[3][i] * 2. * pixels[1] / size[1] as f32
    }
    out
}

pub fn clip(rows: &Rows, p: Point) -> [f32; 4] {
    rows.map(|r| dot([r[0], r[1], r[2]], p) + r[3])
}
pub fn project(rows: &Rows, p: Point) -> Point {
    let [x, y, z, w] = clip(rows, p);
    [x / w * 0.5 + 0.5, 0.5 - y / w * 0.5, z / w]
}

#[derive(Clone, Copy, Debug)]
pub struct Frustum([[f32; 4]; 6]);

impl Frustum {
    pub fn of(rows: &Rows) -> Self {
        let [x, y, z, w] = *rows;
        let sum = |a: [f32; 4], k: f32| std::array::from_fn(|i| w[i] + k * a[i]);
        let all: [[f32; 4]; 6] = [
            sum(x, 1.),
            sum(x, -1.),
            sum(y, 1.),
            sum(y, -1.),
            z,
            sum(z, -1.),
        ];
        Self(all.map(|p| {
            let l = dot([p[0], p[1], p[2]], [p[0], p[1], p[2]])
                .sqrt()
                .max(1e-12);
            p.map(|v| v / l)
        }))
    }
    pub fn touches(&self, centre: Point, radius: f32) -> bool {
        self.0
            .iter()
            .all(|p| dot([p[0], p[1], p[2]], centre) + p[3] > -radius)
    }
}

/// The views of the layers of a cube, in the order of the contract. `width`
/// is the tangent of half the angle: a little over 1 gives a filter that
/// crosses the edge something to read.
pub fn cube_face(at: Point, face: usize, width: f32, near: f32, far: f32) -> Rows {
    const AXES: [[Point; 2]; 6] = [
        [[1., 0., 0.], [0., 1., 0.]],
        [[-1., 0., 0.], [0., 1., 0.]],
        [[0., 1., 0.], [0., 0., -1.]],
        [[0., -1., 0.], [0., 0., 1.]],
        [[0., 0., 1.], [0., 1., 0.]],
        [[0., 0., -1.], [0., 1., 0.]],
    ];
    let [ahead, up] = AXES[face];
    // The faces of a cube are seen from inside, in a left-handed frame.
    Axes {
        at,
        right: cross(up, ahead),
        up,
        ahead,
    }
    .perspective([width; 2], near, far)
}
