use taktvale_gpu::Turn;

pub const fn of(turn: Turn) -> [f32; 2] {
    match turn {
        Turn::None => [1., 0.],
        Turn::Quarter => [0., 1.],
        Turn::Half => [-1., 0.],
        Turn::ThreeQuarters => [0., -1.],
    }
}
