fn main() {
    taktvale_localization::build(&["../player/src/words.tsv", "src/strings.tsv"]);
    println!("cargo:rerun-if-changed=build.rs")
}
