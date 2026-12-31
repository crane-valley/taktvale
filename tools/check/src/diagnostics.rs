use serde::Deserialize;

#[derive(Deserialize)]
struct Source {
    path: String,
    line: usize,
    column: usize,
    byte_start: usize,
    byte_length: usize,
}

#[derive(Deserialize)]
struct Goal {
    name: String,
    clause: Option<String>,
}

#[derive(Deserialize)]
struct Diagnostic {
    schema: String,
    code: String,
    source: Source,
    function: Option<String>,
    goals: Vec<Goal>,
    total: usize,
}

fn records<'a>(log: &'a str, path: &'a str) -> impl Iterator<Item = Diagnostic> + 'a {
    log.lines()
        .filter(|line| line.starts_with('{'))
        .filter_map(|line| serde_json::from_str::<Diagnostic>(line).ok())
        .filter(move |d| {
            let s = &d.source;
            d.schema == "rattle.proof.v1"
                && d.total > 0
                && s.path == path
                && s.line > 0
                && s.column > 0
                && s.byte_start.checked_add(s.byte_length).is_some()
        })
}

pub fn failed_goals(log: &str, path: &str, function: &str, clauses: &[&str]) -> bool {
    !clauses.is_empty()
        && records(log, path).any(|d| {
            d.code == "tactic_failed"
                && d.function.as_deref() == Some(function)
                && clauses.iter().all(|&clause| {
                    d.goals
                        .iter()
                        .any(|g| !g.name.is_empty() && g.clause.as_deref() == Some(clause))
                })
        })
}

pub fn rejected_proof(
    log: &str,
    path: &str,
    source: &str,
    (context, prefix): (&str, &str),
) -> bool {
    !prefix.is_empty()
        && records(log, path).any(|d| {
            let s = d.source;
            let Some(before) = source.get(..s.byte_start) else {
                return false;
            };
            d.code == "antt_rejected"
                && d.function.is_none()
                && d.goals.is_empty()
                && before.ends_with(context)
                && source
                    .get(s.byte_start..s.byte_start + s.byte_length)
                    .is_some_and(|span| span.starts_with(prefix))
                && before.bytes().filter(|&b| b == b'\n').count() + 1 == s.line
                && before.rsplit('\n').next().unwrap_or("").chars().count() + 1 == s.column
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clauses_belong_to_one_failure() {
        let path = "games/room/src/main.rt";
        let matches = |log: &str| failed_goals(log, path, "horizontal", &["legal", "path"]);
        let mut d = json!({
            "schema":"rattle.proof.v1", "code":"tactic_failed", "total":1,
            "function":"horizontal", "source":{"path":path,"line":11,"column":1,"byte_start":28,"byte_length":0},
            "goals":[{"name":"returns-clause-legal","clause":"legal"}],
            "rendered":"error: `horizontal` has goals clause-legal, clause-path,"
        });
        let first = d.to_string();
        d["goals"] = json!([{"name":"returns-clause-path","clause":"path"}]);
        assert!(!matches(&format!("{first}\n{d}")));
        assert!(!matches(
            "error: `horizontal` has goals clause-legal, clause-path,"
        ));
        d["goals"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"returns-clause-legal","clause":"legal"}));
        assert!(matches(&format!("Bazel log\n{d}\nmore output")));
        for (field, value) in [
            ("function", "vertical"),
            ("schema", "rattle.proof.v2"),
            ("code", "unanswered"),
        ] {
            let mut other = d.clone();
            other[field] = json!(value);
            assert!(!matches(&format!("{first}\n{other}")));
        }
        d["source"]["path"] = json!("another/src/main.rt");
        assert!(!matches(&d.to_string()));
    }

    #[test]
    fn proof_expression_must_start_at_the_reported_byte() {
        let path = "proofs/Lib.antt";
        let source = "first\nλ x. refl\n";
        let mut d = json!({
            "schema":"rattle.proof.v1","total":1,"code":"antt_rejected","goals":[],
            "function":null,"source":{"path":path,"line":2,"column":6,"byte_start":12,"byte_length":4}
        });
        let matches = |log: &str| rejected_proof(log, path, source, ("λ x. ", "refl"));
        assert!(matches(&d.to_string()));
        assert!(!rejected_proof(&d.to_string(), path, source, ("", "")));
        assert!(!rejected_proof(
            &d.to_string(),
            path,
            source,
            ("y. ", "refl")
        ));
        assert!(!rejected_proof(&d.to_string(), path, source, ("", "λ")));
        let mut elsewhere = d.clone();
        elsewhere["source"]["byte_start"] = json!(6);
        elsewhere["source"]["column"] = json!(1);
        elsewhere["source"]["byte_length"] = json!(2);
        assert!(!rejected_proof(
            &elsewhere.to_string(),
            path,
            source,
            ("", "refl")
        ));
        for (field, value) in [
            ("line", 1),
            ("column", 7),
            ("byte_start", 7),
            ("byte_length", 0),
            ("byte_length", 3),
            ("byte_length", usize::MAX),
        ] {
            let mut other = d.clone();
            other["source"][field] = json!(value);
            assert!(!matches(&other.to_string()));
        }
        d["code"] = json!("antt_undefined");
        assert!(!matches(&d.to_string()));
        assert!(!matches("{\"schema\":\"rattle.proof.v1\""));
    }
}
