use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use taktvale_expedition::frontier::{
    self, Journal, Mission,
    crew::{Log, Placement, Recording},
};
use taktvale_host::{
    project::*,
    publication::{
        Reader,
        faults::{self, Contents, contents},
    },
};
use taktvale_settlement::{self as camp, Input, Key, Plan, store::Store};
use taktvale_space::{Position as Point, WorldAnchor, WorldTick};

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
    Store::create(path, p.map.clone())
        .unwrap()
        .run_plan(&p, stop)
        .unwrap();
}

fn checked_prefix(write: impl Fn(&Path)) -> Contents {
    let seed = Scratch::new();
    let [native, shared] = ["native", "shared"].map(|name| seed.path(name));
    write(&native);
    write(&shared);
    let prefix = contents(&native);
    assert_eq!(prefix, contents(&shared));
    prefix
}

static BEFORE_CHECKPOINT: LazyLock<Contents> =
    LazyLock::new(|| checked_prefix(|path| create_camp(path, 31)));
static BEFORE_DELIVERY: LazyLock<Contents> =
    LazyLock::new(|| checked_prefix(|path| create_camp(path, 35)));

fn preview(target: &dyn Target, path: &Path, from: u32) -> (Position, String) {
    let before = contents(path);
    let report = target.project(request(path, from, "source", None)).unwrap();
    assert_eq!(contents(path), before);
    let Report::Ready {
        store: Selection { selected, .. },
        approval,
        ..
    } = report
    else {
        panic!("{report:?}")
    };
    (selected, approval)
}

fn interrupt(target: &dyn Target, path: &Path, from: u32, file: &str, stage: &str) -> Attempt {
    let (_, id) = preview(target, path, from);
    faults::install(file, stage, None);
    let result = target
        .project(request(path, from, "source", Some(&id)))
        .unwrap();
    let Report::Uncertain {
        attempt,
        reason: "storage_full",
    } = result
    else {
        panic!("{file} {stage} {result:?}")
    };
    attempt
}

const STAGES: [&str; 4] = ["partial", "flushed", "verified", "replaced"];

#[test]
fn tape_switch_and_native_append_select_the_same_placed_prefix() {
    let first = u64::MAX - 12;
    let tape = expedition(12, first);
    let prefix = checked_prefix(|path| {
        drop(
            expedition(3, first)
                .restore()
                .unwrap()
                .persist(path)
                .unwrap(),
        );
    });
    for (file, stage) in STAGES
        .map(|stage| ("turns.tvf", stage))
        .into_iter()
        .chain(["partial", "rows", "verified", "selected", "flushed"].map(|stage| ("turn", stage)))
    {
        let tmp = Scratch::new();
        let [native, shared] = ["native", "shared"].map(|name| tmp.path(name));
        for path in [&native, &shared] {
            prefix.restore(path);
        }
        faults::install(file, stage, None);
        assert!(Log::open(&native).unwrap().append_recording(&tape).is_err());
        let attempt = interrupt(&tape, &shared, 3, file, stage);
        assert_eq!(
            (attempt.completed_through, attempt.attempting_through),
            (3, 12)
        );
        assert_eq!(contents(&native), contents(&shared));
        let actual = Log::open(&native).unwrap().recording().unwrap();
        let end = if file == "turn" && matches!(stage, "selected" | "flushed") {
            12
        } else {
            3
        };
        assert_eq!(actual.local().tick, end, "{file} {stage}");
        assert_eq!(actual, expedition(end, first));
        let recovered = tape.project(request(&shared, 3, "source", None)).unwrap();
        let position = match recovered {
            Report::Selected(Selection { selected, .. }) if end == 12 => selected,
            Report::Ready {
                store: Selection { selected, .. },
                ..
            } if end == 3 => selected,
            _ => panic!("{recovered:?}"),
        };
        assert_eq!(position.boundary, u64::from(end));
        assert_eq!(
            position.native["placement"]["world_tick"],
            (first + u64::from(end)).to_string()
        );
        assert_eq!(position.trace.as_ref(), Some(&actual.local().trace));
        assert_eq!(position.state, actual.local().state);
        assert_eq!(position.native["connection_mask"], "not_stored");
        assert_eq!(Log::open(&shared).unwrap().recording().unwrap(), actual);
    }
}

