use super::highlands::Highlands;
use crate::{math::V, mesh::Mesh, stream::Grade};
pub(crate) fn mountains(m: &mut Mesh, focus: V) {
    let range = Highlands::new(focus);
    for patch in range.patches() {
        m.patch(1.24, |m, grade| {
            let depth = match grade {
                Grade::Middle => 1,
                Grade::Native if !crate::lighting::get().lean => 1,
                Grade::Fine => 3,
                _ => 0,
            };
            range.emit(m, patch, depth, 9.);
        });
    }
}
