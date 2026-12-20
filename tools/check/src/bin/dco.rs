use std::{env, error::Error, process::Command};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).output()?;
    if !output.status.success() {
        return Err(format!("git {} failed", args[0]).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn commit(revision: &str) -> Result<String> {
    let object = format!("{revision}^{{commit}}");
    let id = git(&["rev-parse", "--verify", "--end-of-options", &object])?;
    Ok(id.trim().to_owned())
}

fn check(records: &str) -> Result<()> {
    let mut missing = 0;
    let mut fields = records.split_terminator('\0');
    while let Some(id) = fields.next() {
        let name = fields.next().ok_or("missing author name")?;
        let email = fields.next().ok_or("missing author email")?;
        let trailers = fields.next().ok_or("missing trailer field")?;
        let identity = format!("{name} <{email}>");
        let address = email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        });
        if name.trim().is_empty()
            || !address
            || email.contains(char::is_whitespace)
            || !trailers.lines().any(|line| line == identity)
        {
            eprintln!("Missing matching DCO sign-off on {id:.12}. See CONTRIBUTING.md.");
            missing += 1;
        }
    }
    if missing != 0 {
        return Err(format!("{missing} unsigned or mismatched commit(s)").into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    let [_, base, head] = args.as_slice() else {
        return Err("usage: dco BASE HEAD".into());
    };
    if git(&["rev-parse", "--is-shallow-repository"])?.trim() != "false" {
        return Err("DCO checks require complete commit history".into());
    }
    let range = format!("{}..{}", commit(base)?, commit(head)?);
    // Git parses the trailer block. NUL separators preserve multiline values and empty fields.
    let records = git(&[
        "log",
        "--no-merges",
        "--no-show-signature",
        "-z",
        "--format=%H%x00%an%x00%ae%x00%(trailers:key=Signed-off-by,valueonly,unfold)",
        &range,
        "--",
    ])?;
    check(&records)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTHOR: &str = "abc\0Alex Example\0alex@example.org\0";
    const SIGNED: &str = "Alex Example <alex@example.org>\n\0";

    #[test]
    fn accepts_empty_ranges_and_matching_trailers() {
        assert!(check("").is_ok());
        assert!(check(&format!("{AUTHOR}{SIGNED}")).is_ok());
        assert!(check(&format!("{AUTHOR}Other <other@example.org>\n{SIGNED}")).is_ok());
    }

    #[test]
    fn rejects_missing_or_mismatched_signoffs_anywhere_in_range() {
        assert!(check(&format!("{AUTHOR}\0{AUTHOR}{SIGNED}")).is_err());
        assert!(check(&format!("{AUTHOR}{SIGNED}{AUTHOR}\0")).is_err());
        assert!(check(&format!("{AUTHOR}Alex Example <other@example.org>\n\0")).is_err());
        assert!(check(&format!("{AUTHOR}Other <alex@example.org>\n\0")).is_err());
    }

    #[test]
    fn rejects_malformed_records_and_empty_identities() {
        assert!(check(AUTHOR).is_err());
        assert!(check("abc\0\0alex@example.org\0 <alex@example.org>\n\0").is_err());
        assert!(check("abc\0Alex\0@\0Alex <@>\n\0").is_err());
    }
}
