use super::*;

#[test]
fn a_drill_and_a_solo_return_can_share_the_same_closed_legs() -> Result<()> {
    let team = Trip::prepare("Ferry crew")?;
    let solo = Trip::prepare("Solo ferry")?;
    let ready = team.try_play(&["--status"])?;
    assert_eq!(ready["board"]["selected"], "ferry");
    assert!(ready["lobby"].is_null());
    for args in [
        &["--host", "ferry", "1"][..],
        &["--host", "ferry", "5"],
        &["--drill"],
        &["--join", "1", "--guide"],
        &["--status", "--guide"],
    ] {
        assert!(team.try_play(args).is_err());
    }
    assert!(!team.path("").exists());
    let first = team.try_play(&["--drill", "ferry,cliff", "--until", "59"])?;
    assert_eq!(first["board"]["held_at"], 59);
    assert_eq!(first["party"]["traffic"]["joined"], 3);
    assert!(first["home"].is_null());
    assert!(!team.path("Home").exists());
    assert_eq!(team.try_play(&["--status"])?["board"], first["board"]);
    assert!(team.try_play(&["--drill", "cliff"]).is_err());
    assert!(team.try_play(&["--join", "2", "--guide"]).is_err());
    assert!(!team.path("Trips/Trip-0002").exists());
    let partial = solo.try_play(&["--guide", "ferry", "--stop", "59"])?;
    assert_eq!(first["board"], partial["board"]);
    assert_eq!(
        fs::read(team.path("Trips/Trip-0001/active.json"))?,
        fs::read(solo.path("Trips/Trip-0001/active.json"))?
    );
    let crossing = team.try_play(&["--guide", "ferry"])?;
    assert_eq!(crossing["complete"], false);
    for invalid in [
        "ferry,ferry",
        "grove,cliff",
        "ferry,gone",
        "ferry,cliff,grove",
        "ferry,",
    ] {
        assert!(team.try_play(&["--drill", invalid]).is_err());
    }
    assert!(!team.path("Trips/Trip-0003").exists());
    let won = team.try_play(&["--drill", "ferry,cliff"])?;
    assert_eq!(won["home"]["published"], true);
    assert_eq!(won["party"]["traffic"]["receipts"], 3);
    assert_eq!(won["party"]["players"], 15);
    let one = solo.try_play(&["--guide", "ferry,cliff"])?;
    assert_eq!(won["head"], one["head"]);
    assert_eq!(won["home"]["receipt"], one["home"]["receipt"]);
    assert_eq!(won["home"]["tip"], one["home"]["tip"]);
    for i in 1..=3 {
        assert_eq!(
            fs::read(team.path("Trips/Trip-0003/party.json"))?,
            fs::read(team.path(&format!("Trips/Trip-0003/seat-{i}.json")))?
        );
    }
    assert!(team.try_play(&["--join", "1", "--guide"]).is_err());
    assert_eq!(
        team.try_play(&["--host", "cliff", "4"])?["home"]["published"],
        false
    );
    assert_eq!(fs::read_dir(team.path("Trips"))?.count(), 3);
    Ok(())
}

#[test]
fn an_aborted_lobby_is_closed_even_if_its_last_advertisement_survives() -> Result<()> {
    let trip = Trip::prepare("Closed voyage lobby")?;
    trip.try_play(&["--guide", "ferry", "--stop", "41"])?;
    let Adventure { book, .. } = open(Path::new(&trip.file), &trip.id)?;
    let (road, place) = journeys::restore(&trip.path("Trips"), &book)?;
    let out = place.unwrap();
    fs::create_dir(&out)?;
    let announce =
        crate::road::game::passage::boarding::announce(&trip.id, &out, &road, "ferry", 3)?;
    let lease = announce(42222, Some(101))?;
    let status = trip.try_play(&["--status"])?;
    assert_eq!(status["lobby"]["port"], 42222);
    assert_eq!(status["lobby"]["until"], 101);
    assert_eq!(status["board"]["held_at"], 41);
    for slot in ["0", "3", "4", "abc"] {
        assert!(trip.try_play(&["--join", slot, "--guide"]).is_err());
    }
    assert!(
        trip.try_play(&["--join", "1", "--guide", "--until", "102"])
            .is_err()
    );
    let bulletin = out.join("lobby.json");
    for key in ["game", "head", "active", "chapter"] {
        let mut data = status["lobby"].clone();
        data[key] = json!("mismatch");
        fs::write(&bulletin, serde_json::to_vec(&data)?)?;
        assert!(trip.try_play(&["--status"]).is_err());
    }
    fs::write(&bulletin, serde_json::to_vec(&status["lobby"])?)?;
    let later = trip.path("Trips/Trip-0004");
    fs::create_dir(&later)?;
    assert!(trip.try_play(&["--status"])?["lobby"].is_null());
    fs::remove_dir(later)?;
    drop(lease);
    assert!(trip.try_play(&["--status"])?["lobby"].is_null());
    assert!(trip.try_play(&["--join", "1", "--guide"]).is_err());
    assert_eq!(fs::read_dir(&out)?.count(), 2);
    let next = trip.try_play(&["--guide", "ferry"])?;
    assert_eq!(next["complete"], false);
    assert!(trip.path("Trips/Trip-0003/resume.json").exists());
    Ok(())
}
