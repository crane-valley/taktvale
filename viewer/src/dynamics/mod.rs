//! Fixed-rate secondary rigid bodies for presentation. Inputs and outputs stay
//! local to one integer world origin. No transforms feed back into gameplay.
mod contact;
mod math;
#[cfg(test)]
mod tests;

use contact::{Capsule, Collider, Contact, obstacles};
pub use math::{Frame, Spin, Vec3};
use taktvale_compound::{METRE, Point, Pose, Response, Result, Rig};

const SUBSTEPS: usize = 3;
const DT: f64 = 1. / (60 * SUBSTEPS) as f64;
const SWEEPS: usize = 6;
const GRAVITY: Vec3 = Vec3(0., -9.81, 0.);

fn metres(p: Point) -> Vec3 {
    Vec3::from(p.map(|x| x as f64 / METRE as f64))
}

#[derive(Clone, Copy, Debug)]
pub enum Drive {
    /// Target bone frame at the end of this tick.
    Animated(Frame),
    Free,
    /// Air velocity in m/s at the body's centre. A suspended panel can
    /// spring back to an animated seam until released.
    Wind {
        air: Vec3,
        rest: Option<Spin>,
    },
}

#[derive(Default)]
pub struct Environment {
    /// Relative to the simulation origin, in metres.
    pub floor: f64,
    blockers: Vec<Collider>,
}

impl Environment {
    /// Replace the posed blockers atomically. World subtraction precedes conversion.
    pub fn place(&mut self, rig: &Rig, pose: &Pose, origin: Point) -> Result<()> {
        self.blockers = obstacles(rig, pose, origin)?;
        Ok(())
    }
}

#[derive(Clone)]
struct Body {
    centre: Vec3,
    inv_mass: f64,
    inv_inertia: Vec3,
    shapes: Vec<Capsule>,
    cloth: bool,
    pin: Option<Vec3>,
    fixed: bool,
    pose: Frame,
    velocity: Vec3,
    spin: Vec3,
    previous: Frame,
    start: Frame,
}

impl Body {
    fn bone(&self) -> Frame {
        Frame {
            at: self.pose.point(-self.centre),
            ..self.pose
        }
    }

    fn move_to(&mut self, frame: Frame) {
        self.pose = Frame {
            at: frame.point(self.centre),
            ..frame
        };
    }

    fn weight(&self) -> f64 {
        if self.fixed { 0. } else { self.inv_mass }
    }

    fn inertia(&self, v: Vec3) -> Vec3 {
        if self.fixed {
            return Vec3::ZERO;
        }
        let q = self.pose.rotation;
        q.apply(q.inverse().apply(v).scale(self.inv_inertia))
    }

    fn response(&self, r: Vec3, n: Vec3) -> Vec3 {
        n * self.weight() + self.inertia(r.cross(n)).cross(r)
    }

    fn velocity_at(&self, r: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(r)
    }

    fn impulse(&mut self, r: Vec3, impulse: Vec3) {
        if self.fixed {
            return;
        }
        self.velocity = self.velocity + impulse * self.weight();
        self.spin = self.spin + self.inertia(r.cross(impulse));
    }

    fn turn(&mut self, delta: Vec3) {
        self.pose.rotation = Spin::from_turn(delta.limit(0.24)) * self.pose.rotation;
    }

    fn project(&mut self, r: Vec3, delta: Vec3) {
        if !self.fixed {
            self.pose.at = self.pose.at + delta * self.inv_mass;
            self.turn(self.inertia(r.cross(delta)));
        }
    }

    fn derive_velocity(&mut self) {
        self.velocity = ((self.pose.at - self.previous.at) * (1. / DT)).limit(14.);
        self.spin =
            ((self.pose.rotation * self.previous.rotation.inverse()).turn() * (1. / DT)).limit(24.);
    }

