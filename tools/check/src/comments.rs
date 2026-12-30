use anyhow::{Result, ensure};
use std::{fs, path::Path};

const BLOCK: usize = 3;
const FILE: usize = 60;
const TREE: usize = 350;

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

fn check(source: &str) -> (usize, Vec<String>) {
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
            _ if !read_by_tools(block) => problems.push(format!(
                "{number}: a doc comment holds only `# Safety` or a doctest"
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
        let (found, wrong) = check(source);
        count += found;
        lines += source.lines().count();
        let name = path.strip_prefix(&root).unwrap_or(path).display();
        problems.extend(wrong.iter().map(|text| format!("{name}:{text}")));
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
    let problems = |source: &str| check(source).1.len();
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