#[test]
fn delta_snapshot_and_head_interruptions_preserve_the_exact_native_selection() {
    let target = plan(32);
    for file in ["change-32.tvc", "checkpoint-1.tvc", "head.tvc"] {
        for stage in STAGES {
            let tmp = Scratch::new();
            let [native, shared] = ["native", "shared"].map(|name| tmp.path(name));
            for path in [&native, &shared] {
                BEFORE_CHECKPOINT.restore(path);
            }
            faults::install(file, stage, None);
            assert!(Store::open(&native).unwrap().run_plan(&target, 32).is_err());
            let attempt = interrupt(&target, &shared, 31, file, stage);
            assert_eq!(
                (attempt.completed_through, attempt.attempting_through),
                (31, 32)
            );
            assert_eq!(contents(&native), contents(&shared));
            let expected = Store::open(&native).unwrap();
            let recovered = target
                .project(request(&shared, 31, "source", None))
                .unwrap();
            let selected = if file == "head.tvc" && stage == "replaced" {
                let Report::Selected(Selection { selected, .. }) = recovered else {
                    panic!("{recovered:?}")
                };
                selected
            } else {
                let Report::Ready {
                    store: Selection { selected, .. },
                    ..
                } = recovered
                else {
                    panic!("{recovered:?}")
                };
                selected
            };
            assert_eq!(selected.boundary, expected.cursor());
            assert_eq!(selected.tip, expected.tip());
            assert_eq!(selected.state, expected.camp().digest());
            assert_eq!(
                Store::open(&shared).unwrap().transfer().unwrap(),
                expected.transfer().unwrap()
            );
        }
    }
}

#[test]
fn only_the_missing_ack_is_approved_after_delivery_and_a_blind_retry_is_detectable() {
    let tmp = Scratch::new();
    let [native, shared] = ["native", "shared"].map(|name| tmp.path(name));
    for path in [&native, &shared] {
        BEFORE_DELIVERY.restore(path);
    }
    let p = plan(36);
    let target = &p;
    let (_, original) = preview(target, &shared, 35);
    faults::install("head.tvc", "delivered", None);
    assert!(Store::open(&native).unwrap().run_plan(&p, 36).is_err());
    interrupt(target, &shared, 35, "head.tvc", "delivered");
    assert_eq!(contents(&native), contents(&shared));
    let (selected, fresh) = preview(target, &shared, 35);
    assert_ne!(original, fresh);
    assert_eq!((selected.boundary, selected.ordinal), (35, 36));
    assert_eq!(
        selected.native["delivered_pending_ack"][0]["request"]["id"],
        serde_json::json!([1, 1, 1])
    );
    let unchanged = contents(&shared);
    let Report::Partial(Selection {
        selected: pending, ..
    }) = plan(35)
        .project(request(&shared, 0, "source", None))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(pending, selected);
    assert!(pending.trace.is_some());
    assert_eq!(pending.phase, "delivered_pending_ack");
    assert!(matches!(
        target
            .project(request(&shared, 35, "source", Some(&original)))
            .unwrap(),
        Report::Refused {
            reason: "approval_mismatch",
            ..
        }
    ));
    let mut wrong = p.clone();
    wrong.inputs[35] = Input::Ack(Key(2, 1, 1));
    assert!(matches!(
        wrong.project(request(&shared, 35, "source", None)).unwrap(),
        Report::Refused {
            reason: "history_mismatch",
            ..
        }
    ));
    assert_eq!(contents(&shared), unchanged);
    let mut expected = Store::open(&native).unwrap();
    expected.run_plan(&p, 36).unwrap();
    let Report::Applied {
        store: Selection {
            selected: after, ..
        },
        effects,
    } = target
        .project(request(&shared, 35, "source", Some(&fresh)))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!((after.boundary, after.ordinal), (36, 37));
    assert_eq!(
        effects,
        serde_json::json!({
            "acknowledgements":[{"key":[1,1,1],"index":35,"publish_delivery":false}],
            "statuses":["acknowledged"],"origin":0,"checkpoint_repairs":[]
        })
    );
    assert_eq!(selected.native["receivers"], after.native["receivers"]);
    assert_eq!(after.tip, expected.tip());
    assert_eq!(
        Store::open(&shared).unwrap().transfer().unwrap(),
        expected.transfer().unwrap()
    );
    assert!(matches!(
        target
            .project(request(&shared, 35, "source", Some(&fresh)))
            .unwrap(),
        Report::Refused {
            reason: "stale_position",
            ..
        }
    ));

    // A blind repeat looks successful and has identical inventory, but consumes another input.
    let reply = expected.step(&expected.tip(), p.inputs[35]).unwrap();
    assert_eq!(reply.status, camp::Status::Acknowledged);
    assert_eq!(expected.camp().digest(), after.state);
    assert_ne!(expected.tip(), after.tip);
    drop(expected);
    assert!(matches!(
        target
            .project(request(&native, 35, "source", None))
            .unwrap(),
        Report::Refused {
            reason: "past_target",
            ..
        }
    ));
}