    fn predict(&mut self, motion: Drive, t: f64) {
        self.previous = self.pose;
        if let Drive::Animated(target) = motion {
            self.move_to(self.start.mix(target, t));
            self.derive_velocity();
            return;
        }
        let (drag, air, angular) = match motion {
            Drive::Wind {
                air,
                rest: Some(target),
            } => {
                let deflection = (target * self.pose.rotation.inverse()).turn();
                self.spin = self.spin + deflection * (165. * DT);
                (5.5, air, 13.)
            }
            Drive::Wind { air, rest: None } => (5.5, air, 4.),
            _ => (0.45, Vec3::ZERO, 2.2),
        };
        self.velocity =
            ((self.velocity + (GRAVITY + air * drag) * DT) * (1. / (1. + drag * DT))).limit(14.);
        self.spin = (self.spin * (1. / (1. + angular * DT))).limit(24.);
        self.pose.at = self.pose.at + self.velocity * DT;
        self.turn(self.spin * DT);
    }
}

#[derive(Clone)]
struct Link {
    parent: usize,
    child: usize,
    a: Vec3,
    b: Vec3,
    lower: Vec3,
    upper: Vec3,
    reference: Spin,
}

impl Link {
    fn solve(&self, bodies: &mut [Body]) {
        let [a, b] = bodies.get_disjoint_mut([self.parent, self.child]).unwrap();
        if a.fixed && b.fixed {
            return;
        }
        // Angular bounds are components of the shortest rotation vector
        // in the parent's frame. This avoids a choice of Euler order.
        let qa = a.pose.rotation * self.reference;
        let relative = qa.inverse() * b.pose.rotation;
        let angle = relative.turn();
        let limited = angle.clamp(self.lower, self.upper);
        if limited != angle {
            let error = qa.apply((Spin::from_turn(limited) * relative.inverse()).turn());
            let n = error.unit();
            let ia = a.inertia(n);
            let ib = b.inertia(n);
            let lambda = error.length() / n.dot(ia + ib).max(1e-15);
            if !a.fixed {
                a.turn(ia * -lambda);
            }
            if !b.fixed {
                b.turn(ib * lambda);
            }
        }
        let ra = a.pose.rotation.apply(self.a);
        let rb = b.pose.rotation.apply(self.b);
        let gap = b.pose.at + rb - a.pose.at - ra;
        // Solve the three coupled anchor axes together. An offset impulse
        // translates the centre of mass and rotates about it.
        let response = |n| a.response(ra, n) + b.response(rb, n);
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(response);
        let det = x.dot(y.cross(z));
        if det > 0. {
            let force = Vec3(
                gap.dot(y.cross(z)),
                gap.dot(z.cross(x)),
                gap.dot(x.cross(y)),
            ) * (1. / det);
            a.project(ra, force);
            b.project(rb, -force);
        }
        // A fixed pin leaves only the orientation free. A point solve can
        // rotate the bob back past a stop, so finish about the pin itself.
        if a.fixed || b.fixed {
            let angle = ((a.pose.rotation * self.reference).inverse() * b.pose.rotation).turn();
            let clamped = angle.clamp(self.lower, self.upper);
            if angle != clamped {
                if a.fixed {
                    b.pose.rotation = a.pose.rotation * self.reference * Spin::from_turn(clamped);
                } else {
                    a.pose.rotation =
                        b.pose.rotation * Spin::from_turn(-clamped) * self.reference.inverse();
                }
            }
            let gap = b.pose.point(self.b) - a.pose.point(self.a);
            if a.fixed {
                b.pose.at = b.pose.at - gap;
            } else {
                a.pose.at = a.pose.at + gap;
            }
        }
    }
}

/// All arrays use Rig::asset().bodies order, sorted by the compound compiler.
#[derive(Clone)]
pub struct Simulation {
    bodies: Vec<Body>,
    links: Vec<Link>,
    disabled: Vec<u64>,
    contacts: Vec<Contact>,
}

