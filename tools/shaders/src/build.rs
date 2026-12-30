use crate::{Compiler, Expected, Form, Interface, Source, dxc::Result};
use std::{
    collections::{BTreeSet, HashMap},
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

const DXC: &str = "TAKTVALE_SHADERS_DXC";

#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    /// The program asks for the code with it. It becomes a file name.
    pub name: &'a str,
    pub source: Source<'a>,
    pub expected: Expected<'a>,
    /// For a fragment shader, the job of the vertex shader before it.
    pub after: Option<&'a str>,
}

fn installed() -> Option<PathBuf> {
    let kits = Path::new(&env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
    let version = |dxc: &PathBuf| -> Option<Vec<u32>> {
        let folder = dxc.parent()?.parent()?.file_name()?.to_str()?;
        folder.split('.').map(|n| n.parse().ok()).collect()
    };
    let all = fs::read_dir(kits).ok()?.flatten();
    all.map(|kit| kit.path().join("x64/dxc.exe"))
        .filter(|dxc| dxc.exists())
        .max_by_key(version)
}

/// The compiler that `TAKTVALE_SHADERS_DXC` names, or else the one of the newest
/// Windows SDK, which writes no SPIR-V.
pub fn find() -> Result<Compiler> {
    let named = env::var_os(DXC).map(PathBuf::from);
    let dxc = named.or_else(installed);
    Compiler::beside(&dxc.ok_or(format!("no Windows SDK has a dxc.exe, set {DXC}"))?)
}

/// For a build script. Compiles the jobs, compares each with what the program
/// expects and writes `shaders.rs` to `OUT_DIR`. For each form it has a function,
/// `dxil` or `spirv`, that gives the code for a name.
pub fn build(jobs: &[Job], forms: &[Form]) -> Result<()> {
    println!("cargo:rerun-if-env-changed={DXC}");
    let parents = jobs.iter().filter_map(|j| j.source.file.parent());
    let folders = jobs.iter().flat_map(|j| j.source.folders).copied();
    for folder in parents.chain(folders).collect::<BTreeSet<_>>() {
        println!(
            "cargo:rerun-if-changed={}",
            Path::new(".").join(folder).display()
        )
    }
    let compiler = find()?;
    for file in compiler.files() {
        println!("cargo:rerun-if-changed={}", file.display())
    }
    let out = env::var("OUT_DIR").map_err(|_| "only a build script has an OUT_DIR")?;
    write(&compiler, jobs, forms, Path::new(&out))
}

fn write(compiler: &Compiler, jobs: &[Job], forms: &[Form], out: &Path) -> Result<()> {
    let mut code = String::new();
    let mut wrong = vec![];
    for (i, job) in jobs.iter().enumerate() {
        let before = |name| jobs[..i].iter().any(|j| j.name == name);
        if before(job.name) {
            wrong.push(format!("{} is the name of two jobs", job.name))
        }
        if let Some(name) = job.after.filter(|name| !before(name)) {
            wrong.push(format!("{}: {name} is no job before it", job.name))
        }
    }
    for &form in forms {
        let kind = match form {
            Form::Dxil => "dxil",
            Form::Spirv => "spirv",
        };
        let mut known: HashMap<&str, Interface> = HashMap::new();
        let mut arms = String::new();
        for job in jobs {
            let shader = match compiler.compile(&job.source, form) {
                Ok(shader) => shader,
                Err(why) => {
                    wrong.push(format!("{} as {kind}: {why}", job.name));
                    continue;
                }
            };
            let mut differ = shader.interface.compare(&job.expected);
            if let Some(before) = job.after.and_then(|name| known.get(name)) {
                differ.extend(before.feeds(&shader.interface))
            }
            wrong.extend(
                differ
                    .iter()
                    .map(|d| format!("{} as {kind}: {d}", job.name)),
            );
            known.insert(job.name, shader.interface);
            let name = format!("{}.{kind}", job.name);
            let file = out.join(&name);
            fs::write(&file, shader.code).map_err(|e| format!("{}: {e}", file.display()))?;
            let _ = writeln!(arms, "{:?} => include_bytes!({name:?}),", job.name);
        }
        let _ = writeln!(
            code,
            "pub fn {kind}(name: &str) -> &'static [u8] {{\n\
             match name {{\n{arms}_ => panic!(\"no shader {{name}}\"),\n}}\n}}"
        );
    }
    if !wrong.is_empty() {
        return Err(wrong.join("\n"));
    }
    let file = out.join("shaders.rs");
    fs::write(&file, code).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_gpu::{ShaderFeatures, Stages};

    fn job<'a>(name: &'a str, stage: Stages, file: &'a Path) -> Job<'a> {
        Job {
            name,
            source: Source {
                file,
                entry: name,
                stage,
                needs: ShaderFeatures::NONE,
                defines: &[],
                folders: &[],
            },
            expected: Expected {
                stage,
                slots: &[],
                data: None,
                attributes: &[],
                targets: u32::from(stage == Stages::FRAGMENT),
                group_size: None,
            },
            after: None,
        }
    }

    #[test]
    fn every_disagreement_is_named_and_leaves_no_code() {
        let out = env::temp_dir().join(format!("taktvale-shaders-{}", std::process::id()));
        fs::create_dir_all(&out).unwrap();
        let file = out.join("two.hlsl");
        let source = "float4 vertex() : SV_Position { return 0; }\n\
                      float4 fragment() : SV_Target { return 1; }";
        fs::write(&file, source).unwrap();
        let compiler = find().unwrap();
        let vertex = job("vertex", Stages::VERTEX, &file);
        let fragment = Job {
            after: Some("vertex"),
            ..job("fragment", Stages::FRAGMENT, &file)
        };
        let table = out.join("shaders.rs");
        write(&compiler, &[vertex, fragment], &[Form::Dxil], &out).unwrap();
        let code = fs::read_to_string(&table).unwrap();
        assert!(code.contains("pub fn dxil") && code.contains("\"fragment\" => include_bytes!"));
        assert!(!fs::read(out.join("vertex.dxil")).unwrap().is_empty());

        fs::remove_file(&table).unwrap();
        let mut two = fragment;
        two.expected.targets = 2;
        let missing = job("missing", Stages::VERTEX, &file);
        let jobs = [two, missing, missing];
        let why = write(&compiler, &jobs, &[Form::Dxil], &out).unwrap_err();
        for part in [
            "fragment as dxil: it writes 1 colours, the pass has 2",
            "fragment: vertex is no job before it",
            "missing is the name of two jobs",
            "missing as dxil",
        ] {
            assert!(why.contains(part), "{part} in {why}")
        }
        assert!(!table.exists());
        fs::remove_dir_all(&out).unwrap()
    }
}
