use super::*;

fn run(brief: &Value) -> io::Result<Value> {
    compile(&serde_json::to_vec(brief)?)
}

#[test]
fn both_loads_reach_the_shelter_before_the_cold() -> io::Result<()> {
    let source = example()?;
    let result = run(&source)?;
    let trace = &result["composition"];
    assert_eq!(
        result["trace_sha256"],
        "822b1c4cc60bb86c3ba9f04772af16b25d8c858a8cda48da54891cd37aa159f9"
    );
    assert_eq!(result["crossing"]["orders"].as_array().unwrap().len(), 21);
    assert_eq!(trace["stages"][1]["end"], 15);
    assert_eq!(trace["stages"][2]["end"], 67);
    assert_eq!(trace["stages"][5]["end"], 97);
    assert_eq!(trace["stages"][6]["end"], 177);
    assert_eq!(result["success"], true);
    assert!(trace["problem"].is_null());
    assert_eq!(trace["stages"].as_array().unwrap().len(), 7);
    assert_eq!(result["state"]["supplies"]["revision"], 8);
    assert_eq!(result["state"]["hauling"]["carried"], json!([0, 0, 0, 0]));
    let mission = Mission::read(&serde_json::to_vec(&result["crossing"])?)?;
    assert_eq!(mission.audit()?["trace_sha256"], result["trace_sha256"]);
    assert_eq!(run(&source)?, result);
    Ok(())
}

#[test]
fn a_reassignment_compiles_against_new_geometry_and_ignores_the_old_guide() -> io::Result<()> {
    let mut source = example()?;
    source["crossing"] = serde_json::from_str(CEDAR)?;
    source["stages"][1]["tasks"][1]["seat"] = json!(4);
    source["stages"][2]["tasks"][1]["seat"] = json!(4);
    source["crossing"]["hauling"]["depot"] = json!([-5000, 0, 13000]);
    let report = run(&source)?;
    assert_eq!(report["success"], true, "{}", report["composition"]);
    let n = source["crossing"]["orders"].as_array().unwrap().len();
    assert_eq!(report["composition"]["replaced_orders"], n);
    assert_ne!(
        report["trace_sha256"],
        "822b1c4cc60bb86c3ba9f04772af16b25d8c858a8cda48da54891cd37aa159f9"
    );
    for i in [1, 2] {
        let tasks = source["stages"][i]["tasks"].as_array_mut().unwrap();
        tasks.reverse();
    }
    assert_eq!(report, run(&source)?);
    let mission = Mission::read(&serde_json::to_vec(&report["crossing"])?)?;
    let end = report["composition"]["stages"][1]["end"].as_u64().unwrap() as u32;
    let mut live = Live::new(&mission)?;
    live.guide_to(end)?;
    assert_eq!(live.view()?.state.hauling.unwrap().carried, [4, 0, 0, 4]);
    let take = Take::read(&serde_json::to_vec(&live.capture()?)?)?;
    let mut resumed = take.resume()?;
    resumed.guide_to(mission.ticks())?;
    assert_eq!(resumed.summary()?["trace_sha256"], report["trace_sha256"]);
    Ok(())
}

#[test]
fn report_failed_intent_and_do_not_reverse_a_haul() -> io::Result<()> {
    for (stage, job, code, at) in [
        (1, "deposit", "empty_hands", 1),
        (2, "pickup", "hands_full", 15),
        (1, "build", "missing_timber", 2),
    ] {
        let mut b = example()?;
        let seat = if job == "build" { 2 } else { 1 };
        b["stages"][stage]["tasks"] = json!([{"seat":seat,"job":job}]);
        let report = run(&b)?;
        assert_eq!(report["success"], false);
        let issue = &report["composition"]["problem"];
        assert_eq!(issue["code"], code);
        assert_eq!(issue["seat"], seat);
        assert_eq!(issue["boundary"], at);
        assert_eq!(
            report["composition"]["stages"].as_array().unwrap().len(),
            stage + 1
        );
        assert_eq!(report["state"]["supplies"]["timber"], 0);
        if job == "pickup" {
            assert_eq!(report["state"]["hauling"]["carried"], json!([4, 0, 4, 0]));
        }
    }
    Ok(())
}

