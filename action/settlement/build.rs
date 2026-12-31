fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "host")]
    {
        println!("cargo:rerun-if-changed=src/frames.json");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let frames = taktvale_host::schema::generate(include_str!("src/frames.json"))
            .expect("validate the fixed wire schema");
        std::fs::write(out.join("frames.rs"), frames).expect("write wire codecs");
    }
}