impl Simulation {
    pub fn new(rig: &Rig, frames: &[Frame]) -> Result<Self> {
        let asset = rig.asset();
        if asset.bodies.len() != frames.len() || !frames.iter().all(|p| p.valid()) {
            return Err("expected one finite local frame per body".into());
        }
        let mut bodies = Vec::with_capacity(frames.len());
        for (spec, frame) in asset.bodies.iter().zip(frames) {
            let centre = metres(spec.mass.center);
            let mut shapes = Vec::new();
            for s in &spec.shapes {
                if s.channels.ragdoll == Response::Block || s.channels.cloth == Response::Block {
                    shapes.push(Capsule::read(rig, s, centre)?);
                }
            }
            if shapes.is_empty() {
                return Err(format!("{} needs a ragdoll or cloth blocker", spec.id));
            }
            let cloth = shapes.iter().all(|s| s.channels.ragdoll != Response::Block);
            let mut body = Body {
                centre,
                inv_mass: 1000. / f64::from(spec.mass.grams),
                inv_inertia: Vec3::from(spec.mass.inertia_g_cm2.map(|v| 1e7 / v as f64)),
                shapes,
                cloth,
                pin: None,
                fixed: false,
                pose: *frame,
                velocity: Vec3::ZERO,
                spin: Vec3::ZERO,
                previous: *frame,
                start: *frame,
            };
            body.move_to(*frame);
            bodies.push(body);
        }
        let index = |id: &str| asset.bodies.iter().position(|b| b.id == id).unwrap();
        let radians = |v: [i16; 3]| Vec3::from(v.map(|x| f64::from(x).to_radians()));
        if asset
            .joints
            .iter()
            .any(|j| bodies[index(&j.parent)].cloth && !bodies[index(&j.child)].cloth)
        {
            return Err("a cloth-only body cannot parent a ragdoll".into());
        }
        let mut disabled = vec![0; frames.len()];
        let links = asset
            .joints
            .iter()
            .map(|j| {
                let parent = index(&j.parent);
                let child = index(&j.child);
                if bodies[child].cloth && !bodies[parent].cloth {
                    bodies[child].pin = Some(metres(j.child_anchor) - bodies[child].centre);
                }
                if !j.collide {
                    disabled[parent] |= 1 << child;
                    disabled[child] |= 1 << parent;
                }
                Link {
                    parent,
                    child,
                    a: metres(j.parent_anchor) - bodies[parent].centre,
                    b: metres(j.child_anchor) - bodies[child].centre,
                    lower: radians(j.lower_deg),
                    upper: radians(j.upper_deg),
                    reference: Spin::default(),
                }
            })
            .collect();
        Ok(Self {
            bodies,
            links,
            disabled,
            contacts: vec![],
        })
    }

    /// Start free motion in the last articulated pose, with one 60 Hz sample
    /// of velocity. Artists can stretch a limb or offset a socket. Resolve
    /// that mismatch once at handoff instead of applying a correction impulse.
    /// This mode reads joint stops as excursions from the captured pose.
    pub fn release(rig: &Rig, previous: &[Frame], now: &[Frame]) -> Result<Self> {
        if previous.len() != now.len() || !previous.iter().all(|p| p.valid()) {
            return Err("expected one previous pose per released body".into());
        }
        let mut sim = Self::new(rig, now)?;
        for (body, last) in sim.bodies.iter_mut().zip(previous) {
            if body.cloth {
                return Err("only rigid links can use a captured rest pose".into());
            }
            // A scripted snap between attack targets must not launch the rig.
            body.velocity = ((body.pose.at - last.point(body.centre)) * 60.).limit(3.5);
            body.spin = ((body.pose.rotation * last.rotation.inverse()).turn() * 60.).limit(3.);
        }
        for link in &mut sim.links {
            if Vec3::ZERO.clamp(link.lower, link.upper) != Vec3::ZERO {
                return Err("release limits must contain the captured pose".into());
            }
            let a = sim.bodies[link.parent].pose;
            let b = sim.bodies[link.child].pose;
            let pivot = (a.point(link.a) + b.point(link.b)) * 0.5;
            link.a = a.local(pivot);
            link.b = b.local(pivot);
            link.reference = a.rotation.inverse() * b.rotation;
        }
        Ok(sim)
    }

