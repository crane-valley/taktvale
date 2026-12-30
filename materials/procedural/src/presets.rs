use crate::{Layer, Pattern, Recipe};

const fn layer(pattern: Pattern, cells: u16, relief: i16, tint: i16, roughness: i16) -> Layer {
    Layer {
        pattern,
        cells,
        relief,
        tint,
        roughness,
    }
}

impl Recipe<'static> {
    /// Warm, vertically split bark. Cook at 128 pixels or larger.
    pub fn bark(seed: u32) -> Self {
        Self {
            seed,
            dark: [52, 29, 24],
            light: [172, 115, 71],
            height: 125,
            roughness: 201,
            relief_scale: 32,
            layers: const {
                &[
                    layer(Pattern::Bark, 5, 66, 80, -18),
                    layer(Pattern::Bark, 17, 34, 40, -15),
                    layer(Pattern::Noise, 9, 12, 36, 13),
                    layer(Pattern::Bark, 49, 8, 22, -6),
                    layer(Pattern::Rock, 13, 16, 26, -12),
                    layer(Pattern::Noise, 59, 8, 28, 8),
                ]
            },
        }
    }

    /// Fractured grey rock with fine pitting. Cook at 128 pixels or larger.
    pub fn rock(seed: u32) -> Self {
        Self {
            seed,
            dark: [42, 43, 48],
            light: [163, 157, 142],
            height: 123,
            roughness: 177,
            relief_scale: 40,
            layers: const {
                &[
                    layer(Pattern::Rock, 4, 65, 69, -30),
                    layer(Pattern::Noise, 7, 32, 59, 16),
                    layer(Pattern::Rock, 15, 12, 19, -7),
                    layer(Pattern::Noise, 37, 7, 23, 10),
                    layer(Pattern::Grains, 58, -9, -12, 14),
                    layer(Pattern::Noise, 63, 8, 28, 7),
                ]
            },
        }
    }
}
