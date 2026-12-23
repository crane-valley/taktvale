//! Each command reads immutable sources. Outputs go to a fresh directory.
use super::{File, Path, Read, Result, Value, Write, fs, json, write_new};
use taktvale_action::frontier::{
    MAX_BYTES, Mission,
    campaign::{
        Book, MAX_CHAPTERS, MAX_MANIFEST, MAX_PROGRESS, MAX_PROJECT_BYTES, Manifest, Progress,
        sample,
    },
    world::{MAX_WORLD_SAVE, WorldSave},
};

const GUIDE: &str = "campaign.json";
const PROGRESS: &str = "progress.json";

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err("input_limit".into());
    }
    Ok(data)
}
fn create(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

fn load(dir: &Path) -> Result<Book> {
    let manifest = Manifest::read(&read(&dir.join(GUIDE), MAX_MANIFEST)?)?;
    let templates = manifest
        .files()
        .map(|name| -> Result<_> {
            let bytes = read(&dir.join(&name), MAX_BYTES)?;
            Ok(Mission::read(&bytes).map_err(|code| format!("{name}: {code}"))?)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(manifest.bind(templates)?)
}

fn example(dir: &Path) -> Result<Value> {
    let manifest = Manifest::read(sample::MANIFEST)?;
    let templates = sample::templates()?;
    let names: Vec<_> = manifest.files().collect();
    let book = manifest.bind(templates.clone())?;
    fs::create_dir(dir)?;
    for (name, m) in names.iter().zip(templates) {
        let mut content = serde_json::to_vec_pretty(&m)?;
        content.push(b'\n');
        create(&dir.join(name), &content)?;
    }
    create(&dir.join(GUIDE), sample::MANIFEST)?;
    if load(dir)?.id() != book.id() {
        return Err("example_changed".into());
    }
    let mut report = Progress::new(&book).status();
    report["missions"] = json!(names);
    Ok(report)
}

fn finish(dir: &Path, progress: &Progress, report: Value) -> Result<Value> {
    create(&dir.join(PROGRESS), &progress.encode())?;
    write_new(&dir.join("report.json"), &report)?;
    Ok(report)
}

fn rehearse(progress: Progress, route: &str, dir: &Path) -> Result<Value> {
    let run = progress.rehearse(route)?;
    fs::create_dir(dir)?;
    for leg in run.legs {
        let sub = dir.join(format!("leg-{}", leg.chapter));
        fs::create_dir(&sub)?;
        create(&sub.join("start.json"), &serde_json::to_vec(&leg.start)?)?;
        create(&sub.join("save.json"), &serde_json::to_vec(&leg.save)?)?;
    }
    finish(dir, &run.progress, run.report)
}

fn export(dir: &Path, path: &Path) -> Result<Value> {
    let book = load(dir)?;
    let project = book.project();
    let mut bytes = serde_json::to_vec_pretty(&project)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_PROJECT_BYTES {
        bytes = serde_json::to_vec(&project)?;
    }
    if Book::read_project(&bytes)?.id() != book.id() {
        return Err("export_changed".into());
    }
    create(path, &bytes)?;
    Ok(json!({"version":1,"ok":true,"campaign":book.id(),"bytes":bytes.len()}))
}

fn import(path: &Path, dir: &Path) -> Result<Value> {
    let book = Book::read_project(&read(path, MAX_PROJECT_BYTES)?)?;
    fs::create_dir(dir)?;
    for (name, bytes) in book.project_files() {
        create(&dir.join(name), &bytes)?;
    }
    if load(dir)?.id() != book.id() {
        return Err("import_changed".into());
    }
    Ok(Progress::new(&book).status())
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    match args {
        [s] if s == "help" => {
            return Ok(json!({
                "version":1,"ok":true,"commands":["new NEW_PROJECT","export PROJECT NEW_JSON","import JSON NEW_PROJECT","status PROJECT [--from PROGRESS]","check PROJECT [--from PROGRESS]",
                    "start PROJECT CHAPTER NEW_DIR [--from PROGRESS]","claim PROJECT CHAPTER WORLD_SAVE NEW_DIR [--from PROGRESS]",
                    "run PROJECT CHAPTER[,CHAPTER...] NEW_DIR [--from PROGRESS]"],
                "example":["spark,ford,crown","spark,quarry,crown"],"limits":{"chapters":MAX_CHAPTERS,
                    "project_bytes":MAX_PROJECT_BYTES,"manifest_bytes":MAX_MANIFEST,"mission_bytes":MAX_BYTES,"progress_bytes":MAX_PROGRESS}
            }));
        }
        [s, target] if s == "new" => return example(Path::new(target)),
        [op, dir, file] if op == "export" => return export(Path::new(dir), Path::new(file)),
        [op, file, dir] if op == "import" => return import(Path::new(file), Path::new(dir)),
        _ => {}
    }
    let [op, project, tail @ ..] = args else {
        return Err("Use campaign help".into());
    };
    let book = load(Path::new(project))?;
    let (mut progress, rest) = match tail {
        [rest @ .., flag, file] if flag == "--from" => (
            Progress::read(&book, &read(Path::new(file), MAX_PROGRESS)?)?,
            rest,
        ),
        _ => (Progress::new(&book), tail),
    };
    match (op.as_str(), rest) {
        ("status", []) => Ok(progress.status()),
        ("check", []) => Ok(progress.check()?),
        ("run", [path, out]) => rehearse(progress, path, Path::new(out)),
        ("start", [id, out]) => {
            let world = progress.start(id)?;
            let save = world.save()?;
            let mut report = progress.status();
            report["departure"] = json!({"chapter":id,"world":save.summary(),"mission":save.expedition().source,
                "deployment":world.game().mission().deployment});
            let dir = Path::new(out);
            fs::create_dir(dir)?;
            create(&dir.join("start.json"), &serde_json::to_vec(&save)?)?;
            write_new(&dir.join("report.json"), &report)?;
            Ok(report)
        }
        ("claim", [id, input, out]) => {
            let save = WorldSave::read(&read(Path::new(input), MAX_WORLD_SAVE)?)?;
            progress.claim(id, save)?;
            let dir = Path::new(out);
            fs::create_dir(dir)?;
            finish(dir, &progress, progress.status())
        }
        _ => Err("Use campaign help".into()),
    }
}
