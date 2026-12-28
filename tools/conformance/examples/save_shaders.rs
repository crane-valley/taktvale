#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use taktvale_conformance::Shaders;
    let folder = std::env::args_os().nth(1).expect("a folder to write to");
    std::fs::create_dir_all(&folder)?;
    let all = Shaders::compiled(taktvale_shaders::Form::Spirv);
    println!("{} shaders", all.save(folder.as_ref())?);
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
