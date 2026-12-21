use super::{
    editor::{Command as C, Editor, Field, Selection, Tab},
    example,
    input::Input,
    project::{Edit, Kind, Patch, Project, Prop, Session, Time},
    ui::{Layout, Size},
};
use serde_json::json;
use taktvale_action::{
    room3::{Leg, Room},
    space3::METRE,
};
use winit::keyboard::KeyCode;

fn lotus() -> Editor {
    Editor::new(example("lotus").unwrap())
}
fn patch(ed: &Editor) -> Patch {
    Patch {
        version: 1,
        base: ed.p().id(),
        edits: vec![Edit::Light { light: Time::Night }, Edit::Seek { tick: 25 }],
    }
}
#[test]
fn both_templates_replay_headlessly_and_serialize() {
    for name in ["lotus", "tor"] {
        let s = example(name).unwrap();
        assert!(s.track.complete);
        assert!(s.track.returns.is_empty());
        let scene = s.track.room.scene();
        let bytes = serde_json::to_vec_pretty(scene).unwrap();
        assert_eq!(Room::read(&bytes).unwrap().scene(), scene);
        let next: Project =
            serde_json::from_slice(&serde_json::to_vec_pretty(&s.project).unwrap()).unwrap();
        assert_eq!(s.report(), Session::new(next).unwrap().report());
    }
}
#[test]
fn a_failed_edit_never_changes_the_playhead_or_earlier_fields() {
    let mut ed = lotus();
    let before = ed.s.report();
    for edit in [
        Edit::RemoveCamera {
            name: ed.p().camera.clone(),
        },
        Edit::Seek { tick: 397 },
        Edit::Prop {
            prop: Prop {
                id: 1,
                kind: Kind::Stone,
                at: [i64::MIN; 3],
            },
        },
        Edit::RemoveProp { id: 1 },
        Edit::Route { legs: vec![] },
        Edit::Leg {
            index: 400,
            leg: ed.p().route[0].clone(),
        },
    ] {
        let mut v = patch(&ed);
        v.edits.push(edit);
        assert!(ed.review(v).is_err());
        assert_eq!(ed.s.report(), before);
        assert!(ed.undo.is_empty() && ed.pending.is_none());
    }
    for count in [0, 65] {
        let mut v = patch(&ed);
        v.edits = (0..count).map(|_| Edit::Seek { tick: 5 }).collect();
        assert!(ed.review(v).is_err());
    }
    for malformed in [
        json!({"op":"seek","tick":1,"ignore":true}),
        json!({"op":"light","light":"pink"}),
        json!({"op":"prop","prop":{"id":0,"kind":"jade","at":[0,1]}}),
    ] {
        assert!(serde_json::from_value::<Edit>(malformed).is_err());
    }
}
#[test]
fn preview_is_explicit_discardable_and_undoable() {
    let mut ed = lotus();
    let before = ed.s.report();
    let stale = patch(&ed);
    ed.review(patch(&ed)).unwrap();
    let next = ed.s.report();
    let fields = &ed.pending.as_ref().unwrap().fields;
    assert_eq!(fields.len(), 2);
    assert!(
        fields
            .iter()
            .any(|f| f.path == "/tick" && f.before == 112 && f.after == 25)
    );
    assert_ne!(before, next);
    assert_eq!(before["trajectory"], next["trajectory"]);
    assert!(ed.undo.is_empty());
    ed.decide(false).unwrap();
    assert_eq!(before, ed.s.report());
    ed.review(patch(&ed)).unwrap();
    ed.decide(true).unwrap();
    assert!(ed.review(stale).is_err());
    assert_eq!(next, ed.s.report());
    ed.handle(C::Undo).unwrap();
    assert_eq!(before, ed.s.report());
    ed.handle(C::Redo).unwrap();
    assert_eq!(next, ed.s.report());
    ed.handle(C::Undo).unwrap();
    ed.handle(C::Light).unwrap();
    assert!(ed.redo.is_empty());
}
#[test]
fn lamp_changes_light_and_step_changes_collision() {
    let mut ed = lotus();
    let before = ed.s.report();
    let mut prop = Prop {
        id: 3,
        kind: Kind::Jade,
        at: [0, 4 * METRE, 0],
    };
    ed.s.apply([Edit::Prop { prop }]).unwrap();
    assert_eq!(before["trajectory"], ed.s.report()["trajectory"]);
    assert_eq!(before["layout"], ed.s.report()["layout"]);
    assert_ne!(before["revision"], ed.s.report()["revision"]);
    prop.kind = Kind::Stone;
    ed.s.apply([Edit::Prop { prop }]).unwrap();
    assert_ne!(before["layout"], ed.s.report()["layout"]);
    assert_ne!(before["trajectory"], ed.s.report()["trajectory"]);
    let scene = ed.s.track.room.scene();
    let body = scene.solids.iter().find(|v| v.id == 1003).unwrap();
    assert_eq!(body.max, [METRE, 4 * METRE, METRE]);
    assert_eq!(body.min, [-METRE, 7 * METRE / 2, -METRE]);
    ed.s.apply([Edit::RemoveProp { id: 3 }]).unwrap();
    assert_eq!(before, ed.s.report());
}
#[test]
fn leg_edit_recomputes_pickups_and_return_then_undo_recovers_at_any_tick() {
    let mut ed = lotus();
    assert_eq!(ed.s.track.jumps, [278, 321]);
    assert_eq!(
        ed.s.track.digest,
        "fada221aee06ef832f175e3d9bf87638c96bac844f691ba4c40887dbe823c02c"
    );
    ed.handle(C::Select(Selection::Leg(2))).unwrap();
    let before = ed.s.report();
    ed.handle(C::Jump).unwrap();
    assert_eq!(ed.s.track.returns, [309]);
    assert_eq!(ed.s.track.pickups.len(), 3);
    assert!(!ed.s.track.complete);
    ed.handle(C::End).unwrap();
    ed.handle(C::Undo).unwrap();
    assert_eq!(ed.s.report(), before);
}
#[test]
fn reject_a_camera_that_degenerates_later() {
    let mut ed = lotus();
    let sample = ed.s.track.positions[390];
    let mut shot = ed.p().shot().unwrap().clone();
    shot.eye.anchor = "origin".into();
    shot.eye.offset = sample.map(|n| n as f32 / METRE as f32);
    shot.target.anchor = "traveller".into();
    shot.target.offset = [0.; 3];
    assert!(shot.lens(&ed.p().anchors(ed.position())).is_ok());
    assert!(ed.s.apply([Edit::Camera { shot }]).is_err());
}
#[test]
fn long_routes_scroll_and_single_tick_playback_stops() {
    let mut ed = lotus();
    let leg = Leg {
        ticks: 1,
        x: 0,
        z: 0,
        jump: false,
    };
    ed.s.apply([Edit::Route {
        legs: vec![leg.clone(); 128],
    }])
    .unwrap();
    ed.handle(C::Page(Tab::Route)).unwrap();
    assert_eq!(ed.selected, Selection::Leg(112));
    assert!(ed.offset <= 112 && ed.offset + super::ui::ROWS > 112);
    ed.handle(C::Select(Selection::Leg(127))).unwrap();
    assert_eq!(ed.offset, 120);
    ed.handle(C::Remove).unwrap();
    assert_eq!(ed.p().tick, 126);
    for _ in 0..70 {
        ed.handle(C::Jump).unwrap();
    }
    assert_eq!(ed.undo.len(), 64);
    let mut s = lotus();
    s.s.apply([Edit::Route { legs: vec![leg] }, Edit::Seek { tick: 0 }])
        .unwrap();
    s.handle(C::Play).unwrap();
    s.update(std::time::Duration::from_secs(1)).unwrap();
    assert!(!s.playing);
    assert_eq!(s.p().tick, 0);
}
#[test]
fn dragging_empty_space_orbits_while_an_object_is_selected() {
    let mut ed = lotus();
    ed.handle(C::Page(Tab::Props)).unwrap();
    ed.handle(C::Add).unwrap();
    let size = Size::new([1600, 960], 1.);
    let mut input = Input::default();
    let mut layout = Layout::default();
    layout.hits.push((size.scene, C::Move));
    let before = ed.snapshot();
    input.motion(&mut ed, [630., 445.]).unwrap();
    input.begin(&mut ed, &layout, size, false).unwrap();
    input.motion(&mut ed, [667., 461.]).unwrap();
    assert_ne!(ed.p().cameras, before.p.cameras);
    assert_eq!(ed.p().props, before.p.props);
    input
        .key(&mut ed, KeyCode::Escape, None, false, false)
        .unwrap();
    assert_eq!(ed.p(), &before.p);
    assert_eq!(ed.undo.len(), 1);
    let mut after = ed.snapshot();
    after.set(Field::Position(0), 80.125).unwrap();
    ed.change(after).unwrap();
    assert_eq!(ed.p().props[0].at[0], 80 * METRE + METRE / 8);
}
