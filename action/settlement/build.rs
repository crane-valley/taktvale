fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "host")]
    taktvale_host::rules::write("action/settlement", &["action/replay/src"])
        .expect("digest the settlement rules");
}
