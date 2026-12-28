fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "cooked-materials")]
    cook();
}

#[cfg(feature = "cooked-materials")]
fn cook() {
    use std::{env, fs, path::PathBuf};
    use taktvale_procedural::Recipe;

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    const SIZE: usize = 256;
    for (file, recipe, width, height) in [
        ("bark.rgb", Recipe::bark(4217), 10, 8),
        ("rock.rgb", Recipe::rock(9923), 16, 16),
    ] {
        let tile = recipe.cook(SIZE).expect("valid material recipe");
        // Stage meshes only carry colours. Sample the centre of each
        // swatch and leave the full maps on the cook side.
        let mut colours = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                let centre = |i, n| (2 * i + 1) * SIZE / (2 * n);
                let p = tile[centre(y, height) * SIZE + centre(x, width)];
                colours.extend(p.albedo);
            }
        }
        fs::write(out.join(file), colours).unwrap();
    }
}
