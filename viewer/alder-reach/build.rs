fn main() {
    taktvale_localization::build(&[
        "../src/player_services/common.tsv",
        "../src/expedition/camp/strings.tsv",
        "../src/expedition/camp/dialogue.tsv",
    ]);
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-cfg=alder_standalone");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rustc-cfg=alder_display");
    }
}
