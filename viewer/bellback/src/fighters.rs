//! Report the landmarks passed to the native joint expansion.
use super::*;
use taktvale_bellback::{math::Y, rig::Draw};

pub(super) fn describe(draws: &[Draw], slot: usize) -> Option<Value> {
    let (start, root) = draws
        .iter()
        .enumerate()
        .filter(|(_, d)| d.name() == "tunic")
        .nth(slot)?;
    let parts = draws[start + 1..]
        .iter()
        .take_while(|d| d.name() != "tunic");
    let point = |name, at| {
        parts
            .clone()
            .find(|d| d.name() == name)
            .map(|d| d.point(at).array())
    };
    let boots = parts
        .clone()
        .filter(|d| d.name() == "boot")
        .map(|d| d.point(V::default()).array())
        .collect::<Vec<_>>();
    Some(json!({
        "slot":slot, "hips_m":root.point(V::default()).array(), "head_m":point("mask", V::default()),
        "boots_m":boots, "grip_m":point("grip", V::default()), "blade_tip_m":point("sabre", Y)
    }))
}

#[cfg(test)]
mod tests;
