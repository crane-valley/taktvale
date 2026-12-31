fn main() {
    taktvale_localization::build(&[
        "../player/src/words.tsv",
        "src/client/camp/strings.tsv",
        "src/client/camp/dialogue.tsv",
    ]);
    println!("cargo:rerun-if-changed=build.rs");
    let target = |name: &str| std::env::var(format!("CARGO_CFG_TARGET_{name}"));
    if target("OS").as_deref() == Ok("windows") && target("ARCH").as_deref() == Ok("x86_64") {
        println!("cargo:rustc-cfg=alder_display")
    }
}
