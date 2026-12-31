use anyhow::{Result, ensure};
use std::{ffi::OsStr, fs, path::Path};

const BLOCK: usize = 3;
const FILE: usize = 60;
const TREE: usize = 350;
const ENGINE: [&str; 13] = [
    "action/host/src",
    "action/replay/src",
    "client/src",
    "formats",
    "host",
    "localization/src",
    "materials",
    "physics",
    "render",
    "rhi",
    "shell/src",
    "tools/shaders/src",
    "viewer/presentation/src",
];

struct Line<'a> {
    number: usize,
    own: bool,
    text: &'a str,
}

fn raw_string(rest: &str) -> Option<usize> {
    let quoted = rest.strip_prefix(['b', 'c']).unwrap_or(rest);
    let quoted = quoted.strip_prefix('r')?;
    let body = quoted.trim_start_matches('#').strip_prefix('"')?;
    let close = format!("\"{}", &quoted[..quoted.len() - body.len() - 1]);
    Some(rest.len() - body.len() + body.find(&close)? + close.len())
}

fn string(rest: &str) -> usize {
    let mut chars = rest.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '"' => return i + 1,
            _ => {}
        }
    }
    rest.len()
}

fn character(rest: &str) -> usize {
    let mut chars = rest.char_indices().skip(1);
    match (chars.next(), chars.next(), chars.next()) {
        (Some((_, '\\')), Some(_), Some((i, _))) => i + rest[i..].find('\'').unwrap_or(0) + 1,
        (Some(_), Some((i, '\'')), _) => i + 1,
        _ => 1,
    }
}

fn comments(source: &str) -> Vec<Line<'_>> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(first) = source[at..].chars().next() {
        let rest = &source[at..];
        let comment = match rest.get(..2) {
            Some("//") => rest.find('\n').unwrap_or(rest.len()),
            Some("/*") => rest.find("*/").map_or(rest.len(), |i| i + 2),
            _ => 0,
        };
        if comment > 0 {
            let before = source[..at].rsplit('\n').next().unwrap_or("");
            found.push(Line {
                number: source[..at].matches('\n').count() + 1,
                own: before.trim().is_empty(),
                text: rest[..comment].trim_end(),
            });
        }
        at += match first {
            _ if comment > 0 => comment,
            '"' => string(rest),
            '\'' => character(rest),
            c if word(c) => {
                raw_string(rest).unwrap_or_else(|| rest.find(|c| !word(c)).unwrap_or(rest.len()))
            }
            c => c.len_utf8(),
        };
    }
    found
}

fn marker(text: &str) -> &str {
    let documents = text.starts_with("//!") || text.starts_with("///") && !text.starts_with("////");
    &text[..if documents { 3 } else { 2 }]
}

