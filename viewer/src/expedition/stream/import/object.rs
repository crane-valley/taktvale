use super::Finish;
use crate::object::Model;
use anyhow::Result;

pub(super) fn parse(text: &str, materials: &[Finish]) -> Result<Model> {
    crate::object::parse(text, materials.iter().map(|finish| finish.name.as_str()))
}
