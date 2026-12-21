use super::*;

pub(crate) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    m.file_attributes() & 0x400 == 0,
                    "Unexpected reparse point {}",
                    path.display()
                );
            }
            ensure!(!m.is_symlink(), "Unexpected link {}", path.display());
            Ok(Some(m))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    ensure!(
        metadata(path)?.is_some_and(|m| m.is_file() && m.len() <= max as u64),
        "Expected a regular file up to {max} bytes at {}",
        path.display()
    );
    let mut raw = vec![];
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() <= max, "Oversized {}", path.display());
    Ok(raw)
}

impl Bundle {
    pub fn open(dir: &Path) -> Result<Self> {
        ensure!(
            metadata(dir)?.is_some_and(|m| m.is_dir()),
            "Expected a look directory at {}",
            dir.display()
        );
        let load = |key: &str, max| read(&dir.join(format!("{key}.json")), max);
        let view = View::read(&load("look", 4096)?).context("look.json")?;
        let path = dir.join("boulder.obj");
        let obj = if view.boulder {
            Some(Boulder::read(read(&path, boulder::MAX)?).context("boulder.obj")?)
        } else {
            ensure!(
                metadata(&path)?.is_none(),
                "Unexpected boulder.obj when disabled"
            );
            None
        };
        Self::decode(
            view,
            &load("wind", 4096)?,
            &load("cover", cover::BYTES)?,
            &load("trees", 16384)?,
            &load("effects", 65536)?,
            obj,
        )
    }

    pub(super) fn decode(
        view: View,
        air: &[u8],
        ground: &[u8],
        canopy: &[u8],
        fx: &[u8],
        boulder: Option<Boulder>,
    ) -> Result<Self> {
        ensure!(
            view.boulder == boulder.is_some(),
            "Choose a boulder with --boulder before exporting"
        );
        ensure!(
            air.len() <= 4096 && air.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
            "Expected a named wind object"
        );
        let wind: wind::Weather = serde_json::from_slice(air).context("wind.json")?;
        wind.validate().context("wind.json")?;
        let lighting = view.settings(wind).context("look.json")?;
        let cover = cover::Recipe::read(ground).context("cover.json")?;
        let trees = trees::Profile::checked(canopy).context("trees.json")?;
        let effects = particles::Recipe::read(fx).context("effects.json")?;
        Ok(Self {
            lighting,
            cover,
            trees,
            effects,
            boulder,
        })
    }
    pub(super) fn sources(&self) -> BTreeMap<&'static str, String> {
        BTreeMap::from([
            ("look", pretty(&self.view())),
            ("cover", self.cover.text()),
            ("trees", self.trees.text()),
            ("wind", pretty(&self.lighting.wind)),
            ("effects", self.effects.text()),
        ])
    }
    pub(super) fn write(&self, dir: &Path) -> Result<()> {
        for (key, text) in self.sources() {
            File::create_new(dir.join(format!("{key}.json")))?.write_all(text.as_bytes())?;
        }
        if let Some(asset) = &self.boulder {
            File::create_new(dir.join("boulder.obj"))?.write_all(&asset.bytes)?;
        }
        Ok(())
    }
    pub(super) fn export(&self, dir: &Path) -> Result<Value> {
        fs::create_dir(dir).context("Use a new directory under an existing parent")?;
        self.write(dir)?;
        let report = self.describe();
        Self::open(dir)?.check(&report)?;
        Ok(report)
    }
}
