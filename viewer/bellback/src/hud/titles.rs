//! Resolve built-in names only at presentation time. Authors own their text.
use crate::game_text::Message as M;

pub(crate) fn site_name(id: &str) -> M<'_> {
    match id {
        "driftwood" => M::Driftwood,
        "flint" => M::Flint,
        "cedar" => M::Cedar,
        "slate" => M::Slate,
        "rosehips" => M::Rosehips,
        "kiln" => M::Kiln,
        "refuge" => M::Refuge,
        "gate" => M::Gate,
        "crater" => M::Crater,
        "signal" => M::Signal,
        "red-oak" => M::RedOak,
        "spring" => M::Spring,
        "sawyer" => M::Sawyer,
        "ridge" => M::Ridge,
        "bramble" => M::Bramble,
        "anvil" => M::Anvil,
        "camp" => M::Camp,
        "bridge" => M::Bridge,
        "hollow" => M::Hollow,
        "lantern" => M::Lantern,
        "lookout" => M::Lookout,
        "ferry" => M::Ferry,
        other => M::Literal(other),
    }
}

// Campaigns reuse chapter IDs. Match the published input, even when the
// English display translation changes. An author's new title stays literal.
const TITLES: &[(&str, &str, M<'static>)] = &[
    ("", "The Beacon Road", M::BeaconRoad),
    ("spark", "A spark in the reed beds", M::Spark),
    ("ford", "Cross the drowned ford", M::Ford),
    ("quarry", "Open the high quarry", M::Quarry),
    ("crown", "Light the northern crown", M::Crown),
    ("", "Lanterns at Low Tide", M::LowTide),
    ("wharf", "Raise the harbor light", M::Wharf),
    ("cedars", "Defend the cedar mill", M::Cedars),
    ("slate", "Follow the slate channel", M::Channel),
    ("basin", "Rekindle the tidal basin", M::Basin),
    ("lighthouse", "Hold the last signal", M::Lighthouse),
    ("", "Copper Wake", M::CopperWake),
    ("ferry", "Refit the ferry at Copper Quay", M::Quay),
    ("grove", "Reopen the timber sluice", M::Grove),
    ("cliff", "Light the quarry watchfire", M::Cliff),
    ("", "The Kiln Tide", M::KilnTide),
    ("kiln", "Fire the kiln at Bent Hook", M::BentHook),
    ("orchard", "Gather the last windfalls", M::Orchard),
    ("scree", "Haul stone from the salt pan", M::Scree),
    ("", "The Reedglass Run", M::Reedglass),
    ("lanterns", "Relight the ferry", M::Lanterns),
    ("weir", "Ring the spillway bell", M::Weir),
    ("haven", "Bring the ferry home", M::Haven),
    ("", "Saltwind Watch", M::Saltwind),
    ("sound", "Relight the ferry lamps", M::Sound),
    ("inlet", "Salvage the flooded landing", M::Inlet),
    ("crags", "Recover the signal glass", M::Crags),
    ("beacon", "Hold the lantern ridge", M::Beacon),
    ("narrows", "Seal the old sea gate", M::Narrows),
    ("", "The Last Bell", M::LastBell),
    ("rope", "Find the broken bell rope", M::Rope),
    ("tide", "Ring the tide bell", M::Tide),
    ("kiln", "Wake the bronze foundry", M::Foundry),
];

pub(crate) fn title<'a>(id: &str, source: &'a str) -> M<'a> {
    TITLES
        .iter()
        .find(|(key, original, _)| *key == id && *original == source)
        .map_or(M::Literal(source), |(_, _, value)| *value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_published_chapter_has_a_title_and_edits_are_preserved() {
        let mut checked = std::collections::BTreeSet::new();
        for json in [
            include_str!("../../../../action/examples/beacon-road.json"),
            include_str!("../../examples/low-tide/campaign.json"),
            include_str!("../../../../action/examples/copper-wake.json"),
            include_str!("../../../../action/examples/kiln-tide.json"),
            include_str!("../../../../action/examples/reedglass.json"),
            include_str!("../../../../action/examples/saltwind-watch.json"),
            include_str!("../../../../action/examples/the-last-bell.json"),
        ] {
            let source: Value = serde_json::from_str(json).unwrap();
            let book = source.get("campaign").unwrap_or(&source);
            let mut check = |id: &str, row: &Value| {
                let name = row["title"].as_str().unwrap();
                let message = title(id, name);
                assert!(!matches!(message, M::Literal(_)), "{id}: {name}");
                for tag in M::LANGUAGES {
                    assert!(!message.render(tag).is_empty());
                }
                assert!(checked.insert((id.to_owned(), name.to_owned())));
                assert_eq!(title(id, "Custom!").render("de"), "Custom!");
            };
            check("", book);
            for chapter in book["chapters"].as_array().unwrap() {
                check(chapter["id"].as_str().unwrap(), chapter);
            }
        }
        assert_eq!(checked.len(), TITLES.len());
        assert_eq!(site_name("gate").render("ja"), "門");
        assert_eq!(site_name("new-place").render("ja"), "new-place");
    }
}
