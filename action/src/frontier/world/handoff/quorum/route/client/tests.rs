use super::*;
use std::net::TcpListener;

#[test]
fn a_client_cannot_move_back_to_an_older_learned_prefix() {
    let cluster = "c".repeat(64);
    let mut client = RegionClient::new(&cluster, [1, 2, 3]).unwrap();
    let seed = Position {
        head: cluster,
        slots: 0,
        owner: Member::A,
    };
    let next = Position {
        head: "1".repeat(64),
        slots: 1,
        owner: Member::B,
    };
    assert!(client.current(&seed));
    client.observed = Some(next.clone());
    assert!(client.current(&next));
    assert!(!client.current(&seed));
    assert!(!client.current(&Position {
        owner: Member::C,
        ..next.clone()
    }));
    assert!(!client.current(&Position {
        head: "2".repeat(64),
        ..next.clone()
    }));
    assert!(
        client
            .receipt(&json!("bad"), &next, &Request::Status)
            .is_none()
    );
    assert!(
        client
            .receipt(
                &json!({"local":{"member":"b","cluster":client.cluster,
        "owner":"a","slots":0,"head":seed.head}}),
                &next,
                &Request::Status
            )
            .is_none()
    );
}

#[cfg(feature = "region-tls")]
#[test]
fn region_tls_receipts_bind_the_identity_input_and_decision() {
    use super::super::super::{provision_players, tests::Scratch};
    let scratch = Scratch::new();
    let keys = scratch.0.join("identities");
    let cluster = "e".repeat(64);
    provision_players(&keys, &cluster).unwrap();
    let client = RegionClient::authenticated(&cluster, [1, 2, 3], &keys.join("player-4")).unwrap();
    let at = Position {
        head: "a".repeat(64),
        slots: 1,
        owner: Member::A,
    };
    let request = Request::Input {
        head: at.head.clone(),
        seat: 1,
        code: 14,
    };
    let mut result = json!({
        "local":{"cluster":cluster,"member":"a","owner":"a","head":at.head,"slots":1,
            "profile":"players","player":"player-4","grant":{"role":"player","seat":1,"export":false}},
        "input":{"head":at.head,"seat":1,"code":14},
        "applied":false,"outcome":"pending"
    });
    let valid = |v: &Value| client.receipt(v, &at, &request).is_some();
    assert!(valid(&result));
    result["applied"] = json!(true);
    assert!(!valid(&result));
    result["outcome"] = json!("committed");
    result["head"] = json!("b".repeat(64));
    assert!(!valid(&result));
    result["local"]["slots"] = json!(2);
    assert!(!valid(&result));
    result["local"]["head"] = result["head"].clone();
    assert!(valid(&result));
    result["outcome"] = json!("duplicate");
    assert!(valid(&result));
    for (pointer, value) in [
        ("/local/player", json!("player-1")),
        ("/input/code", json!(1)),
        ("/input/seat", json!(0)),
        ("/local/grant/seat", json!(0)),
        ("/head", json!(at.head)),
    ] {
        let mut changed = result.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert!(!valid(&changed));
    }
}

#[test]
fn an_unreachable_pair_does_not_fabricate_a_receipt() {
    let held: [_; 3] = std::array::from_fn(|_| TcpListener::bind(address(0)).unwrap());
    let mut client = RegionClient::new(
        &"d".repeat(64),
        held.each_ref().map(|l| l.local_addr().unwrap().port()),
    )
    .unwrap();
    let input = Request::Propose {
        head: client.cluster.clone(),
        change: Change::Step([4; 4]),
    };
    let error = client.send(input, Duration::from_millis(80)).unwrap_err();
    assert_eq!(error.to_string(), "no_route");
    assert!(client.last.is_none() && client.observed.is_none());
    assert_eq!(client.switches, 0);
    assert_eq!(
        client.request(&[b' '; 4097]).unwrap_err().to_string(),
        "command_limit"
    );
}
