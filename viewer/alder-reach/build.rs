fn main() {
    taktvale_localization::build(&[
        "src/player_services/common.tsv",
        "src/client/camp/strings.tsv",
        "src/client/camp/dialogue.tsv",
    ]);
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rustc-cfg=alder_display");
    }
}