#[test]
fn partial_batch_requires_an_explicit_new_start_and_recovery_does_not_repair_files() {
    let tmp = Scratch::new();
    let world = tmp.path("world");
    create_camp(&world, 29);
    let p = plan(35);
    let target = &p;
    let attempt = interrupt(target, &world, 29, "change-32.tvc", "flushed");
    assert_eq!(
        attempt,
        Attempt {
            stage: WriteStage::Publish,
            completed_through: 31,
            completed_ordinal: 31,
            attempting_through: 32
        }
    );
    let before = contents(&world);
    let Report::Partial(Selection { selected, .. }) =
        target.project(request(&world, 29, "source", None)).unwrap()
    else {
        panic!()
    };
    assert_eq!((selected.boundary, selected.ordinal), (31, 31));
    assert_eq!(contents(&world), before);
    let (_, grant) = preview(target, &world, 31);
    assert!(matches!(
        target
            .project(request(&world, 31, "source", Some(&grant)))
            .unwrap(),
        Report::Applied { .. }
    ));
    let longer = plan(36);
    let target = &longer;
    let (_, before_damage) = preview(target, &world, 35);
    fs::write(world.join("checkpoint-1.tvc"), b"torn").unwrap();
    fs::write(world.join("staging.tmp"), b"interrupted").unwrap();
    let before = contents(&world);
    let Report::Ready {
        approval: grant,
        effects,
        ..
    } = target.project(request(&world, 35, "source", None)).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        effects["checkpoint_repairs"],
        serde_json::json!(["checkpoint-1.tvc"])
    );
    assert_ne!(grant, before_damage);
    assert!(matches!(
        target
            .project(request(&world, 35, "source", Some(&before_damage)))
            .unwrap(),
        Report::Refused {
            reason: "approval_mismatch",
            ..
        }
    ));
    assert!(matches!(
        target
            .project(request(&world, 35, "edited", Some(&grant)))
            .unwrap(),
        Report::Refused { .. }
    ));
    assert_eq!(contents(&world), before);
    assert!(matches!(
        target
            .project(request(&world, 35, "source", Some(&grant)))
            .unwrap(),
        Report::Applied { .. }
    ));
    assert_ne!(fs::read(world.join("checkpoint-1.tvc")).unwrap(), b"torn");
    assert_eq!(Store::open(&world).unwrap().cursor(), 36);
}

#[test]
fn validate_the_whole_suffix_before_mutation_and_do_not_attest_expired_receipts() {
    let tmp = Scratch::new();
    let world = tmp.path("world");
    let mut p = plan(3);
    create_camp(&world, 0);
    let before = contents(&world);
    let (_, approval) = preview(&p, &world, 0);
    p.inputs.push(Input::Ack(Key(1, 1, 2)));
    assert!(matches!(
        p.project(request(&world, 0, "source", Some(&approval)))
            .unwrap(),
        Report::Refused {
            reason: "invalid_acknowledgement",
            ..
        }
    ));
    p.inputs.pop();
    p.inputs.extend([
        Input::Ack(Key(1, 1, 1)),
        Input::Ack(Key(1, 1, 2)),
        Input::Renew {
            player: 1,
            generation: 1,
        },
        Input::Ack(Key(1, 1, 1)),
    ]);
    assert!(matches!(
        p.project(request(&world, 0, "source", None)).unwrap(),
        Report::Refused {
            reason: "receipt_unavailable",
            ..
        }
    ));
    assert_eq!(contents(&world), before);
}

