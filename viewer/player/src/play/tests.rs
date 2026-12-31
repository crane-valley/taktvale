use super::*;
use crate::{look::Look, menu::Menu};
use taktvale_client::windows::player::pad;

struct Field {
    desk: Desk,
    ticks: u32,
}

impl Game for Field {
    const TITLE: &'static str = "Field";
    fn land(_: bool) -> Land {
        Land::default()
    }
    fn desk(&self) -> &Desk {
        &self.desk
    }
    fn desk_mut(&mut self) -> &mut Desk {
        &mut self.desk
    }
    fn button(&mut self, key: Key) -> Result<()> {
        if key == Key::P {
            self.desk.paused = !self.desk.paused
        }
        Ok(())
    }
    fn update(&mut self, _: Duration) -> Result<()> {
        self.ticks += 1;
        Ok(())
    }
    fn picture<R>(&self, _: [u32; 2], _: impl FnOnce(&gpu::Frame) -> R) -> Result<R> {
        unreachable!()
    }
    fn tick(&self) -> u32 {
        self.ticks
    }
    fn marker(&self) -> u64 {
        0
    }
}

fn still() -> Result<(Hand, Field, Frame)> {
    let camera = Camera::new(View::Orbit);
    let mut g = Field {
        desk: Desk::new(Menu::silent(&[]), camera, Look::default()),
        ticks: 0,
    };
    g.desk.paused = true;
    let mut frame = Frame {
        input: Input::default(),
        family: None,
        pad: pad::State::default(),
        step: Duration::from_millis(20),
    };
    (frame.input.size, frame.input.active) = ([1280, 720], true);
    let mut hand = Hand::default();
    assert!(changed(&mut hand, &mut g, &frame)?);
    Ok((hand, g, frame))
}
fn changed(hand: &mut Hand, g: &mut Field, frame: &Frame) -> Result<bool> {
    hand.stale = false;
    hand.turn(g, frame)?;
    Ok(hand.stale)
}

#[test]
fn a_still_world_is_drawn_again_only_after_a_change() -> Result<()> {
    let (mut hand, mut g, mut frame) = still()?;
    assert!(!changed(&mut hand, &mut g, &frame)?);
    frame.input.pointer = [40., 90.];
    assert!(!changed(&mut hand, &mut g, &frame)?);
    frame.input.size = [900, 700];
    assert!(changed(&mut hand, &mut g, &frame)?);
    assert!(!changed(&mut hand, &mut g, &frame)?);
    frame.input.wheel = [0., 1.];
    assert!(changed(&mut hand, &mut g, &frame)?);
    frame.input.wheel = [0.; 2];
    g.desk.paused = false;
    for _ in 0..2 {
        assert!(changed(&mut hand, &mut g, &frame)?)
    }
    let ticks = g.tick();
    assert!(ticks > 0);
    for shown in [false, true] {
        hand.sees(shown);
        assert!(!changed(&mut hand, &mut g, &frame)?);
        assert_eq!(g.tick(), ticks, "the device was away")
    }
    hand.sees(true);
    assert!(changed(&mut hand, &mut g, &frame)?);
    let ticks = g.tick();
    frame.input.active = false;
    assert!(changed(&mut hand, &mut g, &frame)?);
    assert!(!changed(&mut hand, &mut g, &frame)?);
    assert_eq!(g.tick(), ticks);
    Ok(())
}

#[test]
fn a_low_cap_of_frames_leaves_a_game_its_turns() {
    for cap in 1..=240 {
        assert!(cap * turns(cap) >= TURNS, "{cap}")
    }
    assert_eq!([240, 60, 30, 1].map(turns), [1, 1, 2, 60])
}

#[test]
fn a_tap_shorter_than_a_frame_acts_once_and_is_not_held() -> Result<()> {
    let (mut hand, mut g, mut frame) = still()?;
    frame.input.pressed.set(Key::P, true);
    assert!(changed(&mut hand, &mut g, &frame)?);
    assert!(!g.desk.paused && g.desk.controls.keys.is_empty());
    frame.input.pressed = Default::default();
    changed(&mut hand, &mut g, &frame)?;
    assert!(!g.desk.paused);

    frame.input.keys.set(Key::P, true);
    frame.input.pressed = frame.input.keys;
    changed(&mut hand, &mut g, &frame)?;
    assert!(g.desk.paused && g.desk.controls.keys.has(Key::P));
    changed(&mut hand, &mut g, &frame)?;
    assert!(
        !g.desk.paused,
        "released and pressed again within one frame"
    );
    frame.input.pressed = Default::default();
    frame.input.active = false;
    changed(&mut hand, &mut g, &frame)?;
    assert!(g.desk.controls.keys.is_empty());
    Ok(())
}