    pub fn poses(&self) -> impl ExactSizeIterator<Item = Frame> + '_ {
        self.bodies.iter().map(Body::bone)
    }

    /// Apply N s at a point in the local simulation space on release from animation.
    pub fn impulse(&mut self, index: usize, at: Vec3, impulse: Vec3) -> Result<()> {
        let b = self.bodies.get_mut(index).ok_or("unknown body")?;
        if !(0.0..=1e8).contains(&at.dot(at)) || !(0.0..=1e10).contains(&impulse.dot(impulse)) {
            return Err("invalid impulse".into());
        }
        b.fixed = false;
        b.impulse(at - b.pose.at, impulse);
        Ok(())
    }

    /// Damped torsion about aligned parent/child axes. The pair receives
    /// equal and opposite angular impulses once per accepted game tick.
    pub(crate) fn tension(&mut self, parent: usize, child: usize, stiffness: f64, damping: f64) {
        let [a, b] = self.bodies.get_disjoint_mut([parent, child]).unwrap();
        let angle = (a.pose.rotation * b.pose.rotation.inverse()).turn();
        let impulse = (angle * stiffness + (a.spin - b.spin) * damping) * (1. / 60.);
        a.spin = a.spin - a.inertia(impulse);
        b.spin = b.spin + b.inertia(impulse);
    }

    /// Advance exactly one 60 Hz tick, including ticks skipped by the renderer.
    pub fn tick(&mut self, drives: &[Drive], world: &Environment) -> Result<()> {
        if self.bodies.len() != drives.len()
            || !world.floor.is_finite()
            || world.floor.abs() > 10000.
            || !drives.iter().all(|drive| match drive {
                Drive::Animated(f) => f.valid(),
                Drive::Wind { air, rest } => {
                    air.dot(*air) <= 1e4 && rest.is_none_or(|q| q.turn().length().is_finite())
                }
                Drive::Free => true,
            })
        {
            return Err("invalid local dynamics inputs".into());
        }
        let mut active = [false; 2];
        for (body, drive) in self.bodies.iter_mut().zip(drives) {
            body.start = body.bone();
            active[usize::from(body.cloth)] |= !matches!(drive, Drive::Animated(_));
        }
        for step in 1..=SUBSTEPS {
            self.contacts.clear();
            for (body, drive) in self.bodies.iter_mut().zip(drives) {
                body.predict(*drive, step as f64 / SUBSTEPS as f64);
            }
            // A cloth-only body takes contact and joint corrections from its
            // wearer. It cannot prop up the ragdoll or deflect the weapon.
            for cloth in [false, true] {
                if !active[usize::from(cloth)] {
                    continue;
                }
                let start = self.contacts.len();
                for (b, d) in self.bodies.iter_mut().zip(drives) {
                    b.fixed = b.cloth != cloth || matches!(d, Drive::Animated(_));
                }
                for sweep in 0..SWEEPS {
                    for link in &self.links {
                        if self.bodies[link.child].cloth == cloth {
                            link.solve(&mut self.bodies)
                        }
                    }
                    self.solve_contacts(world, sweep + 1 == SWEEPS);
                }
                for b in &mut self.bodies {
                    if !b.fixed {
                        b.derive_velocity()
                    }
                    if !b.pose.valid() {
                        return Err("body escaped local simulation frame".into());
                    }
                }
                for c in &self.contacts[start..] {
                    c.apply(&mut self.bodies)
                }
            }
        }
        for (b, d) in self.bodies.iter_mut().zip(drives) {
            b.fixed = matches!(d, Drive::Animated(_));
        }
        Ok(())
    }

    pub fn joint_error(&self) -> f64 {
        self.links
            .iter()
            .map(|j| {
                let a = &self.bodies[j.parent];
                let b = &self.bodies[j.child];
                if a.fixed && b.fixed {
                    return 0.;
                }
                (a.pose.point(j.a) - b.pose.point(j.b)).length()
            })
            .fold(0., f64::max)
    }

    pub fn contact_count(&self) -> usize {
        self.contacts.len()
    }
}
