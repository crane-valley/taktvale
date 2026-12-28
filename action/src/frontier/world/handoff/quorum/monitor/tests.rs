use super::*;

#[test]
fn a_late_owner_gets_only_one_window_and_only_after_an_outage() {
    let mut state = Recovery::default();
    let now = Instant::now();
    let window = Duration::from_secs(15);
    assert!(!state.defer(now, false, || window));
    state = Recovery::Paused;
    assert!(state.defer(now, false, || window));
    let last = now + window - Duration::from_millis(1);
    assert!(state.defer(last, false, || window));
    assert!(!state.defer(now + window, false, || window));
    assert!(!state.defer(now + window + PERIOD, false, || window));

    state = Recovery::Paused;
    assert!(state.defer(now, false, || window));
    assert!(!state.defer(now + PERIOD, true, || window));
    assert!(!state.defer(now + PERIOD * 2, false, || window));

    state = Recovery::Paused;
    assert!(state.defer(now, false, || window));
    assert!(!state.defer(now + PERIOD, false, || Duration::ZERO));
    assert!(!state.defer(now + PERIOD * 2, false, || window));
    state = Recovery::Paused;
    assert!(!state.defer(now, false, || Duration::ZERO));
}
