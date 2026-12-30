flags!(Stages: u8 {
    VERTEX = 1,
    FRAGMENT = 1 << 1,
    COMPUTE = 1 << 2,
});

impl Stages {
    pub const GRAPHICS: Self = Self::VERTEX.with(Self::FRAGMENT);
}

flags!(Access: u32 {
    SAMPLED_VERTEX = 1,
    SAMPLED_FRAGMENT = 1 << 1,
    SAMPLED_COMPUTE = 1 << 2,
    PIXEL_INPUT = 1 << 3,
    STORAGE_VERTEX = 1 << 4,
    STORAGE_FRAGMENT = 1 << 5,
    STORAGE_COMPUTE = 1 << 6,
    CONSTANT = 1 << 7,
    VERTEX = 1 << 8,
    INDEX = 1 << 9,
    INDIRECT = 1 << 10,
    COPY_SOURCE = 1 << 11,
    DEPTH_READ = 1 << 12,
    COLOR = 1 << 13,
    RESOLVE = 1 << 14,
    DEPTH_WRITE = 1 << 15,
    COPY_TARGET = 1 << 16,
    STORAGE_WRITE = 1 << 17,
    /// For calls outside of the contract, see `Native`. They find a resource in
    /// the general state of its API and leave it there.
    EXTERNAL = 1 << 18,
});

impl Access {
    pub const WRITES: Self = Self::COLOR
        .with(Self::RESOLVE)
        .with(Self::DEPTH_WRITE)
        .with(Self::COPY_TARGET)
        .with(Self::STORAGE_WRITE)
        .with(Self::EXTERNAL);

    const fn of(stages: Stages, all: [Self; 3]) -> Self {
        let mut access = Self::NONE;
        if stages.contains(Stages::VERTEX) {
            access = access.with(all[0])
        }
        if stages.contains(Stages::FRAGMENT) {
            access = access.with(all[1])
        }
        if stages.contains(Stages::COMPUTE) {
            access = access.with(all[2])
        }
        access
    }
    pub const fn sampled(stages: Stages) -> Self {
        Self::of(
            stages,
            [
                Self::SAMPLED_VERTEX,
                Self::SAMPLED_FRAGMENT,
                Self::SAMPLED_COMPUTE,
            ],
        )
    }
    pub const fn storage(stages: Stages) -> Self {
        Self::of(
            stages,
            [
                Self::STORAGE_VERTEX,
                Self::STORAGE_FRAGMENT,
                Self::STORAGE_COMPUTE,
            ],
        )
    }
    pub const fn writes(self) -> bool {
        self.intersects(Self::WRITES)
    }
    pub const ATTACHED: Self = Self::PIXEL_INPUT.with(Self::DEPTH_READ);

    /// Reads of one resource combine. A write stands alone, and so does the
    /// source of a texture copy, which has its own layout on some APIs. An
    /// attachment that is only read combines with nothing but reads of the
    /// fragment stage: some APIs store it again when the pass ends, and only
    /// the fragments of the next pass wait for that without a barrier.
    pub const fn is_valid(self, texture: bool) -> bool {
        let alone = self.writes() || texture && self.contains(Self::COPY_SOURCE);
        let beside = Self::ATTACHED.with(Self::SAMPLED_FRAGMENT);
        (!alone || self.bits().is_power_of_two())
            && (!self.intersects(Self::ATTACHED) || beside.contains(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_never_combines() {
        assert!((Access::SAMPLED_FRAGMENT | Access::PIXEL_INPUT).is_valid(true));
        assert!(Access::COLOR.is_valid(true));
        assert!(!(Access::COLOR | Access::SAMPLED_FRAGMENT).is_valid(true));
        assert!(!(Access::STORAGE_WRITE | Access::VERTEX).is_valid(false));
        assert!(!(Access::EXTERNAL | Access::SAMPLED_COMPUTE).is_valid(true));
        let tested = Access::DEPTH_READ | Access::PIXEL_INPUT;
        assert!((tested | Access::SAMPLED_FRAGMENT).is_valid(true));
        assert!(!(tested | Access::SAMPLED_COMPUTE).is_valid(true));
        let copied = Access::COPY_SOURCE | Access::SAMPLED_FRAGMENT;
        assert!(copied.is_valid(false) && !copied.is_valid(true));
    }
}
