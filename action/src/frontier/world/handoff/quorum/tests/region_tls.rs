use super::super::transport::{Endpoint, Transport};
use super::*;
use crate::party::address;
use serde_json::Value;
use std::net::TcpStream;

mod certificates;
mod players;
mod voters;

const WAIT: Duration = Duration::from_secs(3);

fn rpc(sender: &Transport, port: u16, target: Member, message: &Value) -> Result<Value> {
    let end = Instant::now() + WAIT;
    let mut channel = sender.connect(TcpStream::connect(address(port))?, target, end)?;
    channel.request(message, 8192, end)?;
    channel.read(1 << 20)
}

#[test]
fn role_cluster_key_and_issuer_must_match_before_opening_a_listener() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("keys");
    let cluster = "1".repeat(64);
    let second = scratch.0.join("other");
    assert!(provision_tls(&dir, "short").is_err());
    assert!(!dir.exists());
    provision_tls(&dir, &cluster).unwrap();
    assert!(provision_tls(&dir, &cluster).is_err());
    provision_tls(&second, &cluster).unwrap();
    let a = dir.join("a");
    let key = a.join("region-key.pk8");
    let load = || Transport::load(&a, &cluster, Some(Member::A));
    assert!(load().is_ok());
    assert!(Transport::load(&a, &cluster, None).is_err());
    assert!(Transport::load(&a, &cluster, Some(Member::B)).is_err());
    assert!(Transport::load(&a, &"2".repeat(64), Some(Member::A)).is_err());
    assert!(Transport::load(&dir.join("client-1"), &cluster, Some(Member::A)).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o077, 0);
        fs::set_permissions(&key, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(load().is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::copy(second.join("a/authority.der"), a.join("authority.der")).unwrap();
    assert!(load().is_err());
    fs::copy(dir.join("b/authority.der"), a.join("authority.der")).unwrap();
    assert!(load().is_ok());
    fs::copy(dir.join("b/region-key.pk8"), &key).unwrap();
    assert!(load().is_err());
    fs::remove_file(key).unwrap();
    assert!(load().is_err());
}

#[test]
fn a_busy_client_port_cannot_undo_the_tls_requirement() -> Result<()> {
    let scratch = Scratch::new();
    let cluster = scratch.create(Member::A).cluster;
    let keys = scratch.0.join("keys");
    provision_tls(&keys, &cluster)?;
    let dir = scratch.0.join("A");
    let record = dir.join("voter.json");
    let original = fs::read(&record)?;
    let ([a, b, c, client], [voter, _, _, occupied]) = reserve();
    drop(voter);
    let start = |tls: Option<&Path>| {
        let mut output = Vec::new();
        let options = ServeOptions {
            auto_failover: true,
            client: Some((client, &cluster)),
            tls,
        };
        let result = serve_with(
            &dir,
            "a",
            GROUP,
            [a, b, c],
            options,
            io::empty(),
            &mut output,
        );
        assert!(output.is_empty());
        result.unwrap_err()
    };
    let wrong = start(Some(&keys.join("b")));
    assert_eq!(wrong.to_string(), "wrong_region_role");
    assert_eq!(fs::read(&record)?, original);
    let busy = start(Some(&keys.join("a")));
    assert!(matches!(
        busy.kind(),
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
    ));
    drop(TcpListener::bind(address(a))?);
    drop(occupied);
    let protected = fs::read(&record)?;
    assert_ne!(protected, original);
    assert_eq!(start(None).to_string(), "region_tls_required");
    assert_eq!(fs::read(&record)?, protected);
    Ok(())
}

#[test]
fn only_the_authenticated_sender_can_use_each_rpc() -> Result<()> {
    let scratch = Scratch::new();
    let replica = scratch.create(Member::A);
    let cluster = replica.cluster.clone();
    let keys = scratch.0.join("keys");
    provision_tls(&keys, &cluster)?;
    let other_keys = scratch.0.join("separate-authority");
    provision_tls(&other_keys, &cluster)?;
    let other = Transport::load(&other_keys.join("client-1"), &cluster, None)?;
    let peer = Transport::load(&keys.join("b"), &cluster, Some(Member::B))?;
    let input = Transport::load(&keys.join("client-1"), &cluster, None)?;
    let ([voter, b, c, client], [voter_in, _, _, client_in]) = reserve();
    let node = Network::open(Member::A, [voter, b, c], replica, Some(&keys.join("a")))?;
    let build = env!("ACTION_SOURCE");
    let probe = json!({"from":"b","to":"a","cluster":cluster,"build":build,"body":"Probe"});
    let locate = json!({"version":1,"member":"a","cluster":cluster,"build":build,"body":"Locate"});
    node.listen(voter_in, || {
        node.listen_at(client_in, Network::client_request, || {
            let mut forged = probe.clone();
            forged["from"] = json!("c");
            assert!(rpc(&peer, voter, Member::A, &forged).is_err());
            assert!(rpc(&peer, client, Member::A, &locate).is_err());
            assert!(rpc(&input, voter, Member::A, &probe).is_err());
            assert!(rpc(&other, client, Member::A, &locate).is_err());
            assert!(rpc(&input, client, Member::B, &locate).is_err());
            assert!(rpc(&peer, voter, Member::B, &probe).is_err());
            assert!(rpc(&Transport::Loopback, voter, Member::A, &probe).is_err());
            assert!(rpc(&Transport::Loopback, client, Member::A, &locate).is_err());
            assert_eq!(
                rpc(&peer, voter, Member::A, &probe)?["body"]["Pulse"]["head"],
                cluster
            );
            assert_eq!(
                rpc(&input, client, Member::A, &locate)?["body"]["Here"]["head"],
                cluster
            );
            assert_eq!(node.local()?.len(), 0);
            Ok(())
        })
    })
}

// A transparent byte relay observes both directions, including the handshake.
// Run a plaintext control to check the relay actually sees the test payloads.
fn record(mut from: &TcpStream, mut to: &TcpStream) -> Vec<u8> {
    use std::io::{Read, Write};
    from.set_read_timeout(Some(WAIT)).unwrap();
    to.set_write_timeout(Some(WAIT)).unwrap();
    let mut seen = Vec::new();
    let mut buf = [0; 8192];
    while let Ok(n) = from.read(&mut buf) {
        if n == 0 {
            break;
        }
        seen.extend_from_slice(&buf[..n]);
        if to.write_all(&buf[..n]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(std::net::Shutdown::Write);
    seen
}

fn capture(sender: &Transport, server: &Transport, endpoint: Endpoint, plaintext: bool) {
    let listener = TcpListener::bind(address(0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let request = "regional input sample 24587".repeat(5);
    let response = "regional checkpoint sample 67183".repeat(3000);
    let (sent, returned) = thread::scope(|scope| {
        let client = scope.spawn(|| rpc(sender, port, Member::A, &json!(request)));
        let (left, _) = listener.accept().unwrap();
        let right = TcpStream::connect(address(port)).unwrap();
        let (dest, _) = listener.accept().unwrap();
        thread::scope(|relay| {
            let sent = relay.spawn(|| record(&left, &right));
            let returned = relay.spawn(|| record(&right, &left));
            let mut connection = server.accept(dest, endpoint).unwrap();
            assert_eq!(connection.read::<String>(8192).unwrap(), request);
            connection.reply(&response, 1 << 20).unwrap();
            drop(connection);
            assert_eq!(client.join().unwrap().unwrap(), response);
            (sent.join().unwrap(), returned.join().unwrap())
        })
    });
    for (wire, marker) in [(sent, &request), (returned, &response)] {
        assert!(wire.len() >= marker.len());
        assert_eq!(
            wire.windows(48).any(|w| w == &marker.as_bytes()[..48]),
            plaintext
        );
    }
}

#[test]
fn both_directions_and_both_listeners_protect_application_bytes() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("keys");
    let cluster = "9".repeat(64);
    provision_tls(&dir, &cluster).unwrap();
    let server = Transport::load(&dir.join("a"), &cluster, Some(Member::A)).unwrap();
    let peer = Transport::load(&dir.join("b"), &cluster, Some(Member::B)).unwrap();
    let client = Transport::load(&dir.join("client-2"), &cluster, None).unwrap();
    capture(
        &Transport::Loopback,
        &Transport::Loopback,
        Endpoint::Voter,
        true,
    );
    capture(&peer, &server, Endpoint::Voter, false);
    capture(&client, &server, Endpoint::Client, false);
}