#[test]
fn source_grants_and_native_locks_are_specific_to_one_store() {
    let tmp = Scratch::new();
    let a = tmp.path("a");
    let b = tmp.path("b");
    let tape = expedition(6, 9);
    for path in [&a, &b] {
        drop(expedition(1, 9).restore().unwrap().persist(path).unwrap());
    }
    let target = &tape;
    let (_, grant) = preview(target, &a, 1);
    let before = contents(&b);
    assert!(matches!(
        expedition(0, 9)
            .project(request(&b, 0, "source", None))
            .unwrap(),
        Report::Refused {
            reason: "past_target",
            ..
        }
    ));
    assert!(matches!(
        target
            .project(request(&b, 1, "source", Some(&grant)))
            .unwrap(),
        Report::Refused {
            reason: "approval_mismatch",
            ..
        }
    ));
    let native = Log::open(&b).unwrap();
    for permission in [None, Some(&grant[..])] {
        assert_eq!(
            target
                .project(request(&b, 1, "source", permission))
                .unwrap_err(),
            Failure::Store("store_busy")
        );
    }
    drop(native);
    let shared = Reader::shared(&b).unwrap();
    assert!(Log::open(&b).is_err());
    assert!(matches!(
        target.project(request(&b, 1, "source", None)).unwrap(),
        Report::Ready { .. }
    ));
    drop(shared);
    assert!(matches!(
        &expedition(6, 10)
            .project(request(&b, 1, "source", None))
            .unwrap(),
        Report::Refused {
            reason: "placement_mismatch",
            ..
        }
    ));
    assert_eq!(contents(&b), before);
    fs::write(b.join("turns.tvf"), b"short").unwrap();
    let damaged = contents(&b);
    assert!(target.project(request(&b, 1, "source", None)).is_err());
    assert!(
        target
            .project(request(&b, 1, "source", Some(&grant)))
            .is_err()
    );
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
    let result = match grant["game"].as_str().unwrap() {
        "emberford" => {
            assert!(req.from > 0 && through <= u64::from(frontier::MAX_TICKS));
            assert_eq!(through, u64::from(req.from) + 2);
            let mut log = Journal::new(Mission::read(&data).unwrap()).unwrap();
            for _ in 0..through {
                log.step(log.game().scripted()).unwrap();
            }
            let tape = Recording::capture(log, None).unwrap();
            faults::install("turn", "selected", signal);
            tape.project(req)
        }
        "alder-reach" => {
            let mut prefix = Plan::read(&data).unwrap();
            assert!(req.from > 0 && through < prefix.inputs.len() as u64);
            assert_eq!(through, u64::from(req.from) + 1);
            assert!(matches!(prefix.inputs[req.from as usize], Input::Ack(_)));
            prefix.inputs.truncate(through as usize);
            faults::install("head.tvc", "delivered", signal);
            prefix.project(req)
        }
        other => panic!("Unknown workflow game {other}"),
    };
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
    let file = env::var("TAKTVALE_PROJECT_FILE").unwrap();
    let stage = env::var("TAKTVALE_PROJECT_STAGE").unwrap();
    let tape = expedition(6, 9);
    let p = plan(36);
    let (target, from): (&dyn Target, u32) = if file == "turn" { (&tape, 1) } else { (&p, 35) };
    let (_, id) = preview(target, root, from);
    faults::install(&file, &stage, Some(root.join("paused")));
    target
        .project(request(root, from, "source", Some(&id)))
        .unwrap();
    panic!("Expected an interrupted write");
}

