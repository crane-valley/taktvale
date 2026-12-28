//! Exercise live elections over authenticated loopback sockets. Every node
//! has its own process, identity, ledger and real regional simulation.
use super::*;

const COUNT: usize = 7;

struct Pool {
    root: PathBuf,
    ports: [u16; COUNT],
    nodes: [Option<Server>; COUNT],
}

impl Pool {
    fn party(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_taktvale-party"));
        command
            .current_dir(&self.root)
            .args(["frontier", "regions"]);
        command
    }

    fn new(seed: &WorldSave) -> Self {
        static RUN: AtomicUsize = AtomicUsize::new(0);
        let root = env::temp_dir().join(format!(
            "taktvale-pool-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let sockets: [_; COUNT] = std::array::from_fn(|_| listener());
        let pool = Self {
            root,
            ports: sockets.each_ref().map(|s| s.local_addr().unwrap().port()),
            nodes: std::array::from_fn(|_| None),
        };
        fs::write(
            pool.root.join("seed.json"),
            serde_json::to_vec(seed).unwrap(),
        )
        .unwrap();
        let out = pool
            .party()
            .args(["pool-create", "pool", "seed.json", "7"])
            .args(pool.ports[..3].iter().map(u16::to_string))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["enrolled"], COUNT);
        pool
    }

    fn start(&mut self, id: usize, sponsor: Option<usize>) -> Value {
        assert!(self.nodes[id - 1].is_none());
        let mut cmd = self.party();
        cmd.args([
            "pool-serve",
            &format!("pool/server-{id}"),
            &self.ports[id - 1].to_string(),
        ]);
        if let Some(voter) = sponsor {
            cmd.arg("--sponsor").arg(voter.to_string());
        }
        let mut process = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut server = Server { process, output };
        let ready = server.read();
        assert_eq!(ready["op"], "ready", "{ready}");
        assert_eq!(ready["local"]["member"], id);
        self.nodes[id - 1] = Some(server);
        ready["local"].clone()
    }

    fn stop(&mut self, id: usize) {
        drop(self.nodes[id - 1].take().unwrap());
    }

    fn node(&mut self, id: usize) -> &mut Server {
        self.nodes[id - 1].as_mut().unwrap()
    }

    fn status(&mut self, id: usize) -> Value {
        self.node(id).run(&json!({"op":"status"}))["local"].clone()
    }

    fn sync(&mut self, id: usize, donor: usize) -> Value {
        let port = self.ports[donor - 1];
        self.node(id)
            .run(&json!({"op":"sync","id":donor,"port":port}))
    }

    fn add(&self, id: usize) -> Value {
        json!({"add":{"id":id,"port":self.ports[id - 1]}})
    }

    fn decide(&mut self, id: usize, previous: &Value, change: Value) -> Value {
        let answer = self.node(id).run(&propose(previous, change));
        assert_eq!(answer["outcome"], "committed", "{answer}");
        let old = previous["voters"].as_array().unwrap();
        let votes = answer["chosen"]["witnesses"].as_array().unwrap();
        assert!(votes.len() * 2 > old.len());
        assert!(votes.windows(2).all(|p| p[0].as_u64() < p[1].as_u64()));
        assert!(votes.iter().all(|v| old.iter().any(|s| s["id"] == *v)));
        let next = &answer["local"];
        assert_eq!(answer["head"], next["head"]);
        assert_ne!(next["head"], previous["head"]);
        assert_eq!(
            next["slots"].as_u64().unwrap(),
            previous["slots"].as_u64().unwrap() + 1
        );
        next.clone()
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.nodes = std::array::from_fn(|_| None);
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn rotate_every_voter_mid_expedition_and_restart_beyond_the_original_group() {
    let mut world = mission(true);
    let mut pool = Pool::new(&world.save().unwrap());
    let seed = pool.start(1, None);
    pool.start(2, None);
    pool.start(3, None);
    let add = propose(&seed, pool.add(4));
    let unavailable = pool.node(1).run(&add);
    assert_eq!(unavailable["message"], "learner_not_ready", "{unavailable}");
    assert_eq!(unavailable["local"]["head"], seed["head"]);
    // Other peers may miss prepare before the learner is contacted.
    assert!(
        unavailable["misses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|miss| miss["id"] == 4 && miss["phase"] == "learner"),
        "{unavailable}"
    );

    let learner = pool.start(4, None);
    assert_eq!(learner["role"], "learner");
    assert_eq!(pool.sync(4, 1)["message"], "sync_refused");
    assert_eq!(
        pool.node(4).run(&propose(&learner, json!("claim")))["message"],
        "not_voter"
    );
    let misdirected = propose(&seed, json!({"add":{"id":7,"port":pool.ports[3]}}));
    assert_eq!(
        pool.node(1).run(&misdirected)["message"],
        "learner_not_ready"
    );

    let four = pool.decide(1, &seed, pool.add(4));
    assert_eq!(four["world"], seed["world"]);
    assert_eq!(pool.status(4)["role"], "voter");
    assert_eq!(pool.node(1).run(&add)["message"], "stale_head");
    pool.stop(3);
    pool.stop(4);
    let gather = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    let east = [gather, gather, Input::default(), Input::default()];
    let step = json!({"step":{"inputs":east.map(|x| x.code().unwrap()),"to":4}});
    let half = pool.node(1).run(&propose(&four, step.clone()));
    assert_eq!(half["message"], "no_prepare_majority", "{half}");
    assert_eq!(half["local"]["head"], four["head"]);
    assert_eq!(pool.start(4, None)["head"], four["head"]);

    let crossed = pool.decide(1, &four, step);
    world.step(east).unwrap();
    assert_eq!(crossed["owner"], 4);
    assert_eq!(crossed["world"], world.save().unwrap().summary());
    let mut active = pool.decide(4, &crossed, json!({"remove":3}));
    assert_eq!(active["world"], crossed["world"]);
    assert_eq!(active["epoch"], 2);

    // A late learner has no route for the newly admitted owner at genesis.
    pool.start(5, None);
    let next = propose(&active, pool.add(5));
    assert_eq!(pool.node(4).run(&next)["message"], "learner_not_ready");
    pool.stop(5);
    for (new, old) in [(5, 1), (6, 2), (7, 4)] {
        pool.start(new, Some(4));
        active = pool.decide(4, &active, pool.add(new));
        assert_eq!(pool.status(new)["head"], active["head"]);
        active = pool.decide(4, &active, json!({"remove":old}));
        assert_eq!(pool.status(old)["role"], "retired");
        let denied = pool.node(old).run(&propose(&active, json!("claim")));
        assert_eq!(denied["message"], "not_voter");
    }
    assert_eq!(active["owner"], 5);
    assert_eq!(active["epoch"], 8);
    assert_eq!(active["boundary"], 1);
    let back = propose(&active, pool.add(4));
    assert_eq!(pool.node(5).run(&back)["message"], "invalid_add");

    // The partitioned server can learn its removal, but no later inputs.
    assert_eq!(pool.start(3, None)["head"], four["head"]);
    let stale = pool.node(3).run(&propose(&four, json!("claim")));
    assert_eq!(stale["message"], "no_prepare_majority");
    let retired = pool.sync(3, 5);
    assert_eq!(retired["local"]["role"], "retired", "{retired}");
    assert_eq!(retired["local"]["epoch"], 2);
    assert_eq!(pool.sync(3, 5)["message"], "sync_refused");

    let still = [Input::default(); 4];
    let next = pool.decide(
        5,
        &active,
        json!({"step":{"inputs":still.map(|x| x.code().unwrap()),"to":6}}),
    );
    world.step(still).unwrap();
    let expected = world.save().unwrap();
    for id in 5..=7 {
        pool.stop(id);
        let reopened = pool.start(id, Some(4));
        assert_eq!(reopened["head"], next["head"]);
        assert_eq!(reopened["voters"], next["voters"]);
        let export = pool.node(id).run(&json!({"op":"export"}));
        let actual = WorldSave::read(&serde_json::to_vec(&export["save"]).unwrap()).unwrap();
        assert_eq!(actual, expected);
    }
    if let Some(dir) = env::var_os("TAKTVALE_CONSENSUS_EVIDENCE") {
        // Exclude randomized credentials, certificate-bound heads and ports.
        // The portable receipt covers gameplay and the learned role changes.
        let voters: Vec<_> = next["voters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|site| &site["id"])
            .collect();
        let receipt = json!({
            "epoch":next["epoch"],"slots":next["slots"],"owner":next["owner"],
            "voters":voters,"retired":next["retired"],"writer":next["writer"],"save":expected
        });
        let path = PathBuf::from(dir).join("pool-replay.json");
        serde_json::to_writer(fs::File::create_new(path).unwrap(), &receipt).unwrap();
    }
}

#[test]
fn a_racing_takeover_and_admission_have_one_recoverable_value() {
    let mut pool = Pool::new(&mission(false).save().unwrap());
    let first = pool.start(1, None);
    for id in 2..=4 {
        pool.start(id, None);
    }
    let add = propose(&first, pool.add(4));
    pool.node(1).send(&add);
    pool.node(2).send(&propose(&first, json!("claim")));
    let a = pool.node(1).read();
    let b = pool.node(2).read();
    assert!(!(a["applied"] == true && b["applied"] == true), "{a} {b}");
    let first_seen = (1..=3).find(|&id| pool.status(id)["slots"] == 1);
    let holder = first_seen.unwrap_or_else(|| {
        let picked = pool.node(3).run(&propose(&first, json!("claim")));
        assert_eq!(picked["ok"], true, "{picked}");
        3
    });
    let observed = pool.status(holder);
    for id in 1..=3 {
        if id != holder && pool.status(id)["slots"] == 0 {
            assert_eq!(pool.sync(id, holder)["ok"], true);
        }
        let seen = pool.status(id);
        for field in ["head", "epoch", "voters", "owner", "world"] {
            assert_eq!(seen[field], observed[field]);
        }
    }
    for reply in [a, b] {
        if reply["ok"] == true {
            assert_eq!(reply["head"], observed["head"]);
        }
    }
}

#[test]
fn removals_check_survivors_without_counting_them_in_the_current_vote() {
    let mut pool = Pool::new(&mission(false).save().unwrap());
    let mut head = pool.start(1, None);
    for id in 2..=7 {
        pool.start(id, None);
        if id > 3 {
            head = pool.decide(1, &head, pool.add(id));
        }
    }
    assert_eq!(head["voters"].as_array().unwrap().len(), 7);
    for id in 5..=7 {
        pool.stop(id);
    }
    // The old majority 1,2,3,4 could retire 1, leaving just 3 out of 6.
    let refusal = pool.node(1).run(&propose(&head, json!({"remove":1})));
    assert_eq!(refusal["message"], "survivors_not_ready", "{refusal}");
    assert_eq!(refusal["local"]["head"], head["head"]);
    assert_eq!(refusal["local"]["accepted"], false);
    head = pool.decide(1, &head, json!({"remove":7}));
    head = pool.decide(1, &head, json!({"remove":6}));
    head = pool.decide(1, &head, json!({"remove":1}));
    assert_eq!(head["owner"], 2);
    head = pool.decide(2, &head, json!({"remove":5}));
    assert_eq!(head["voters"].as_array().unwrap().len(), 3);
    assert_eq!(head["epoch"], 8);
    assert_eq!(head["boundary"], 0);
    for id in 2..=4 {
        assert_eq!(pool.status(id)["head"], head["head"]);
    }
}
