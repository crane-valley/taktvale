use crate::{math::*, mesh::Mesh};

pub(crate) fn spray(m: &mut Mesh, at: V, head: V, side: V, dark: V, light: V, kind: f32) {
    let n = (head.cross(side) + Y * (head.length() * side.length() * 0.9)).unit();
    let b = at + head * 0.52;
    m.vertex(at, n, dark, kind);
    m.vertex(b - side, n, dark.blend(light, 0.58), kind);
    m.vertex(b + side, n, dark.blend(light, 0.79), kind);
    m.vertex(b + side, n, dark.blend(light, 0.79), kind);
    m.vertex(b - side, n, dark.blend(light, 0.58), kind);
    m.vertex(at + head, n, light, kind);
}
