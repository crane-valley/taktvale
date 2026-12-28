fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1., 0.);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base
    }
    r
}

#[derive(Clone, Debug)]
pub struct Temporal {
    frame: u32,
    count: u32,
    cut: bool,
}

impl Temporal {
    pub fn new(count: u32) -> Self {
        Self {
            frame: 0,
            count,
            cut: true,
        }
    }
    pub fn cut(&mut self) {
        self.cut = true
    }
    pub fn is_cut(&self) -> bool {
        self.cut
    }
    pub fn frame(&self) -> u32 {
        self.frame
    }
    /// Pixels right and down from the middle, at most half of one.
    pub fn jitter(&self) -> [f32; 2] {
        let i = (self.frame + 1) % self.count + 1;
        [halton(i, 2) - 0.5, 0.5 - halton(i, 3)]
    }
    pub fn done(&mut self) {
        self.frame += 1;
        self.cut = false
    }
}
