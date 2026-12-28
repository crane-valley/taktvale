use std::{cell::RefCell, collections::HashMap, fs, path::PathBuf, rc::Rc};
use taktvale_gpu::{ShaderFeatures, Stages};

type Find = Box<dyn Fn(&str, Stages) -> Vec<u8>>;

pub(crate) fn needs(entry: &str) -> ShaderFeatures {
    match entry {
        "subgroups_compute" => ShaderFeatures::SUBGROUPS,
        "short_compute" => ShaderFeatures::SHORT,
        "long_compute" => ShaderFeatures::LONG,
        _ => ShaderFeatures::NONE,
    }
}

/// Where the code of an entry point comes from.
pub struct Shaders {
    find: Find,
    known: RefCell<HashMap<String, Rc<[u8]>>>,
}

impl Shaders {
    fn new(find: Find) -> Self {
        Self {
            find,
            known: RefCell::default(),
        }
    }
    /// What `save` wrote on another machine.
    pub fn folder(folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        Self::new(Box::new(move |entry, _| {
            let file = folder.join(entry);
            fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
        }))
    }
    pub(crate) fn code(&self, entry: &str, stage: Stages) -> Rc<[u8]> {
        let mut known = self.known.borrow_mut();
        let new = || (self.find)(entry, stage).into();
        known.entry(entry.to_owned()).or_insert_with(new).clone()
    }
}

#[cfg(windows)]
mod compiled {
    use super::*;
    use std::path::Path;
    use taktvale_shaders::{Compiler, Form, Source};

    const HERE: &str = env!("CARGO_MANIFEST_DIR");

    impl Shaders {
        /// With the compiler that TAKTVALE_SHADERS_DXC names.
        pub fn compiled(form: Form) -> Self {
            let dxc = std::env::var_os("TAKTVALE_SHADERS_DXC")
                .expect("TAKTVALE_SHADERS_DXC names dxc.exe");
            let compiler = Compiler::beside(Path::new(&dxc)).unwrap();
            Self::new(Box::new(move |entry, stage| {
                let here = Path::new(HERE);
                // Vulkan takes one block of inline data for each file.
                let compute = [("COMPUTE_STAGE", "1".to_owned())];
                let source = Source {
                    file: &here.join("hlsl/conformance.hlsl"),
                    entry,
                    stage,
                    needs: needs(entry),
                    defines: &compute[..usize::from(stage == Stages::COMPUTE)],
                    folders: &[&here.join("../../render/kit/hlsl")],
                };
                compiler.compile(&source, form).unwrap().code
            }))
        }
        /// Every entry point of the test, one file for each.
        pub fn save(&self, folder: &Path) -> std::io::Result<usize> {
            let text = fs::read_to_string(Path::new(HERE).join("hlsl/conformance.hlsl"))?;
            let mut n = 0;
            for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
                let stage = match word.rsplit_once('_') {
                    Some((_, "vertex")) => Stages::VERTEX,
                    Some((_, "fragment")) => Stages::FRAGMENT,
                    Some((_, "compute")) => Stages::COMPUTE,
                    _ => continue,
                };
                fs::write(folder.join(word), self.code(word, stage))?;
                n += 1
            }
            Ok(n)
        }
    }
}