fn read_by_tools(block: &[Line<'_>]) -> bool {
    let mut text: Vec<_> = block.iter().map(|l| l.text[3..].trim()).collect();
    if text[0] == "# Safety" {
        let end = text.iter().position(|l| l.is_empty()).unwrap_or(text.len());
        if !(2..=BLOCK + 1).contains(&end) {
            return false;
        }
        text.drain(..end);
    }
    let mut fenced = false;
    text.iter().all(|line| {
        let fence = line.starts_with("```");
        let allowed = if fenced {
            !fence || *line == "```"
        } else {
            line.is_empty()
                || line.strip_prefix("```").is_some_and(|tags| {
                    tags.split(',').all(|tag| {
                        ["", "rust", "no_run", "compile_fail", "should_panic"].contains(&tag)
                    })
                })
        };
        fenced ^= fence;
        allowed
    }) && !fenced
}

fn engine(path: &Path) -> bool {
    ENGINE.iter().any(|dir| path.starts_with(dir)) && path.iter().any(|part| part == "src")
}

fn exported(path: &Path) -> bool {
    let (Some(name), Some(dir)) = (path.file_stem().and_then(OsStr::to_str), path.parent()) else {
        return false;
    };
    let module = format!("pub mod {name};");
    name == "lib"
        || [dir.with_extension("rs"), dir.join("lib.rs")]
            .iter()
            .any(|parent| {
                fs::read_to_string(parent)
                    .is_ok_and(|source| source.lines().any(|line| line.trim() == module))
            })
}

fn public(lines: &[&str]) -> impl Fn(usize) -> bool {
    let depth = |line: &str| line.len() - line.trim_start().len();
    move |mut at| {
        while let Some(line) = lines.get(at).filter(|l| l.trim_start().starts_with("#[")) {
            if line.trim() == "#[macro_export]" {
                return true;
            }
            if !line.ends_with(']') {
                let rest = lines[at + 1..].iter();
                at += 1 + rest.take_while(|l| depth(l) > depth(line)).count();
            }
            at += 1;
        }
        let Some(item) = lines.get(at) else {
            return false;
        };
        let (mut edge, mut open) = (depth(item), item.trim_start().starts_with("pub "));
        for line in lines[..at].iter().rev() {
            let text = line.trim_start();
            let opens = text.starts_with(char::is_alphabetic) && !text.starts_with("where");
            if depth(line) >= edge || !opens {
                continue;
            }
            edge = depth(line);
            if ["pub enum ", "pub trait ", "pub unsafe trait ", "flags!("]
                .iter()
                .any(|start| text.starts_with(start))
            {
                open = true;
            } else if !text.starts_with(char::is_uppercase)
                && !(open && (text.starts_with("pub ") || text.starts_with("impl")))
            {
                return false;
            }
        }
        open
    }
}

fn check(source: &str, api: Option<bool>) -> (usize, Vec<String>) {
    let rows: Vec<_> = source.lines().collect();
    let public = public(&rows);
    let lines = comments(source);
    let blocks = lines.chunk_by(|a, b| {
        a.own && b.own && a.number + 1 == b.number && marker(a.text) == marker(b.text)
    });
    let (mut count, mut problems) = (0, Vec::new());
    for block in blocks {
        let (number, first) = (block[0].number, block[0].text);
        match marker(first) {
            "/*" => problems.push(format!("{number}: use // for a comment")),
            "//" => {
                count += usize::from(!first.starts_with("// SAFETY: "));
                if block.len() > BLOCK {
                    problems.push(format!("{number}: a comment has at most {BLOCK} lines"));
                }
            }
            "//!" if api == Some(true) => {}
            "///" if api.is_some() && public(number + block.len() - 1) => {}
            _ if !read_by_tools(block) => problems.push(format!(
                "{number}: a doc comment describes the engine's public API, `# Safety` or a doctest"
            )),
            _ => {}
        }
    }
    let limit = 2 + source.lines().count() / FILE;
    if count > limit {
        problems.push(format!("1: {count} comments, at most {limit} in this file"));
    }
    (count, problems)
}

fn visit(dir: &Path, each: &mut impl FnMut(&Path, &str)) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        if entry.file_type()?.is_dir() {
            if !name.starts_with('.') && !name.starts_with("bazel-") && name != "target" {
                visit(&path, each)?;
            }
        } else if [".rs", ".hlsl", ".hlsli", ".rt", ".antt"]
            .iter()
            .any(|end| name.ends_with(end))
        {
            each(&path, &fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

#[test]
fn comments_only_explain_unusual_code() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (mut count, mut lines, mut problems) = (0, 0, Vec::new());
    visit(&root, &mut |path, source| {
        let name = path.strip_prefix(&root).unwrap_or(path);
        let (found, wrong) = check(source, engine(name).then(|| exported(path)));
        count += found;
        lines += source.lines().count();
        problems.extend(
            wrong
                .iter()
                .map(|text| format!("{}:{text}", name.display())),
        );
    })?;
    let limit = lines / TREE;
    if count > limit {
        problems.push(format!(
            "{count} comments, at most {limit} in {lines} lines"
        ));
    }
    ensure!(
        lines > 0 && problems.is_empty(),
        "Delete each comment that docs/development.md#source-comments does not call for:\n{}",
        problems.join("\n")
    );
    Ok(())
}

#[test]
fn comment_forms_are_told_apart_from_code() {
    let problems = |source: &str| check(source, None).1.len();
    for source in [
        "let url = \"https://example.org\"; let s = r#\"/// \"x\" /* \"#;\n",
        "fn f<'a>(c: char) -> bool { c == '\"' || c == '\\'' || c == '\\u{2f}' } // one\n",
        "/// # Safety\n/// The window is alive.\nunsafe fn f() {}\n",
        "/// ```\n/// let a = 1;\n/// ```\n///\n/// ```compile_fail\n/// a\n/// ```\nfn f() {}\n",
        "/// # Safety\n/// It is open.\n///\n/// ```rust,no_run\n/// f();\n/// ```\nunsafe fn f() {}\n",
        "// one\n// two\n// three\n\n// four\n",
    ] {
        assert_eq!(problems(source), 0, "{source}");
    }
    for source in [
        "/// Opens the window.\nfn open() {}\n",
        "//! Window services.\n",
        "/// Adds.\n/// ```\n/// add();\n/// ```\nfn add() {}\n",
        "/// ```text\n/// diagram\n/// ```\nfn f() {}\n",
        "/// # Safety\nunsafe fn f() {}\n",
        "/// # Safety\n/// It is open.\n///\n/// Closes it.\nunsafe fn f() {}\n",
        "/* one */\n",
        "// one\n// two\n// three\n// four\n",
        "// SAFETY: one\n// two\n// three\n// four\n",
        "// one\n\n// two\n\n// three\n",
        "let c = '\"'; /// one\nlet d = '\"';\n",
    ] {
        assert_eq!(problems(source), 1, "{source}");
    }
}

#[test]
fn only_the_public_api_of_the_engine_is_described() {
    let problems = |source: &str, api| check(source, api).1.len();
    for source in [
        "/// Opens the window.\n#[derive(\n    Debug,\n)]\npub struct Window {\n    /// In pixels.\n    pub size: u32,\n}\n",
        "pub enum Event {\n    /// The window is gone.\n    Gone,\n    Key {\n        /// As the system names it.\n        code: u32,\n    },\n}\n",
        "impl Window {\n    fn a() {}\n\n    /// Closes it.\n    pub fn close(self) {}\n}\n",
        "pub trait Device {\n    /// Never waits.\n    fn ready(&self) -> bool;\n}\n",
        "flags!(Access: u32 {\n    /// Any stage.\n    READ = 1,\n});\n",
    ] {
        assert_eq!(problems(source, Some(false)), 0, "{source}");
        assert!(problems(source, None) > 0, "{source}");
    }
    for source in [
        "//! Window services.\n",
        "/// Opens it.\nfn open() {}\n",
        "/// Opens it.\npub(crate) fn open() {}\n",
        "struct Window {\n    /// In pixels.\n    pub size: u32,\n}\n",
        "pub struct Window {\n    /// In pixels.\n    size: u32,\n}\n",
        "impl Device for Window {\n    /// Never waits.\n    fn ready(&self) -> bool {\n        true\n    }\n}\n",
        "mod tests {\n    /// Opens it.\n    pub fn open() {}\n}\n",
    ] {
        assert_eq!(problems(source, Some(false)), 1, "{source}");
    }
    assert_eq!(problems("//! Window services.\n", Some(true)), 0);
}
