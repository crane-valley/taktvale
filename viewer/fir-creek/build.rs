fn main() {
    println!("cargo::rustc-check-cfg=cfg(fir_creek_standalone)");
    println!("cargo::rustc-check-cfg=cfg(alder_standalone)");
    println!("cargo::rustc-check-cfg=cfg(feature, values(\"dx12-reference\", \"studio-ui\"))");
    println!("cargo::rustc-cfg=fir_creek_standalone");
}
