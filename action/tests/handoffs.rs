//! Verify the inspector against the independent CLI window contract.
use serde_json::{Value, json};
use taktvale_action::crossing::{
    CEDAR, FROSTBANK, HEARTH, SAMPLE,
    ownership::{Operation, PLACEMENT, Schedule, Trial},
};

#[test]
fn index_finds_each_transfer_once_and_keeps_the_original_receipt() {
    for source in [CEDAR, HEARTH, FROSTBANK, SAMPLE] {
        let trial = Trial::read(source.as_bytes(), PLACEMENT).unwrap();
        let end = trial.run(Operation::Run, Schedule::default()).unwrap();
        let start = trial.handoff(0).unwrap();
        assert_eq!(
            start.index.transfers,
            end["state"]["owners"]["transfers"].as_u64().unwrap() as u32
        );
        let mut next = start.index.first;
        let mut previous = None;
        let mut count = 0;
        let mut carried = 0;
        while let Some(at) = next {
            let seen = trial.handoff(at).unwrap();
            assert_eq!(seen.index.previous, previous);
            let w = trial
                .run(
                    Operation::Trace {
                        first: at,
                        count: 1,
                    },
                    Schedule::default(),
                )
                .unwrap();
            assert_eq!(seen.before.tip, w["before"]["tip"]);
            assert_eq!(seen.after.tip, w["state"]["tip"]);
            assert_eq!(seen.crossing_trace, w["turns"][0]["crossing_trace"]);
            assert_eq!(json!(seen.commands), w["turns"][0]["turn"]["commands"]);
            assert_eq!(
                json!(seen.before.residents),
                w["before"]["owners"]["residents"]
            );
            assert_eq!(
                json!(seen.after.residents),
                w["state"]["owners"]["residents"]
            );
            let moved = w["turns"][0]["moves"].as_array().unwrap();
            let ids = moved
                .iter()
                .map(|v| v["entity"].as_u64().unwrap() as u8)
                .collect::<Vec<_>>();
            assert_eq!(seen.moved, ids);
            for m in moved {
                count += 1;
                if !m["to"]["bundle"].is_null() {
                    carried += 1;
                    if carried == 1 {
                        assert_eq!(seen.index.first_loaded, Some(at));
                    }
                }
            }
            previous = Some(at);
            next = seen.index.next;
            assert!(next.is_none_or(|n| n > at && n < seen.end));
        }
        assert_eq!(count, start.index.transfers);
        assert_eq!(carried, start.index.loaded_transfers);
        assert!(trial.handoff(trial.available()).is_err());
    }
}

#[test]
fn the_document_requires_named_fields_and_a_single_source() {
    let plan: Value = serde_json::from_str(CEDAR).unwrap();
    let placement: Value = serde_json::from_slice(PLACEMENT).unwrap();
    let source = json!({"placement":placement,"recording":plan});
    let b = serde_json::to_vec(&source).unwrap();
    assert!(Trial::read_handoff(&b).is_ok());
    for (field, bad) in [
        ("/placement/first_tick", json!(123)),
        ("/placement/cell_metres", json!(3)),
        ("/placement/anchor", json!([[0, 0, 0], [0, 0, 0]])),
        ("/recording/orders/0", json!([1, 8, "fell"])),
        ("/recording", json!(null)),
    ] {
        let mut input = source.clone();
        *input.pointer_mut(field).unwrap() = bad;
        assert!(
            Trial::read_handoff(&serde_json::to_vec(&input).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut input = source;
    input["path"] = json!("owners.json");
    assert!(Trial::read_handoff(&serde_json::to_vec(&input).unwrap()).is_err());
}