#[test]
fn process_exit_releases_the_lock_and_only_the_native_selection_survives() {
    for (file, stage) in [
        ("turn", "verified"),
        ("turn", "selected"),
        ("head.tvc", "delivered"),
    ] {
        let tmp = Scratch::new();
        let dir = tmp.path("store");
        let tape = expedition(6, 9);
        let p = plan(36);
        let (target, from): (&dyn Target, u32) = if file == "turn" {
            drop(expedition(1, 9).restore().unwrap().persist(&dir).unwrap());
            (&tape, 1)
        } else {
            BEFORE_DELIVERY.restore(&dir);
            (&p, 35)
        };
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["--exact", "paused_write"])
            .env("TAKTVALE_PROJECT_TEST", &dir)
            .env("TAKTVALE_PROJECT_FILE", file)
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
        let busy = target.project(request(&dir, from, "source", None));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(busy.unwrap_err(), Failure::Store("store_busy"));
        let reopened = target.project(request(&dir, from, "source", None)).unwrap();
        match (stage, reopened) {
            (
                "verified",
                Report::Ready {
                    store: Selection { selected, .. },
                    ..
                },
            ) => assert_eq!(selected.boundary, 1),
            ("selected", Report::Selected(Selection { selected, .. })) => {
                assert_eq!(selected.boundary, 6)
            }
            (
                "delivered",
                Report::Ready {
                    store: Selection { selected, .. },
                    ..
                },
            ) => {
                assert_eq!((selected.boundary, selected.ordinal), (35, 36))
            }
            (_, report) => panic!("Wrong publication at {stage}: {report:?}"),
        }
    }
}

#[test]
fn a_failed_final_read_never_confirms_even_a_fully_selected_write() {
    let tmp = Scratch::new();
    let camp = tmp.path("camp");
    BEFORE_DELIVERY.restore(&camp);
    let journey = tmp.path("journey");
    drop(
        expedition(1, 9)
            .restore()
            .unwrap()
            .persist(&journey)
            .unwrap(),
    );
    let tape = expedition(6, 9);
    let p = plan(36);
    let cases: [(&dyn Target, &Path, u32, u64); 2] = [(&p, &camp, 35, 36), (&tape, &journey, 1, 6)];
    for (target, root, from, through) in cases {
        let attempt = interrupt(target, root, from, "project", "readback");
        assert_eq!(attempt.stage, WriteStage::Readback);
        assert_eq!(attempt.completed_through, through);
        assert_eq!(attempt.attempting_through, through);
        let before = contents(root);
        let Report::Selected(Selection { selected, .. }) =
            target.project(request(root, from, "source", None)).unwrap()
        else {
            panic!()
        };
        assert_eq!(selected.boundary, through);
        assert_eq!(attempt.completed_ordinal, selected.ordinal);
        assert_eq!(before, contents(root));
    }
}