#[test]
fn an_unfinished_assignment_cannot_be_hidden_by_successful_world_goals() -> io::Result<()> {
    let mut b = example()?;
    b["stages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Too far","start":247,
        "tasks":[{"seat":1,"job":"move","xz":[30000,60000]}]}));
    let r = run(&b)?;
    assert_eq!(r["composition"]["problem"]["code"], "out_of_turns");
    assert_eq!(r["composition"]["problem"]["boundary"], 248);
    assert_eq!(r["composition"]["guide_success"], true);
    assert_eq!(r["success"], false);
    Ok(())
}

#[test]
fn wait_for_heat_and_still_report_first_exposure_if_the_watch_starts_late() -> io::Result<()> {
    let mut b = example()?;
    b["stages"][6]["start"] = json!(240);
    let r = run(&b)?;
    assert!(r["composition"]["problem"].is_null());
    assert_eq!(r["success"], false);
    assert_eq!(r["audit"]["exposures"].as_array().unwrap().len(), 4);
    assert_eq!(r["composition"]["stages"][6]["end"], 241);
    Ok(())
}

#[test]
fn reject_incoherent_or_unbounded_briefs() -> io::Result<()> {
    let sample = example()?;
    let too_many = vec![sample["stages"][0].clone(); MAX_STAGES + 1];
    for stages in [
        json!([]),
        json!(too_many),
        json!([{"name":"bad","tasks":[]}]),
        json!([{"name":" ","tasks":[{"seat":1,"job":"fell"}]}]),
        json!([{"name":"x","tasks":[{"seat":1,"job":"pickup"},{"seat":1,"job":"deposit"}]}]),
        json!([{"name":"x","start":248,"tasks":[{"seat":1,"job":"move","xz":[1,1]}]}]),
        json!([["x",0,[{"seat":1,"job":"fell"}]]]),
    ] {
        let mut b = sample.clone();
        b["stages"] = stages;
        assert!(run(&b).is_err());
    }
    for task in [
        json!({"seat":0,"job":"move","xz":[0,0]}),
        json!({"seat":1,"job":"move","xz":[i64::MAX,0]}),
        json!({"seat":1,"job":"move","xz":[-1,0],"radius":-1}),
        json!({"seat":1,"job":"move"}),
        json!({"seat":1,"job":"fell","xz":[0,0]}),
        json!({"seat":1,"job":"build","xz":null}),
        json!({"seat":1,"job":"unknown"}),
        json!([1, "fell", null, null]),
        json!({"seat":4,"job":"fell","count":2}),
    ] {
        let mut b = sample.clone();
        b["stages"][0]["tasks"][0] = task;
        assert!(run(&b).is_err());
    }
    for setting in ["hauling", "survival"] {
        let mut b = sample.clone();
        b["crossing"].as_object_mut().unwrap().remove(setting);
        assert!(run(&b).is_err());
    }
    let duplicate = sample
        .to_string()
        .replacen("\"seat\":1", "\"seat\":1,\"seat\":2", 1);
    assert!(compile(duplicate.as_bytes()).is_err());
    assert!(compile(&vec![b' '; MAX_BRIEF + 1]).is_err());
    Ok(())
}

fn walk_brief(target: [i64; 2]) -> io::Result<Value> {
    let mut b = example()?;
    b["stages"] = json!([{"name":"Walk","tasks":[{"seat":1,"job":"move","xz":target,"radius":0}]}]);
    Ok(b)
}

