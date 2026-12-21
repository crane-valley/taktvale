use super::{
    editor::{Command as C, Editor, Field, Snapshot, Tab},
    ink::{Pt, Rect},
    ui::{Entry, Layout, ROWS, Size},
};
use crate::{
    gpu::Mode,
    math::{Lens, V, metres},
};
use anyhow::{Context, Result};
use taktvale_action::space3::METRE;
use winit::keyboard::KeyCode as Key;

struct Gesture {
    hit: C,
    rect: Rect,
    origin: Pt,
    before: Snapshot,
    pan: bool,
    moved: bool,
    object: bool,
}
#[derive(Default)]
pub struct Input {
    pub cursor: Pt,
    pub entry: Option<Entry>,
    replace: bool,
    drag: Option<Gesture>,
}
fn ground(l: Lens, r: Rect, p: Pt, y: f32) -> Option<V> {
    let x = (p[0] - r.0) / r.2 * 2. - 1.;
    let z = 1. - (p[1] - r.1) / r.3 * 2.;
    let ray = l.forward + l.right * (x * l.aspect / l.focal) + l.up * (z / l.focal);
    if ray.1.abs() < 0.001 {
        return None;
    }
    let d = (y - l.eye.1) / ray.1;
    (Lens::NEAR..Lens::FAR)
        .contains(&d)
        .then_some(l.eye + ray * d)
}
fn seek(ed: &mut Editor, r: Rect, x: f32) -> Result<()> {
    let u = ((x - r.0) / r.2).clamp(0., 1.);
    ed.s.seek((u * ed.s.track.last() as f32).round() as u32)
}
fn changed(
    mut snap: Snapshot,
    lens: Lens,
    at: [i64; 3],
    pan: bool,
    dx: f32,
    dy: f32,
    zoom: f32,
) -> Result<Snapshot> {
    let anchors = snap.anchors(at);
    let shot = snap.camera_mut();
    let target = shot.target.resolve(&anchors)?;
    let v = lens.eye - target;
    let r = v.length();
    if pan {
        let shift = (lens.right * (-dx) + lens.up * dy) * (r * 0.00135);
        shot.eye.offset = (lens.eye + shift - anchors[&shot.eye.anchor]).array();
        shot.target.offset = (target + shift - anchors[&shot.target.anchor]).array();
    } else {
        let pitch = ((v.1 / r).asin() + dy * 0.005).clamp(-1.53, 1.53);
        let yaw = v.0.atan2(v.2) - dx * 0.005;
        let d = V(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let reach = (r * (-zoom * 0.101).exp()).clamp(0.16, 220.);
        shot.eye.offset = (target + d * reach - anchors[&shot.eye.anchor]).array();
    }
    Ok(snap)
}
fn delta(f: Field, dx: f32) -> f32 {
    match f {
        Field::Fov | Field::Roll => dx * 0.25,
        Field::XMove | Field::ZMove => (dx / 24.).round(),
        Field::Duration => (dx / 3.).round(),
        _ => dx * 0.015625,
    }
}
impl Input {
    pub fn editing(&self) -> bool {
        self.entry.is_some() || self.drag.is_some()
    }
    pub fn cancel(&mut self, ed: &mut Editor) -> Result<()> {
        self.entry = None;
        if let Some(d) = self.drag.take() {
            ed.restore(d.before)?;
        }
        Ok(())
    }
    pub fn commit_entry(&mut self, ed: &mut Editor) -> Result<()> {
        if let Some((field, text)) = &self.entry {
            let mut snap = ed.snapshot();
            let v = text.parse().context("Enter a number or press Escape")?;
            snap.set(*field, v)?;
            ed.change(snap)?;
            self.entry = None;
        }
        Ok(())
    }
    pub fn key(
        &mut self,
        ed: &mut Editor,
        key: Key,
        text: Option<&str>,
        ctrl: bool,
        shift: bool,
    ) -> Result<Option<C>> {
        if ed.pending.is_some() {
            return Ok(match key {
                Key::Enter | Key::NumpadEnter => Some(C::Accept),
                Key::Escape => Some(C::Reject),
                _ => None,
            });
        }
        if key == Key::Escape {
            self.cancel(ed)?;
            return Ok(None);
        }
        if self.drag.is_some() {
            return Ok(None);
        }
        if let Some((_, buf)) = &mut self.entry {
            match key {
                Key::Enter | Key::NumpadEnter => self.commit_entry(ed)?,
                Key::Backspace | Key::Delete => {
                    if self.replace {
                        buf.clear();
                    } else {
                        buf.pop();
                    }
                    self.replace = false;
                }
                Key::KeyA if ctrl => self.replace = true,
                _ if !ctrl => {
                    for c in text
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    {
                        if self.replace {
                            buf.clear();
                            self.replace = false;
                        }
                        if buf.len() < 13 {
                            buf.push(c);
                        }
                    }
                }
                _ => {}
            }
            return Ok(None);
        }
        let cmd = match (ctrl, key) {
            (true, Key::KeyS) => C::Save,
            (true, Key::KeyI) => C::Import,
            (true, Key::KeyZ) if shift => C::Redo,
            (true, Key::KeyZ) => C::Undo,
            (true, Key::KeyY) => C::Redo,
            (true, Key::KeyD) => C::Duplicate,
            (false, Key::F12) => C::Capture,
            (false, Key::F5) => C::Light,
            (false, Key::F1) => C::Mode(Mode::Colour),
            (false, Key::F2) => C::Mode(Mode::Depth),
            (false, Key::F3) => C::Mode(Mode::Contact),
            (false, Key::Space) => C::Play,
            (false, Key::Home) => C::Begin,
            (false, Key::End) => C::End,
            (false, Key::ArrowLeft) => C::Back,
            (false, Key::ArrowRight) => C::Forward,
            (false, Key::KeyC) => C::NextShot,
            (false, Key::KeyG) => C::Marks,
            (false, Key::Delete) if ed.count() != 0 => C::Remove,
            (false, Key::Insert) => C::Add,
            _ => return Ok(None),
        };
        Ok(Some(cmd))
    }
    pub fn begin(
        &mut self,
        ed: &mut Editor,
        layout: &Layout,
        size: Size,
        pan: bool,
    ) -> Result<Option<C>> {
        if self.drag.is_some() {
            return Ok(None);
        }
        if self.entry.is_some() {
            self.commit_entry(ed)?;
        }
        let Some((r, mut hit)) = layout.hit(self.cursor) else {
            return Ok(None);
        };
        if ed.pending.is_some() {
            return Ok(matches!(hit, C::Accept | C::Reject).then_some(hit));
        }
        let mut object = false;
        let mut rect = r;
        if pan {
            if !size.scene.inside(self.cursor) {
                return Ok(None);
            }
            hit = C::Move;
            rect = size.scene;
        }
        match hit {
            C::Seek | C::Move | C::Value(_) => {}
            C::Select(selection) if size.scene.inside(self.cursor) => {
                ed.handle(C::Select(selection))?;
                object = true;
                hit = C::Move;
                rect = size.scene;
            }
            cmd => return Ok(Some(cmd)),
        }
        ed.playing = false;
        self.drag = Some(Gesture {
            hit,
            rect,
            origin: self.cursor,
            before: ed.snapshot(),
            pan,
            moved: false,
            object,
        });
        if hit == C::Seek {
            seek(ed, rect, self.cursor[0])?;
        }
        Ok(None)
    }
    pub fn motion(&mut self, ed: &mut Editor, cursor: Pt) -> Result<()> {
        self.cursor = cursor;
        let Some(g) = &mut self.drag else {
            return Ok(());
        };
        if g.hit == C::Seek {
            return seek(ed, g.rect, cursor[0]);
        }
        let dx = cursor[0] - g.origin[0];
        let dy = cursor[1] - g.origin[1];
        if dx.hypot(dy) < 2. && !g.moved {
            return Ok(());
        }
        g.moved = true;
        let mut p = g.before.clone();
        match g.hit {
            C::Value(field) => {
                p.set(field, g.before.value(field) + delta(field, dx))?;
            }
            C::Move => {
                let lens = p.p.shot()?.lens(&p.anchors(ed.position()))?;
                if g.object
                    && let Some(point) = p.location()
                    && p.page != Tab::Shots
                {
                    let v = metres(point, [0; 3]);
                    let a = ground(lens, g.rect, g.origin, v.1)
                        .context("Move the camera above the object")?;
                    let b = ground(lens, g.rect, cursor, v.1)
                        .context("Keep the cursor on the ground plane")?;
                    let at = (v + b - a)
                        .array()
                        .map(|k| (k * METRE as f32).round() as i64);
                    p.move_to([at[0], point[1], at[2]]);
                } else {
                    p = changed(p, lens, ed.position(), g.pan, dx, dy, 0.)?;
                }
            }
            _ => {}
        }
        ed.restore(p)
    }
    pub fn end(&mut self, ed: &mut Editor) -> Result<()> {
        if let Some(g) = self.drag.take() {
            if let C::Value(f) = g.hit
                && !g.moved
            {
                self.entry = Some((f, g.before.value(f).to_string()));
                self.replace = true;
            } else if g.hit != C::Seek {
                ed.remember(g.before);
            }
        }
        Ok(())
    }
    pub fn wheel(&mut self, ed: &mut Editor, size: Size, amount: f32) -> Result<()> {
        if self.editing() || amount == 0. {
            return Ok(());
        }
        if let Some(review) = &mut ed.pending {
            let last = review.fields.len().saturating_sub(super::ui::REVIEW_ROWS);
            review.offset = (review.offset as isize - amount.clamp(-100., 100.).round() as isize)
                .clamp(0, last as isize) as usize;
            return Ok(());
        }
        if self.cursor[0] >= size.side {
            let last = ed.count().saturating_sub(ROWS);
            ed.offset = (ed.offset as isize - amount.clamp(-100., 100.).round() as isize)
                .clamp(0, last as isize) as usize;
        } else if size.scene.inside(self.cursor) {
            let s = changed(
                ed.snapshot(),
                ed.view()?,
                ed.position(),
                false,
                0.,
                0.,
                amount.clamp(-8., 8.),
            )?;
            ed.change(s)?;
        }
        Ok(())
    }
}
