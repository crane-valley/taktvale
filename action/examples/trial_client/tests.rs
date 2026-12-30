use super::*;

fn batch(name: &str) -> Value {
    json!({"tools":[{"name":name,"inputSchema":{"type":"object"}}]})
}

#[test]
fn discovery_follows_opaque_cursors_and_preserves_order() {
    let mut first = batch("z");
    first["nextCursor"] = json!("?next/1");
    let mut pages = [
        (json!({}), first),
        (json!({"cursor":"?next/1"}), batch("a")),
    ]
    .into_iter();
    let full = discover(|params| {
        let (wanted, page) = pages.next().unwrap();
        assert_eq!(params, wanted);
        Ok(page)
    })
    .unwrap();
    assert_eq!(
        full["tools"],
        json!([batch("z")["tools"][0], batch("a")["tools"][0]])
    );
    assert_eq!(discover(|_| Ok(batch("one"))).unwrap(), batch("one"));
}

#[test]
fn discovery_never_publishes_a_partial_catalog() {
    let mut page = batch("one");
    page["nextCursor"] = json!("a");
    for tail in [
        batch("one"),
        json!(false),
        json!({}),
        json!({"tools":[],"nextCursor":false}),
        json!({"tools":[],"nextCursor":"a"}),
        json!({"tools":[],"nextCursor":"x".repeat(1025)}),
        json!({"tools":[{"name":"truncated"}]}),
    ] {
        let mut pages = [page.clone(), tail].into_iter();
        assert!(discover(|_| Ok(pages.next().unwrap())).is_err());
    }
    assert!(
        discover(|params| if params.get("cursor").is_none() {
            Ok(page.clone())
        } else {
            Err("Stale cursor".into())
        })
        .is_err()
    );
    let mut cursor = 0;
    assert!(
        discover(|_| {
            cursor += 1;
            Ok(json!({"tools":[],"nextCursor":cursor.to_string()}))
        })
        .is_err()
    );
    assert!(discover(|_| Ok(batch(&"x".repeat(MAX_FRAME)))).is_err());
}

#[test]
fn responses_require_complete_bounded_frames_and_matching_ids() {
    let valid = json!({"jsonrpc":"2.0","result":batch("one"),"id":3}).to_string();
    assert!(read(&mut valid.as_bytes(), 3).is_err());
    for mixed in [
        r#"{"jsonrpc":"2.0","id":3,"result":{},"error":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"id":3,"result":{}}"#,
    ] {
        assert!(read(&mut format!("{mixed}\n").as_bytes(), 3).is_err());
    }
    assert!(read(&mut format!("{valid}\n").as_bytes(), 4).is_err());
    assert!(
        read(
            &mut format!("{valid}{}\n", " ".repeat(MAX_FRAME)).as_bytes(),
            3
        )
        .is_err()
    );
    assert!(
        read(
            &mut b"{\"jsonrpc\":\"2.0\",\"id\":3,\"error\":{\"code\":-32602}}\n".as_slice(),
            3
        )
        .is_err()
    );
}

#[test]
fn server_errors_preserve_the_code_and_only_a_bounded_escaped_message() {
    let reply = json!({"jsonrpc":"2.0","id":3,"error":{"code":-32602,
        "message":format!("Unknown tool\n{}tail", "x".repeat(300)),"data":"private"}});
    let error = read(&mut format!("{reply}\n").as_bytes(), 3)
        .unwrap_err()
        .to_string();
    assert!(error.contains("-32602"));
    assert!(error.contains("Unknown tool\\n"));
    assert!(!error.contains(['\n', '\r']));
    assert!(!error.contains("tail"));
    assert!(!error.contains("private"));
}

#[test]
fn result_offsets_are_bytes_and_revision_is_verified() {
    use sha2::{Digest, Sha256};
    let wanted = json!({"api":1,"status":"failed","details":"été"});
    let text = wanted.to_string();
    let split = text.find('é').unwrap() + 'é'.len_utf8();
    let revision = format!("{:x}", Sha256::digest(text.as_bytes()));
    let first = json!({"api":1,"status":"failed","page":{"revision":revision,"offset":0,
        "total_bytes":text.len(),"truncated":true,"next_offset":split,"json":&text[..split]}});
    let last = json!({"api":1,"status":"failed","page":{"revision":revision,"offset":split,
        "total_bytes":text.len(),"truncated":false,"next_offset":null,"json":&text[split..]}});
    assert_eq!(
        assemble(first.clone(), |params| {
            assert_eq!(params, json!({"revision":revision,"offset":split}));
            Ok(last.clone())
        })
        .unwrap(),
        wanted
    );
    for (key, bad) in [
        ("revision", json!("old")),
        ("offset", json!(0)),
        ("json", json!("!!")),
        ("total_bytes", json!(1)),
        ("truncated", json!(true)),
    ] {
        let mut changed = last.clone();
        changed["page"][key] = bad;
        assert!(assemble(first.clone(), |_| Ok(changed.clone())).is_err());
    }
}