#[test]
fn route_around_a_standing_tree_and_replan_when_another_seat_fells_it() -> io::Result<()> {
    let mut b = walk_brief([6656, 22528])?;
    let detour = run(&b)?;
    let teams = &detour["composition"]["stages"];
    assert!(detour["composition"]["problem"].is_null());
    assert_eq!(teams[0]["end"], 36);
    assert_eq!(teams[0]["tasks"][0]["feet"], json!([6656, 0, 22528]));
    // The first row is planned with the tree standing. The next must see it gone.
    b["crossing"]["players"][1] = json!([15200, 0, 20000]);
    b["stages"][0]["tasks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"seat":2,"job":"fell"}));
    let direct = run(&b)?;
    assert!(direct["composition"]["problem"].is_null());
    let end = direct["composition"]["stages"][0]["end"].as_u64().unwrap();
    assert!((20..=22).contains(&end));
    assert_eq!(direct["state"]["players"][0], json!([6656, 0, 22528]));
    Ok(())
}

#[test]
fn include_clipped_and_zero_length_steps_at_the_last_boundary() -> io::Result<()> {
    let mut b = walk_brief([13184, 22528])?;
    b["crossing"]["players"][0][0] = json!(14330);
    b["stages"][0]["start"] = json!(245);
    b["stages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Hold","tasks":[
            {"seat":1,"job":"move","xz":[13184,22528],"radius":0}
        ]}));
    let r = run(&b)?;
    assert!(
        r["composition"]["problem"].is_null(),
        "{}",
        r["composition"]
    );
    assert_eq!(r["composition"]["stages"][0]["end"], 248);
    assert_eq!(r["composition"]["stages"][1]["start"], 248);
    assert_eq!(r["state"]["players"][0], json!([13184, 0, 22528]));
    assert_eq!(
        r["crossing"]["orders"],
        json!([{"seat":1,"action":"west","count":3,"tick":245}])
    );
    Ok(())
}

#[test]
fn split_long_moves_and_repeat_only_missing_work() -> io::Result<()> {
    let mut b = walk_brief([63872, 22528])?;
    b["crossing"]["extent"][0] = json!(4);
    let r = run(&b)?;
    assert!(r["composition"]["problem"].is_null());
    assert_eq!(
        r["crossing"]["orders"],
        json!([
            {"seat":1,"tick":0,"action":"east","count":128},
            {"seat":1,"tick":128,"action":"east","count":1}
        ])
    );
    Ok(())
}

#[test]
fn distinguish_exhausting_a_search_budget_from_a_blocked_route() -> io::Result<()> {
    let b = walk_brief([10816, 22528])?;
    let r = run(&b)?;
    assert_eq!(r["composition"]["problem"]["code"], "search_limit");
    assert_eq!(r["composition"]["problem"]["boundary"], 0);
    let m = Mission::read(CEDAR.as_bytes())?;
    let mut g = Game::new(&m)?;
    let at = g.players[0].feet().world();
    let cage = Solid {
        id: 10,
        min: [at[0] - 4096, 0, at[2] - 4096],
        max: [at[0] - 1536, 4096, at[2] + 4096],
    };
    g.space = Space::new(vec![
        m.floor,
        cage,
        Solid {
            id: 11,
            min: [at[0] + 1536, 0, at[2] - 4096],
            max: [at[0] + 4096, 4096, at[2] + 4096],
        },
        Solid {
            id: 12,
            min: [at[0] - 1536, 0, at[2] - 4096],
            max: [at[0] + 1536, 4096, at[2] - 1536],
        },
        Solid {
            id: 13,
            min: [at[0] - 1536, 0, at[2] + 1536],
            max: [at[0] + 1536, 4096, at[2] + 4096],
        },
    ])
    .unwrap();
    let job: Task = serde_json::from_value(b["stages"][0]["tasks"][0].clone())?;
    let goal = Goal::new(&job, &m)?;
    let mut spent = 0;
    assert!(matches!(
        path::walk(&g, g.players[0], &goal, &mut spent)?,
        Route::Blocked
    ));
    assert_eq!(spent, 1);
    spent = path::REQUEST_LIMIT;
    assert!(matches!(
        path::walk(&g, g.players[0], &goal, &mut spent)?,
        Route::Limit
    ));
    Ok(())
}

#[test]
fn conflicting_same_turn_claims_keep_all_seat_outcomes() -> io::Result<()> {
    let mut b = example()?;
    b["crossing"]["timber"] = json!(4);
    b["crossing"]["players"][0] = b["crossing"]["players"][2].clone();
    b["crossing"]["players"][1] = json!([14336, 0, 22528]);
    b["stages"][0]["tasks"][0]["seat"] = json!(2);
    let r = run(&b)?;
    assert_eq!(r["composition"]["problem"]["code"], "empty_log");
    assert_eq!(r["composition"]["problem"]["seat"], 3);
    assert_eq!(
        r["composition"]["stages"][1]["tasks"][0]["result"],
        "picked_up"
    );
    assert_eq!(r["state"]["hauling"]["carried"], json!([4, 0, 0, 0]));
    Ok(())
}
