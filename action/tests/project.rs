use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use taktvale_expedition::{
    frontier::{self, Journal, Mission},
    host::{Log, Placement, Recording},
};
use taktvale_host::{
    project::*,
    publication::{
        Reader,
        faults::{self, contents},
    },
};
use taktvale_settlement::{
    self as camp, Input, Key, Plan,
    host::{Store, Village, found},
};
use taktvale_space::{Position as Point, WorldAnchor, WorldTick};

const WORLD: &str = "world.tvw";

fn request<'a>(
    root: &'a Path,
    from: u32,
    revision: &'a str,
    approval: Option<&'a str>,
) -> Request<'a> {
    Request {
        root,
        from,
        revision,
        approval,
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "taktvale-project-{}-{}-\u{5ddd}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn expedition(end: u32, first: u64) -> Recording {
    let mut log = Journal::new(Mission::read(frontier::SAMPLE.as_bytes()).unwrap()).unwrap();
    for _ in 0..end {
        log.step(log.game().scripted()).unwrap();
    }
    Recording::capture(
        log,
        Some(Placement {
            anchor: WorldAnchor::new(Point::new([-1, 0, 4_096_000_000]).unwrap()),
            first_tick: WorldTick(first),
        }),
    )
    .unwrap()
}

fn plan(stop: usize) -> Plan {
    let mut p = Plan::read(camp::SAMPLE.as_bytes()).unwrap();
    p.inputs.truncate(stop);
    p
}

fn create_camp(path: &Path, stop: usize) {
    let p = plan(stop);
    let mut store = found(&p.map).unwrap().create(path).unwrap();
    store.run_plan(&p, stop).unwrap();
}

fn create_journey(path: &Path, end: u32) {
    drop(expedition(end, 9).restore().unwrap().create(path).unwrap());
}

fn project(target: &dyn Target, root: &Path, from: u32, approval: Option<&str>) -> Report {
    target
        .project(request(root, from, "source", approval))
        .unwrap()
}

fn refusal(report: Report) -> &'static str {
    match report {
        Report::Refused { reason, .. } => reason,
        other => panic!("{other:?}"),
    }
}

