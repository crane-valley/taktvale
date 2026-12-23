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
