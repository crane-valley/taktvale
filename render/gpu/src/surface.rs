use crate::Format;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    pub const ALL: [Self; 4] = [Self::None, Self::Quarter, Self::Half, Self::ThreeQuarters];

    pub const fn size(self, [w, h]: [u32; 2]) -> [u32; 2] {
        match self {
            Self::None | Self::Half => [w, h],
            Self::Quarter | Self::ThreeQuarters => [h, w],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SurfaceInfo {
    pub format: Format,
    pub size: [u32; 2],
    pub turn: Turn,
    pub chain: u32,
}

impl SurfaceInfo {
    pub const fn upright(&self) -> [u32; 2] {
        self.turn.size(self.size)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Pace {
    #[default]
    Display,
    Free,
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceDesc<'a> {
    pub formats: &'a [Format],
    pub pace: Pace,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_viewer_sees_a_turned_image_upright() {
        let info = |turn| SurfaceInfo {
            format: Format::Rgba8Unorm,
            size: [1080, 2400],
            turn,
            chain: 0,
        };
        let seen = Turn::ALL.map(|t| info(t).upright());
        let (high, wide) = ([1080, 2400], [2400, 1080]);
        assert_eq!(seen, [high, wide, high, wide])
    }
}