fn preview(target: &dyn Target, path: &Path, from: u32) -> (Position, Position, Value, String) {
    let before = contents(path);
    let report = project(target, path, from, None);
    assert_eq!(contents(path), before);
    match report {
        Report::Ready {
            selected,
            target,
            effects,
            approval,
        } => (selected, target, effects, approval),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_interrupted_write_leaves_the_old_or_the_new_history() {
    for (file, stage) in [
        (WORLD, "partial"),
        (WORLD, "flushed"),
        (WORLD, "verified"),
        (WORLD, "replaced"),
        ("project", "readback"),
    ] {
        let tmp = Scratch::new();
        let [camp, journey] = ["camp", "journey"].map(|name| tmp.path(name));
        create_camp(&camp, 35);
        create_journey(&journey, 1);
        let cases: [(&dyn Target, &Path, u32); 2] =
            [(&plan(36), &camp, 35), (&expedition(6, 9), &journey, 1)];
        for (target, root, from) in cases {
            let (old, new, effects, id) = preview(target, root, from);
            faults::install(file, stage, None);
            let report = project(target, root, from, Some(&id));
            let reason = "storage_full";
            assert_eq!(report, Report::Uncertain { reason }, "{file} {stage}");
            if matches!(stage, "replaced" | "readback") {
                let report = project(target, root, from, None);
                assert_eq!(report, Report::Selected { selected: new });
                continue;
            }
            let again = preview(target, root, from);
            assert_eq!(
                (&again.0, &again.1, &again.2, &again.3),
                (&old, &new, &effects, &id)
            );
            let selected = new;
            let report = project(target, root, from, Some(&id));
            assert_eq!(report, Report::Applied { selected, effects });
        }
    }
}

#[test]
fn a_placed_expedition_reaches_the_last_tick_of_its_world() {
    let tmp = Scratch::new();
    let root = tmp.path("world");
    let first = u64::MAX - 12;
    let start = expedition(3, first).restore().unwrap();
    drop(start.create(&root).unwrap());
    let tape = expedition(12, first);
    let (selected, target, effects, id) = preview(&tape, &root, 3);
    assert_eq!((selected.boundary, target.boundary), (3, 12));
    assert_eq!(effects, json!({"turns":9}));
    assert_eq!(
        target.native["placement"]["world_tick"],
        u64::MAX.to_string()
    );
    assert!(matches!(
        project(&tape, &root, 3, Some(&id)),
        Report::Applied { .. }
    ));
    let stored = Log::open(&root).unwrap();
    assert_eq!(stored.world().recording().unwrap(), tape);
    assert_eq!(target.tip, stored.tip());
    assert_eq!(target.state, tape.local().state);
    assert_eq!(target.trace.as_ref(), Some(&tape.local().trace));
}

#[test]
fn a_repeated_acknowledgement_shows_as_another_history() {
    let tmp = Scratch::new();
    let root = tmp.path("camp");
    create_camp(&root, 35);
    let target = plan(36);
    let (selected, end, effects, id) = preview(&target, &root, 35);
    assert_eq!(
        effects,
        json!({"acknowledgements":[{"index":35,"key":[1,1,1]}],"statuses":["acknowledged"]})
    );
    let mut wrong = target.clone();
    wrong.inputs[0] = Input::Advance(1);
    let before = contents(&root);
    assert_eq!(
        refusal(project(&wrong, &root, 35, None)),
        "history_mismatch"
    );
    let partial = project(&plan(40), &root, 0, None);
    assert_eq!(partial, Report::Partial { selected });
    assert_eq!(refusal(project(&target, &root, 36, None)), "before_start");
    assert_eq!(contents(&root), before);
    assert!(matches!(
        project(&target, &root, 35, Some(&id)),
        Report::Applied { .. }
    ));
    assert_eq!(
        refusal(project(&target, &root, 35, Some(&id))),
        "stale_position"
    );

    let mut store = Store::open(&root).unwrap();
    assert_eq!(store.tip(), end.tip);
    let reply = store.step(&store.tip(), target.inputs[35]).unwrap();
    assert_eq!(reply.status, camp::Status::Acknowledged);
    assert_eq!(store.camp().digest(), end.state);
    assert_ne!(store.tip(), end.tip);
    drop(store);
    assert_eq!(refusal(project(&target, &root, 35, None)), "past_target");
}

#[test]
fn a_wrong_acknowledgement_refuses_the_whole_target() {
    let tmp = Scratch::new();
    let world = tmp.path("world");
    create_camp(&world, 0);
    let before = contents(&world);
    let mut p = plan(3);
    let (.., approval) = preview(&p, &world, 0);
    p.inputs.push(Input::Ack(Key(1, 1, 2)));
    for grant in [None, Some(&approval[..])] {
        assert_eq!(
            refusal(project(&p, &world, 0, grant)),
            "invalid_acknowledgement"
        );
    }
    assert_eq!(contents(&world), before);
}

#[test]
fn an_approval_and_a_lock_belong_to_one_store() {
    let tmp = Scratch::new();
    let [a, b] = ["a", "b"].map(|name| tmp.path(name));
    for path in [&a, &b] {
        create_journey(path, 1);
    }
    let target = expedition(6, 9);
    let (.., grant) = preview(&target, &a, 1);
    let before = contents(&b);
    let short = project(&expedition(0, 9), &b, 0, None);
    assert_eq!(refusal(short), "past_target");
    let foreign = project(&target, &b, 1, Some(&grant));
    assert_eq!(refusal(foreign), "approval_mismatch");
    let edited = target.project(request(&a, 1, "edited", Some(&grant)));
    assert_eq!(refusal(edited.unwrap()), "approval_mismatch");
    let elsewhere = project(&expedition(6, 10), &b, 1, None);
    assert_eq!(refusal(elsewhere), "start_mismatch");
    let native = Log::open(&b).unwrap();
    for permission in [None, Some(&grant[..])] {
        assert_eq!(
            target.project(request(&b, 1, "source", permission)),
            Err(Failure::Store("store_busy"))
        );
    }
    drop(native);
    let shared = Reader::shared(&b).unwrap();
    assert!(Log::open(&b).is_err());
    preview(&target, &b, 1);
    drop(shared);
    assert_eq!(contents(&b), before);
    fs::write(b.join(WORLD), b"short").unwrap();
    let damaged = contents(&b);
    for permission in [None, Some(&grant[..])] {
        assert_eq!(
            target.project(request(&b, 1, "source", permission)),
            Err(Failure::Store("store_invalid"))
        );
    }
    assert_eq!(contents(&b), damaged);
}

// The workflow holds stdin open until it kills this test process at the
// publication barrier. An abandoned run must not leave the writer locked.
fn workflow_writer() {
    use std::io;
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    thread::spawn(|| {
        let _ = io::stdin().read_line(&mut String::new());
        std::process::exit(1);
    });
    let grant: Value = serde_json::from_str(&line).unwrap();
    let req = request(
        Path::new("world"),
        grant["from"].as_u64().unwrap().try_into().unwrap(),
        grant["revision"].as_str().unwrap(),
        Some(grant["approval"].as_str().unwrap()),
    );
    let through = grant["through"].as_u64().unwrap();
    let data = fs::read("common.json").unwrap();
    let signal = Some(PathBuf::from("paused"));
    let mut plan = Plan::read(&data).unwrap();
    assert_eq!(grant["game"], "alder-reach");
    assert!(req.from > 0 && through < plan.inputs.len() as u64);
    assert_eq!(through, u64::from(req.from) + 1);
    assert!(matches!(plan.inputs[req.from as usize], Input::Ack(_)));
    plan.inputs.truncate(through as usize);
    faults::install(WORLD, "replaced", signal);
    let result = plan.project(req);
    panic!("Expected an interrupted write, got {result:?}");
}

#[test]
fn paused_write() {
    if env::var_os("TAKTVALE_PROJECT_WORKFLOW").is_some() {
        return workflow_writer();
    }
    let Some(dir) = env::var_os("TAKTVALE_PROJECT_TEST") else {
        return;
    };
    let root = Path::new(&dir);
    let stage = env::var("TAKTVALE_PROJECT_STAGE").unwrap();
    let target = expedition(6, 9);
    let (.., id) = preview(&target, root, 1);
    faults::install(WORLD, &stage, Some(root.join("paused")));
    project(&target, root, 1, Some(&id));
    panic!("Expected an interrupted write");
}

#[test]
fn a_killed_writer_leaves_its_lock_and_one_whole_history() {
    let target = expedition(6, 9);
    for (stage, end) in [("verified", 1), ("replaced", 6)] {
        let tmp = Scratch::new();
        let dir = tmp.path("store");
        create_journey(&dir, 1);
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["--exact", "paused_write"])
            .env("TAKTVALE_PROJECT_TEST", &dir)
            .env("TAKTVALE_PROJECT_STAGE", stage)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !dir.join("paused").exists() {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("Project writer exited early {status}");
            }
            if start.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Writer did not reach {stage}");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let busy = target.project(request(&dir, 1, "source", None));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(busy, Err(Failure::Store("store_busy")));
        let boundary = match project(&target, &dir, 1, None) {
            Report::Ready { selected, .. } | Report::Selected { selected } => selected.boundary,
            other => panic!("{other:?}"),
        };
        assert_eq!(boundary, end);
    }
}

#[cfg(unix)]
#[test]
fn recovery_rejects_symlinked_roots_locks_and_worlds() {
    use std::os::unix::fs::symlink;
    let tmp = Scratch::new();
    let path = tmp.path("world");
    let link = tmp.path("alias");
    create_journey(&path, 1);
    let tape = expedition(6, 9);
    let (.., id) = preview(&tape, &path, 1);
    let denied = |dir: &Path| {
        for approval in [None, Some(id.as_str())] {
            let error = tape
                .project(request(dir, 1, "source", approval))
                .unwrap_err();
            assert_eq!(error, Failure::Store("store_denied"));
        }
    };
    let before = contents(&path);
    symlink(&path, &link).unwrap();
    denied(&link);
    for name in ["writer.lock", WORLD] {
        let original = path.join(name);
        let moved = tmp.path(name);
        fs::rename(&original, &moved).unwrap();
        symlink(&moved, &original).unwrap();
        denied(&path);
        fs::remove_file(&original).unwrap();
        fs::rename(&moved, &original).unwrap();
    }
    assert_eq!(before, contents(&path));
}

#[test]
fn reject_bad_sources_before_accessing_the_store() {
    let tmp = Scratch::new();
    let root = tmp.path("absent");
    let mut p = plan(1);
    p.inputs = vec![Input::Advance(1); camp::MAX_ACTIONS + 1];
    assert_eq!(
        p.project(request(&root, 0, "source", None)),
        Err(Failure::Source("camp_limit"))
    );
    assert!(!root.exists());
}
