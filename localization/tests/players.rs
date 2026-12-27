//! Check both real catalog combinations even on hosts without a graphics device.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use taktvale_localization::compile;

macro_rules! table {
    ($path:literal) => {
        ($path, include_str!(concat!("../../", $path)))
    };
}

#[test]
fn the_two_games_can_define_their_own_terms_without_sharing_game_data() {
    let common = table!("viewer/src/player_services/common.tsv");
    let expedition = compile(&[
        common,
        table!("viewer/bellback/src/hud/strings.tsv"),
        table!("viewer/bellback/src/hud/story.tsv"),
    ])
    .unwrap();
    let settlement = compile(&[common, table!("viewer/src/expedition/camp/strings.tsv")]).unwrap();
    assert!(!settlement.contains("Self::Guardian {"));
    assert!(!expedition.contains("Self::Harvest {"));

    let program = format!("pub mod road {{ {expedition} }}\npub mod camp {{ {settlement} }}\n")
        + r#"
fn main() {
    use road::Message as R;
    use camp::Message as C;
    assert_eq!(R::LANGUAGES, C::LANGUAGES);
    for tag in R::LANGUAGES {
        let wood = C::Timber.render(tag);
        let offer = C::GivePlayer { item: &C::Timber, player: "{7}" }.render(tag);
        assert!(offer.contains(&*wood) && offer.contains("{7}"));
        assert_eq!(wood, R::Timber.render(tag));
        assert!(R::Guardian { hp: "123" }.render(tag).contains("123"));
    }
    let give = C::GivePlayer { item: &C::Timber, player: "7" };
    assert_eq!(give.render("unknown"), "Give Timber to P7");
    assert_eq!(give.render("JA"), "P7 に木材を渡す");
}
"#;
    run(&program);
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(source: &str) {
    let parent = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(parent).unwrap();
    let dir = parent.join(format!("catalog-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let _scratch = Scratch(dir.clone());
    fs::write(dir.join("example.rs"), source).unwrap();
    let exe = dir.join(format!("catalog{}", env::consts::EXE_SUFFIX));
    let build = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .current_dir(&dir)
        .args(["--edition=2024", "-Dwarnings", "example.rs", "-o"])
        .arg(&exe)
        .status()
        .unwrap();
    assert!(build.success());
    assert!(Command::new(exe).status().unwrap().success());
}
