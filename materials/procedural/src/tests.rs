use super::*;

const NOISE: Layer = Layer {
    pattern: Pattern::Noise,
    cells: 4,
    relief: 42,
    tint: 120,
    roughness: -60,
};
const GRAINS: Layer = Layer {
    pattern: Pattern::Grains,
    cells: 13,
    relief: 70,
    tint: 45,
    roughness: -12,
};
const BASE: Recipe<'static> = Recipe {
    seed: 1207,
    dark: [43, 30, 21],
    light: [154, 129, 90],
    height: 110,
    roughness: 180,
    relief_scale: 160,
    layers: &[NOISE, GRAINS],
};

#[test]
fn rejects_invalid_work_before_allocation() {
    for size in [0, 1, 3, 5, 8192, usize::MAX] {
        assert_eq!(BASE.cook(size), Err(Error::Size));
    }
    for layers in [&[][..], &[NOISE; 17][..]] {
        assert_eq!(Recipe { layers, ..BASE }.cook(32), Err(Error::Layers));
    }
    for cells in [0, 17, u16::MAX] {
        let layers = &[Layer { cells, ..NOISE }];
        assert_eq!(Recipe { layers, ..BASE }.cook(32), Err(Error::Frequency));
    }
}

#[test]
fn wraps_both_fields_and_slopes_at_the_tile_boundary() {
    let n = 32;
    for layer in BASE.layers {
        for y in 0..n {
            for x in 0..n {
                let f = |a, b| field::sample(layer, BASE.seed, a, b, n);
                assert_eq!(f(x, y), f(x + n, y));
                assert_eq!(f(x, y), f(x, y + n));
            }
        }
    }
    let map = BASE.cook(n).unwrap();
    let repeated: Vec<_> = (0..4 * n * n)
        .map(|i| map[(i / (2 * n) % n) * n + i % n])
        .collect();
    for y in 0..n {
        for x in 0..n {
            let p = map[y * n + x];
            assert_eq!(
                shade(
                    &repeated,
                    x + n * usize::from(x == 0),
                    y + n * usize::from(y == 0),
                    2 * n,
                    BASE.relief_scale / 2
                ),
                (p.normal, p.occlusion)
            );
        }
    }
}

#[test]
fn flat_and_extreme_inputs_stay_in_range() {
    let layers = &[Layer {
        relief: i16::MIN,
        tint: i16::MAX,
        roughness: i16::MIN,
        ..NOISE
    }; 16];
    let flat = Recipe {
        layers,
        relief_scale: 0,
        seed: u32::MAX,
        ..BASE
    }
    .cook(16)
    .unwrap();
    assert!(
        flat.iter()
            .all(|t| t.normal == [128, 128, 255] && t.occlusion == 255)
    );
    assert!(flat.iter().any(|t| t.height == 0));
    assert!(flat.iter().any(|t| t.height == 255));
}

#[test]
fn seeded_cook_is_repeatable_and_versioned() {
    let map = BASE.cook(64).unwrap();
    assert_eq!(map, BASE.cook(64).unwrap());
    assert_ne!(map, Recipe { seed: 1208, ..BASE }.cook(64).unwrap());
    assert_eq!((REVISION, digest(map)), (1, 1154719839859848213));
}

fn digest(map: Vec<Texel>) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for p in map {
        for byte in p
            .albedo
            .into_iter()
            .chain(p.normal)
            .chain([p.occlusion, p.roughness, p.height])
        {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    hash
}

#[test]
fn structural_fields_wrap_and_have_distinct_directions() {
    let size = 128;
    for pattern in [Pattern::Bark, Pattern::Rock] {
        for cells in [1, 5, 17, 64] {
            let layer = Layer {
                pattern,
                cells,
                ..NOISE
            };
            let f = |x, y| field::sample(&layer, u32::MAX, x, y, size);
            let mut horizontal = 0;
            let mut vertical = 0;
            for y in 0..size {
                for x in 0..size {
                    let v = f(x, y);
                    assert!((-256..=256).contains(&v));
                    assert_eq!(v, f(x + size, y));
                    assert_eq!(v, f(x, y + size));
                    horizontal += (v - f(x + 1, y)).abs();
                    vertical += (v - f(x, y + 1)).abs();
                }
            }
            if cells == 17 {
                match pattern {
                    Pattern::Bark => assert!(horizontal > 3 * vertical),
                    Pattern::Rock => {
                        assert!(horizontal < 2 * vertical && vertical < 2 * horizontal)
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[test]
fn presets_keep_all_channels_repeatable() {
    for (preset, expected) in [
        (
            Recipe::bark as fn(u32) -> Recipe<'static>,
            15147945222939680307,
        ),
        (Recipe::rock, 4535044960755394442),
    ] {
        assert_eq!(preset(7).cook(64), Err(Error::Frequency));
        let tile = preset(7).cook(128).unwrap();
        assert_eq!(tile, preset(7).cook(128).unwrap());
        assert_ne!(tile, preset(8).cook(128).unwrap());
        assert!(tile.iter().any(|t| t.occlusion < 255));
        assert!(tile.iter().any(|t| t.normal != [128, 128, 255]));
        assert!(tile.iter().any(|t| t.roughness != tile[0].roughness));
        assert_eq!(digest(tile), expected);
    }
}
