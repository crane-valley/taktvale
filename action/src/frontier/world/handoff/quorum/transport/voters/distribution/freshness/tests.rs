use super::*;
use std::time::Duration;

#[test]
fn a_chain_of_hops_cannot_restart_the_confirmation_clock() -> Result<()> {
    let observation = Age::start();
    let local = |age: Age, ms, wall_ms| {
        age.at(
            age.instant + Duration::from_millis(ms),
            age.wall + Duration::from_millis(wall_ms),
        )
    };
    let prior = local(observation, 1_950, 1_940).unwrap();
    let published = Age::start().including(prior);
    assert_eq!(local(published, 12_990, 13_049), Some(MAX_AGE_MS - 1));
    assert_eq!(local(published, 13_050, 13_049), None);
    assert_eq!(local(published, 1, 86_400_000), None);
    assert_eq!(local(published.including(u64::MAX), 1, 1), None);
    assert_eq!(
        published.at(published.instant, published.wall - Duration::from_secs(1)),
        None
    );
    let just_before = observation.including(MAX_AGE_MS - 1);
    assert_eq!(
        just_before.at(
            just_before.instant + Duration::from_nanos(1),
            just_before.wall
        ),
        None
    );
    assert!(Age::start().including(MAX_AGE_MS).ms().is_err());
    Ok(())
}

#[test]
fn only_a_matching_pair_can_replenish_a_managed_confirmation() {
    let ack = |age_ms, id: &str| {
        Some(Timed {
            age_ms,
            value: Answer::Snapshot(id.into()),
        })
    };
    for preferred in [None, Some(1), Some(2), Some(3)] {
        for laggard in 0..3 {
            let mut votes = [ack(2, "a"), ack(700, "a"), ack(14_900, "a")];
            votes.rotate_right(laggard);
            let (_, slots, _, age) = majority(votes, preferred).unwrap();
            assert_eq!(slots, [1, 2, 3]);
            assert_eq!(age, 700);
            let mut votes = [ack(2, "b"), ack(700, "a"), ack(14_900, "a")];
            votes.rotate_right(laggard);
            let (_, slots, _, age) = majority(votes, preferred).unwrap();
            assert_eq!(slots.len(), 2);
            assert_eq!(age, 14_900);
        }
    }
    assert!(majority([ack(MAX_AGE_MS, "a"), ack(1, "a"), None], None).is_none());
    assert!(majority([ack(1, "a"), ack(1, "b"), ack(u64::MAX, "a")], None).is_none());
}
