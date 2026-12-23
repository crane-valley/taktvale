use std::{
    net::TcpListener,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(super) fn listener() -> TcpListener {
    use std::io::ErrorKind;

    // A stopped peer still owns its address for the rest of the test. Binding
    // port zero can hand it to a parallel fleet before the peer restarts.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    const BASE: usize = 16_384;
    const COUNT: usize = 16_384;
    let start = std::process::id() as usize % COUNT;
    for _ in 0..256 {
        let offset = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!(offset < COUNT, "Exhausted test addresses");
        // An odd stride visits each slot once and skips contiguous exclusions.
        let port = (BASE + (start + 257 * offset) % COUNT) as u16;
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(socket) => return socket,
            Err(e) if matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => {}
            Err(e) => panic!("Cannot reserve a voter address: {e}"),
        }
    }
    panic!("No available voter address")
}
