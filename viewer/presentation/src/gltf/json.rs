//! Reject ambiguous references before looking up any buffer or node.
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

pub(super) fn read(bytes: &[u8]) -> anyhow::Result<Value> {
    Ok(serde_json::from_slice::<Document>(bytes)?.0)
}

struct Document(Value);
struct Json;

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Json)
    }
}

impl<'de> Visitor<'de> for Json {
    type Value = Document;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("glTF JSON")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Document, A::Error> {
        let mut map = Map::new();
        while let Some(key) = a.next_key::<String>()? {
            if map.contains_key(&key) {
                return Err(de::Error::custom("Duplicate glTF property"));
            }
            map.insert(key, a.next_value::<Document>()?.0);
        }
        Ok(Document(Value::Object(map)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Document, A::Error> {
        let mut seq = Vec::new();
        while let Some(Document(v)) = a.next_element()? {
            seq.push(v)
        }
        Ok(Document(Value::Array(seq)))
    }
    fn visit_i64<E>(self, x: i64) -> Result<Document, E> {
        Ok(Document(x.into()))
    }
    fn visit_u64<E>(self, x: u64) -> Result<Document, E> {
        Ok(Document(x.into()))
    }
    fn visit_f64<E>(self, x: f64) -> Result<Document, E> {
        Ok(Document(x.into()))
    }
    fn visit_str<E>(self, x: &str) -> Result<Document, E> {
        Ok(Document(x.into()))
    }
    fn visit_bool<E>(self, x: bool) -> Result<Document, E> {
        Ok(Document(x.into()))
    }
    fn visit_unit<E>(self) -> Result<Document, E> {
        Ok(Document(Value::Null))
    }
}
