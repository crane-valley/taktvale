use super::*;

fn worker<R: FnMut(&mut [[f32; 2]])>(render: R) -> Worker<R> {
    Worker {
        render,
        shared: Default::default(),
        stop: Arc::new(Event::lasting().unwrap()),
        changed: Arc::new(Event::once().unwrap()),
        clock: 0,
        gain: 0.,
        on: false,
    }
}

#[test]
fn time_goes_on_without_an_output() {
    let mut worker = worker(|_| {});
    let shared = worker.shared.clone();
    assert_eq!(shared.heard(), 0);
    worker.unheard(Duration::from_millis(300));
    let (heard, due) = (shared.heard(), shared.due());
    assert!(heard > u64::from(RATE) / 5, "{heard}");
    assert!(heard <= worker.clock && due <= shared.passed());
}

#[test]
fn hours_of_sleep_are_not_made_up_for() {
    let mut frames = 0;
    let mut worker = worker(|out| frames += out.len());
    worker.unheard(Duration::from_millis(50));
    let shared = worker.shared.clone();
    let before = shared.heard();
    shared.lead.fetch_add(3600 * i64::from(RATE), Relaxed);
    let woken = shared.heard();
    assert!((before..=worker.clock).contains(&woken));
    worker.unheard(Duration::from_millis(50));
    let heard = shared.heard();
    assert!(heard >= woken && heard < woken + 2 * GAP);
    drop(worker);
    assert!(frames < 2 * GAP as usize);
}

#[test]
fn the_time_heard_never_goes_back() {
    let shared = Shared::default();
    shared.zero.set(Instant::now()).unwrap();
    shared.limit.store(1_000_000, Relaxed);
    shared.meet(500_000);
    let before = shared.heard();
    assert!(before >= 500_000);
    shared.meet(400_000);
    assert!(shared.heard() >= before);
    shared.meet(before + 100);
    let after = shared.heard();
    assert!(after < before + u64::from(RATE), "{before} {after}");
}

#[test]
fn an_output_starts_and_ends_softly_and_never_too_loud() {
    let mut worker = worker(|out| out.fill([2., f32::NAN]));
    let mut out = [[0.; 2]; FADE as usize + 1];
    worker.on = true;
    worker.make(&mut out);
    assert!(out.is_sorted_by_key(|v| v[0]));
    assert!(out[0][0] < 0.01 && out[FADE as usize] == [1., 0.]);
    worker.on = false;
    worker.make(&mut out);
    assert!(out.iter().rev().is_sorted_by_key(|v| v[0]));
    assert_eq!(out[FADE as usize], [0.; 2]);
}

#[test]
#[ignore = "needs an audio output"]
fn a_new_output_costs_no_time() {
    let mut worker = worker(|_| {});
    let shared = worker.shared.clone();
    let outputs = Outputs::new(worker.changed.clone()).unwrap();
    let (changed, done) = (worker.changed.clone(), Arc::new(AtomicBool::new(false)));
    let ended = done.clone();
    let watch = thread::spawn(move || {
        thread::sleep(Duration::from_secs(1));
        let lead = || shared.heard() as i64 - shared.passed();
        let (before, mut worst) = (lead(), 0);
        for turn in 0..300 {
            if turn % 100 == 0 {
                changed.set()
            }
            thread::sleep(STEP);
            worst = worst.max((lead() - before).abs())
        }
        ended.store(true, Relaxed);
        changed.set();
        let [opened, missed, delay] =
            [&shared.opened, &shared.missed, &shared.delay].map(|v| v.load(Relaxed));
        println!("opened {opened}, missed {missed}, delay {delay}, time moved {worst}");
        assert_eq!((opened, missed), (4, 0));
        assert!(worst < i64::from(RATE / 20), "{worst}");
    });
    while !done.load(Relaxed) {
        let device = worker.open(&outputs).unwrap();
        worker.play(&device, |_| true).unwrap()
    }
    watch.join().unwrap();
}