#[test]
fn importing_a_short_checkpoint_does_not_authorize_an_edited_earlier_command() {
    let tmp = Scratch::new();
    let (old, branch, file) = (
        tmp.path("original"),
        tmp.path("imported"),
        tmp.path("transfer"),
    );
    create_camp(&old, 36);
    Store::open(&old).unwrap().export(&file).unwrap();
    drop(Store::import(&file, &branch).unwrap());
    let p = plan(37);
    let (_, id) = preview(&p, &branch, 36);
    let before = contents(&branch);
    let mut wrong = p.clone();
    wrong.inputs[0] = Input::Advance(1);
    assert!(matches!(
        wrong
            .project(request(&branch, 36, "source", Some(&id)))
            .unwrap(),
        Report::Refused {
            reason: "history_mismatch",
            ..
        }
    ));
    assert!(matches!(
        p.project(request(&branch, 37, "source", None)).unwrap(),
        Report::Refused {
            reason: "before_start",
            ..
        }
    ));
    assert!(matches!(
        plan(36)
            .project(request(&branch, 36, "source", None))
            .unwrap(),
        Report::Selected(_)
    ));
    assert_eq!(before, contents(&branch));
    let Report::Applied { effects, .. } = p
        .project(request(&branch, 36, "source", Some(&id)))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(effects["origin"], 37);
    let mut reference = Store::open(&old).unwrap();
    reference.run_plan(&p, 37).unwrap();
    assert_eq!(
        Store::open(&branch).unwrap().transfer().unwrap(),
        reference.transfer().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn recovery_rejects_symlinked_roots_locks_and_tapes() {
    use std::os::unix::fs::symlink;
    let tmp = Scratch::new();
    let path = tmp.path("world");
    let link = tmp.path("alias");
    drop(expedition(1, 9).restore().unwrap().persist(&path).unwrap());
    let tape = expedition(6, 9);
    let (_, id) = preview(&tape, &path, 1);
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
    for name in ["writer.lock", "turns.tvf"] {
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
fn reusing_a_receipt_number_in_a_new_generation_requires_a_new_delivery() {
    let tmp = Scratch::new();
    let root = tmp.path("camp");
    let mut p = plan(3);
    create_camp(&root, 0);
    let Input::Issue(mut order) = p.inputs[2] else {
        panic!()
    };
    p.inputs = vec![
        Input::Issue(order),
        Input::Ack(order.id),
        Input::Renew {
            player: 1,
            generation: 1,
        },
    ];
    order.id = Key(1, 2, 1);
    p.inputs.push(Input::Issue(order));
    Store::open(&root).unwrap().run_plan(&p, 4).unwrap();
    p.inputs.push(Input::Ack(order.id));
    let Report::Ready {
        store: Selection { selected, .. },
        effects,
        ..
    } = p.project(request(&root, 4, "source", None)).unwrap()
    else {
        panic!()
    };
    assert_eq!(selected.phase, "input_boundary");
    assert_eq!(selected.native["receivers"][0]["through"], 0);
    assert_eq!(selected.native["receivers"][0]["generation"], 2);
    assert_eq!(effects["acknowledgements"][0]["publish_delivery"], true);
    interrupt(&p, &root, 4, "head.tvc", "delivered");
    let (pending, _) = preview(&p, &root, 4);
    assert_eq!(pending.phase, "delivered_pending_ack");
    assert_eq!(
        pending.native["delivered_pending_ack"][0]["request"]["id"],
        serde_json::json!([1, 2, 1])
    );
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

#[test]
fn a_fallback_reports_repairs_without_changing_the_selected_position() {
    let tmp = Scratch::new();
    let path = tmp.path("camp");
    BEFORE_DELIVERY.restore(&path);
    let read = |through| {
        let report = plan(through)
            .project(request(&path, 0, "source", None))
            .unwrap();
        serde_json::to_value(report).unwrap()
    };
    let healthy = read(35);
    assert_eq!(healthy["pending_repairs"], serde_json::json!([]));
    fs::write(path.join("checkpoint-1.tvc"), b"torn").unwrap();
    let before = contents(&path);
    for (through, outcome) in [(35, "selected"), (36, "partial"), (34, "refused")] {
        let result = read(through);
        assert_eq!(result["outcome"], outcome);
        assert_eq!(
            result["pending_repairs"],
            serde_json::json!(["checkpoint-1.tvc"])
        );
        assert_eq!(result["selected"]["tip"], healthy["selected"]["tip"]);
        if through == 35 {
            assert_eq!(result["selected"], healthy["selected"]);
        }
    }
    assert_eq!(contents(&path), before);
}

#[test]
fn a_checkpoint_fallback_on_final_read_withholds_success() {
    let tmp = Scratch::new();
    let path = tmp.path("camp");
    BEFORE_CHECKPOINT.restore(&path);
    let target = plan(32);
    let (_, id) = preview(&target, &path, 31);
    faults::install("checkpoint-1.tvc", "read_checkpoint", None);
    let result = target
        .project(request(&path, 31, "source", Some(&id)))
        .unwrap();
    let Report::Uncertain {
        attempt,
        reason: "readback_needs_repair",
    } = result
    else {
        panic!("{result:?}")
    };
    assert_eq!(attempt.stage, WriteStage::Readback);
    assert_eq!(
        (attempt.completed_through, attempt.completed_ordinal),
        (32, 32)
    );
    let Report::Selected(store) = target.project(request(&path, 31, "source", None)).unwrap()
    else {
        panic!()
    };
    assert!(store.pending_repairs.is_empty());
    assert_eq!(store.selected.boundary, 32);
}
