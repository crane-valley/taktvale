use super::*;

#[test]
fn live_motion_is_portable_even_when_the_camera_turns() -> Result<()> {
    let p = plan(&[])?;
    let mut walk = Walk::new(p, 0, true)?;
    walk.controls.keys.insert(Key::KeyW);
    for i in 0..300 {
        if i % 30 == 0 {
            walk.camera.orbit(0.28, 0.);
        }
        walk.next()?;
    }
    let Journey::Free(h) = &walk.game else {
        unreachable!()
    };
    let (data, w) = h.finish().map_err(|e| anyhow!(e))?;
    assert_eq!(data.ticks, 300);
    assert_eq!(w.tick(), 300);
    assert!(data.paths[0].legs.len() > 1);
    let mut replay = Walk::new(data.clone(), 0, false)?;
    replay.advance(300)?;
    assert_eq!(walk.game.actors(), replay.game.actors());
    Ok(())
}
