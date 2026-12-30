use crate::protocol::{self, Fault};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::io::{self, Write};

/// Give a native reader the compact JSON of the source object. If the reader
/// rejects it, use the same type to locate decoding errors. Semantic failures
/// keep the native code, since deserialization defaults can be valid omissions.
pub fn read<T: DeserializeOwned>(
    source: &Value,
    reader: impl FnOnce(&[u8]) -> Result<T, &'static str>,
) -> Result<T, Fault> {
    let bytes = serde_json::to_vec(source).map_err(|_| Fault::new("invalid_project_source"))?;
    reader(&bytes).map_err(|code| {
        if code == "input_limit" {
            return Fault::new(code);
        }
        let Err(error) = serde_json::from_slice::<T>(&bytes) else {
            return Fault::new(code);
        };
        let Some(mut path) = locate(source, error.column()) else {
            return Fault::new(code);
        };
        if let Some(missing) = error
            .to_string()
            .strip_prefix("missing field `")
            .and_then(|s| s.split_once('`'))
            .map(|(key, _)| key)
        {
            path.push('/');
            path.push_str(&protocol::segment(missing));
        }
        if path.is_empty() || path.len() > 512 {
            Fault::new(code)
        } else {
            Fault::at(code, &path)
        }
    })
}

#[derive(Default)]
struct Count(usize);

impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Count {
    // Count each key and leaf once. Using the JSON encoder keeps escapes and
    // multi-byte strings aligned with Serde's one-based byte column.
    fn visit(&mut self, value: &Value, column: usize, path: &mut Vec<String>) -> bool {
        match value {
            Value::Object(fields) => {
                self.0 += 1;
                for (i, (key, child)) in fields.iter().enumerate() {
                    if self.0 >= column {
                        return true;
                    }
                    self.0 += usize::from(i != 0);
                    serde_json::to_writer(&mut *self, key).expect("string into byte counter");
                    self.0 += 1;
                    if self.0 >= column || self.visit(child, column, path) {
                        path.push(protocol::segment(key));
                        return true;
                    }
                }
                self.0 += 1;
            }
            Value::Array(items) => {
                self.0 += 1;
                for (i, child) in items.iter().enumerate() {
                    self.0 += usize::from(i != 0);
                    // For a container where a scalar was expected, Serde can
                    // report the delimiter immediately before that element.
                    if self.0 >= column || self.visit(child, column, path) {
                        path.push(i.to_string());
                        return true;
                    }
                }
                self.0 += 1;
            }
            _ => serde_json::to_writer(&mut *self, value).expect("JSON leaf into byte counter"),
        }
        self.0 >= column
    }
}

pub(super) fn field(source: &Value, column: usize) -> Option<String> {
    locate(source, column).filter(|path| !path.is_empty())
}

fn locate(source: &Value, column: usize) -> Option<String> {
    let mut parts = Vec::new();
    if column == 0 || !Count::default().visit(source, column, &mut parts) {
        return None;
    }
    if parts.is_empty() {
        return Some(String::new());
    }
    parts.reverse();
    let path = format!("/{}", parts.join("/"));
    (path.len() <= 512).then_some(path)
}

#[test]
fn canonical_columns_include_escaped_keys_and_utf8() {
    let doc = serde_json::json!({"a":"été\n","b/~\"":[{},{"n":-42}]});
    let text = doc.to_string();
    for n in 1..=3 {
        assert_eq!(
            field(&doc, text.find("-42").unwrap() + n).as_deref(),
            Some("/b~1~0\"/1/n")
        );
    }
    assert_eq!(field(&doc, 0), None);
    assert_eq!(field(&doc, text.len() + 1), None);
}

#[test]
fn an_invalid_container_inside_an_array_identifies_its_index() {
    use std::collections::BTreeMap;
    for (bad, expected) in [
        (serde_json::json!([{}]), "/inputs/0"),
        (serde_json::json!([[]]), "/inputs/0"),
        (serde_json::json!([true, {}]), "/inputs/1"),
        (serde_json::json!([true, []]), "/inputs/1"),
    ] {
        let doc = serde_json::json!({"inputs":bad});
        let error = read::<BTreeMap<String, Vec<bool>>>(&doc, |_| Err("invalid")).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(expected));
    }
}

#[test]
fn unmapped_missing_fields_are_never_reported_at_the_root() {
    #[derive(Debug, serde::Deserialize)]
    struct Record {
        #[serde(rename = "hp")]
        _hp: u32,
    }
    let root = read::<Record>(&serde_json::json!({}), |_| Err("invalid")).unwrap_err();
    assert_eq!(root.field.as_deref(), Some("/hp"));
    for (key, expected) in [
        ("unit".to_owned(), Some("/unit/hp")),
        ("a".repeat(520), None),
    ] {
        let doc = serde_json::json!({(key):{}});
        let error = read::<std::collections::BTreeMap<String, Record>>(&doc, |_| Err("invalid"))
            .unwrap_err();
        assert_eq!(error.field.as_deref(), expected);
    }
}
