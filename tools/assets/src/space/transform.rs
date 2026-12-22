//! Coordinate conversion for already evaluated affine transforms.
use super::Frame;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub(super) type Point = [f64; 3];
type Rows = [Point; 3];

pub(super) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(super) fn unit(v: Point) -> Result<Point> {
    let length = dot(v, v).sqrt();
    ensure!(length.is_finite() && length > 1e-12, "Degenerate direction");
    Ok(v.map(|x| x / length))
}

pub(super) fn mul(rows: Rows, x: Point) -> Point {
    rows.map(|row| dot(row, x))
}

pub(super) fn det([x, y, z]: Rows) -> f64 {
    dot(x, cross(y, z))
}

pub(super) fn transpose(rows: Rows) -> Rows {
    std::array::from_fn(|i| rows.map(|row| row[i]))
}

fn product(a: Rows, b: Rows) -> Rows {
    let t = transpose(b);
    a.map(|row| mul(t, row))
}

pub(super) fn check(p: Point) -> Result<()> {
    ensure!(
        p.iter().all(|v| v.is_finite() && v.abs() <= 1e12),
        "Sample component out of range"
    );
    Ok(())
}

impl Frame {
    pub(super) fn position(&self, p: Point) -> Result<Point> {
        check(p)?;
        let converted = mul(self.basis(), p).map(|v| v * self.scale());
        check(converted)?;
        Ok(converted)
    }

    pub(super) fn restore(&self, p: Point) -> Point {
        mul(transpose(self.basis()), p).map(|v| v / self.scale())
    }

    /// Source and destination of this local transform both use the same payload convention.
    pub(super) fn affine(&self, m: Affine) -> Result<Affine> {
        m.validate()?;
        let b = self.basis();
        Ok(Affine::new(
            product(product(b, m.linear()), transpose(b)),
            self.position(m.offset())?,
        ))
    }
}

/// Four columns, translation last. The homogeneous row [0,0,0,1] is implicit.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Affine([Point; 4]);

impl Affine {
    pub(super) fn new(m: Rows, t: Point) -> Self {
        let [x, y, z] = transpose(m);
        Self([x, y, z, t])
    }

    pub(super) fn linear(self) -> Rows {
        let [x, y, z, _] = self.0;
        transpose([x, y, z])
    }

    pub(super) fn offset(self) -> Point {
        self.0[3]
    }

    fn validate(self) -> Result<()> {
        check(self.offset())?;
        let [a, b, c, _] = self.0;
        let columns = [a, b, c];
        for c in columns {
            ensure!(
                (1e-12..=1e12).contains(&dot(c, c)),
                "Singular or extreme scale"
            );
        }
        let [x, y, z] = [unit(a)?, unit(b)?, unit(c)?];
        ensure!(
            [dot(x, y), dot(y, z), dot(z, x)]
                .iter()
                .all(|s| s.abs() <= 1e-6),
            "Unsupported shear"
        );
        Ok(())
    }

    pub(super) fn apply(self, p: Point) -> Result<Point> {
        let t = self.offset();
        let v = mul(self.linear(), p);
        let result = std::array::from_fn(|i| v[i] + t[i]);
        check(result)?;
        Ok(result)
    }

    pub(super) fn compose(self, child: Self) -> Result<Self> {
        let rows = product(self.linear(), child.linear());
        let mut volume = 1.0;
        for column in transpose(rows) {
            let length = dot(column, column).sqrt();
            ensure!((1e-6..=1e6).contains(&length), "Extreme composed scale");
            volume *= length;
        }
        ensure!(
            det(rows).abs() >= 1e-6 * volume,
            "Ill-conditioned transform"
        );
        Ok(Self::new(rows, self.apply(child.offset())?))
    }

    pub(super) fn normal(self, n: Point) -> Result<Point> {
        let [a, b, c] = self.linear();
        let cofactor = [cross(b, c), cross(c, a), cross(a, b)];
        let determinant = det(self.linear());
        unit(mul(cofactor, n).map(|v| v / determinant))
    }
}
