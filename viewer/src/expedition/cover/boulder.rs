use super::*;
use crate::mesh::Mesh;

pub const MAX: usize = 64 * 1024;
pub const SLATE: &[u8] = include_bytes!("../../../vegetation/slate.obj");
static MODEL: OnceLock<Boulder> = OnceLock::new();
#[derive(Clone)]
pub struct Boulder {
    pub bytes: Vec<u8>,
    data: Vec<u8>,
}
pub fn get() -> Option<&'static Boulder> {
    MODEL.get()
}
pub fn summary() -> Value {
    get().map_or(Value::Null, Boulder::record)
}
pub(crate) fn fallback(v: Boulder) {
    MODEL.get_or_init(|| v);
}
pub fn select(name: &str) -> Result<()> {
    let raw = if name == "slate" {
        SLATE.to_vec()
    } else {
        let mut raw = vec![];
        let f = File::open(name)?;
        ensure!(f.metadata()?.is_file(), "Use a regular OBJ file");
        f.take(MAX as u64 + 1).read_to_end(&mut raw)?;
        raw
    };
    MODEL
        .set(Boulder::read(raw)?)
        .map_err(|_| anyhow::anyhow!("Use --boulder only once"))
}
impl Boulder {
    pub fn read(bytes: Vec<u8>) -> Result<Self> {
        ensure!(bytes.len() <= MAX, "Boulder exceeds 64 KiB");
        let mesh = boulder(&bytes)?;
        Ok(Self {
            bytes,
            data: mesh.data,
        })
    }
    pub fn record(&self) -> Value {
        json!({"triangles":self.data.len()/120,"sha256":capture::digest(&self.bytes)})
    }
    pub fn place(&self, m: &mut Mesh, base: V) {
        let start = m.data.len();
        m.data.extend_from_slice(&self.data);
        for v in m.data[start..].as_chunks_mut::<40>().0 {
            for (bytes, delta) in v.as_chunks_mut::<4>().0.iter_mut().zip(base.array()) {
                let p = f32::from_ne_bytes(*bytes);
                bytes.copy_from_slice(&(p + delta).to_ne_bytes());
            }
        }
    }
}
fn boulder(bytes: &[u8]) -> Result<Mesh> {
    let materials: [(&str, [u8; 3]); 3] = [
        ("default", [117, 110, 96]),
        ("stone", [137, 132, 120]),
        ("bare", [89, 83, 82]),
    ];
    let model = crate::object::parse(
        std::str::from_utf8(bytes).context("Expected a UTF-8 OBJ")?,
        materials.iter().map(|(name, _)| *name),
    )?;
    ensure!(
        model.faces.len() <= 512,
        "Use at most 512 triangles per boulder"
    );
    let mut mesh = Mesh::default();
    for face in model.faces {
        let [a, b, c] = face.map(|i| model.vertices[i as usize].p);
        ensure!(
            (b - a).cross(c - a).length() > 1e-5,
            "Boulder triangle below minimum area"
        );
        for i in face {
            let crate::object::Sample { p, n, material } = model.vertices[i as usize];
            ensure!(
                p.0.abs().max(p.2.abs()) <= 1.6 && (-1.0..=2.5).contains(&p.1),
                "Boulder vertices must fit within +/-1.6 m horizontally and -1..=2.5 m vertically"
            );
            let [r, g, b] = materials[material].1.map(f32::from);
            let k = if materials[material].0 == "bare" {
                crate::mesh::STONE
            } else {
                14.
            };
            mesh.vertex(p, n, V(r, g, b) * (1. / 255.), k);
        }
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slate_keeps_eligible_and_bare_faces_at_both_placements() -> Result<()> {
        let b = Boulder::read(SLATE.to_vec())?;
        let mut mesh = Mesh::default();
        for x in [-12., 12.] {
            b.place(&mut mesh, V(x, 1., -4.));
        }
        let mat = |v: &&[u8; 120]| f32::from_ne_bytes(v[36..40].try_into().unwrap());
        let faces = mesh.data.as_chunks::<120>().0;
        assert_eq!(faces.len(), 78);
        assert_eq!(faces.iter().filter(|f| mat(f) == 0.).count(), 20);
        assert_eq!(faces.iter().filter(|f| mat(f) == 14.).count(), 58);
        let x = |i: usize| f32::from_ne_bytes(faces[i][0..4].try_into().unwrap());
        assert_eq!(x(39) - x(0), 24.);
        Ok(())
    }
    #[test]
    fn reject_excessive_untriangulated_and_unknown_surfaces() {
        let data = "v 0 0 0\nv 0 1 1\nv 1 0 0\n";
        for s in [
            format!("{data}usemtl plants\nf 1 2 3"),
            format!("{data}f 1 2 3 1"),
            format!("{data}v 1 3 0\nf 1 2 4"),
            format!("{data}{}", "f 1 2 3\n".repeat(513)),
        ] {
            assert!(Boulder::read(s.into_bytes()).is_err());
        }
        assert!(Boulder::read(vec![b' '; MAX + 1]).is_err());
    }
}
