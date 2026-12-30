/// What a shader and its program agree on. The shader build compares it with
/// the compiled shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Field {
    pub name: &'static str,
    pub offset: u32,
    pub bytes: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layout {
    pub fields: &'static [Field],
    pub bytes: u32,
}

pub const fn fields<const N: usize>(rows: [(&'static str, usize); N]) -> [Field; N] {
    let blank = Field {
        name: "",
        offset: 0,
        bytes: 0,
    };
    let (mut out, mut i, mut at) = ([blank; N], 0, 0);
    while i < N {
        let bytes = rows[i].1 as u32 * 16;
        out[i] = Field {
            name: rows[i].0,
            offset: at,
            bytes,
        };
        at += bytes;
        i += 1
    }
    out
}

pub trait Member {
    const ROWS: usize;
    fn put(&self, to: &mut [[f32; 4]]);
}
impl Member for [f32; 4] {
    const ROWS: usize = 1;
    fn put(&self, to: &mut [[f32; 4]]) {
        to[0] = *self
    }
}
impl<const N: usize> Member for [[f32; 4]; N] {
    const ROWS: usize = N;
    fn put(&self, to: &mut [[f32; 4]]) {
        to.copy_from_slice(self)
    }
}

/// A structure of rows of four floats, which has the same layout in every
/// shading language.
#[macro_export]
macro_rules! rows {
    ($($vis:vis struct $name:ident { $($field:ident: $kind:ty,)* })*) => {$(
        #[derive(Clone, Copy, PartialEq, Debug)]
        $vis struct $name { $(pub $field: $kind,)* }

        impl $name {
            pub const ROWS: usize = 0 $(+ <$kind as $crate::layout::Member>::ROWS)*;
            pub const LAYOUT: $crate::layout::Layout = {
                const FIELDS: &[$crate::layout::Field] = &$crate::layout::fields([
                    $((stringify!($field), <$kind as $crate::layout::Member>::ROWS)),*
                ]);
                $crate::layout::Layout { fields: FIELDS, bytes: Self::ROWS as u32 * 16 }
            };
            pub fn rows(&self) -> [[f32; 4]; Self::ROWS] {
                let mut out = [[0.; 4]; Self::ROWS];
                let mut rest = &mut out[..];
                $(
                    let n = <$kind as $crate::layout::Member>::ROWS;
                    let (head, tail) = rest.split_at_mut(n);
                    $crate::layout::Member::put(&self.$field, head);
                    rest = tail;
                )*
                let _ = rest;
                out
            }
        }
    )*};
}
