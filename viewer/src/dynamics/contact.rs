use super::{Body, Environment, Frame, Simulation, Spin, Vec3, metres};

use taktvale_compound::{
    Channel, Channels, Geometry, METRE, Point, Pose, Response, Result, Rig, Shape, World,
};

impl Body {
    fn resolve(&mut self, point: Vec3, push: Vec3, normal: Vec3, depth: f64) {
        if self.fixed || depth <= 0. {
            return;
        }
        let Some(local) = self.pin else {
            self.project(point - self.pose.at, push);
            return;
        };
        // A suspended hem has no translation freedom. Swing the contact
        // point onto the tangent plane while keeping the seam attached.
        let pivot = self.pose.point(local);
        let lever = point - pivot;
        let length = lever.length();
        if length > 1e-9 {
            let y = lever.dot(normal);
            let angle =
                ((y + depth) / length).clamp(-1., 1.).asin() - (y / length).clamp(-1., 1.).asin();
            let mut axis = lever.cross(normal);
            if axis.dot(axis) < 1e-18 {
                // Exact vertical alignment admits any tangent. Pick one
                // deterministically so a hanging weight can lift off the floor.
                let seed = if normal.2.abs() < 0.8 {
                    Vec3::Z
                } else {
                    Vec3::X
                };
                axis = normal.cross(seed);
            }
            self.turn(axis.unit() * angle);
            self.pose.at = pivot - self.pose.rotation.apply(local);
        }
    }
}

#[derive(Clone, Copy)]
struct Surface {
    friction: f64,
    bounce: f64,
}

impl Surface {
    fn read(rig: &Rig, id: &str) -> Self {
        let m = rig.asset().materials.iter().find(|m| m.id == id).unwrap();
        Self {
            friction: f64::from(m.friction_permille) / 1000.,
            bounce: f64::from(m.restitution_permille) / 1000.,
        }
    }

    fn pair(self, other: Self) -> Self {
        Self {
            friction: (self.friction * other.friction).sqrt(),
            bounce: self.bounce.max(other.bounce),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Capsule {
    ends: [Vec3; 2],
    radius: f64,
    surface: Surface,
    pub(super) channels: Channels,
}

impl Capsule {
    pub(super) fn read(rig: &Rig, s: &Shape, centre: Vec3) -> Result<Self> {
        let (length, radius) = match s.geometry {
            Geometry::Sphere { radius } => (0, radius),
            Geometry::Capsule {
                radius,
                half_length,
            } => (half_length, radius),
            _ => return Err(format!("{} needs a sphere or capsule for simulation", s.id)),
        };
        let [x, y, z, w] = s.rotation.0.map(f64::from);
        let axis = Spin::quaternion(Vec3(x, y, z), w).apply(metres([0, length, 0]));
        let offset = metres(s.center) - centre;
        Ok(Self {
            ends: [offset - axis, offset + axis],
            radius: radius as f64 / METRE as f64,
            surface: Surface::read(rig, &s.material),
            channels: s.channels,
        })
    }

    fn placed(self, frame: Frame) -> Collider {
        Collider {
            standing: false,
            ends: self.ends.map(|p| frame.point(p)),
            radius: self.radius,
            surface: self.surface,
            channels: self.channels,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Collider {
    standing: bool,
    ends: [Vec3; 2],
    radius: f64,
    surface: Surface,
    channels: Channels,
}

fn local_point(p: Point, origin: Point) -> Vec3 {
    Vec3::from(std::array::from_fn(|i| {
        (i128::from(p[i]) - i128::from(origin[i])) as f64 / METRE as f64
    }))
}

pub(super) fn obstacles(rig: &Rig, pose: &Pose, origin: Point) -> Result<Vec<Collider>> {
    let mut world = World::default();
    world.place("environment", rig, pose)?;
    let local = |p| local_point(p, origin);
    let mut out = vec![];
    for s in world.shapes() {
        if s.channels.ragdoll != Response::Block && s.channels.cloth != Response::Block {
            continue;
        }
        let ends = match s.hull {
            [p] => [local(*p); 2],
            [a, b] => [local(*a), local(*b)],
            _ => return Err(format!("unsupported simulation blocker {}", s.body)),
        };
        out.push(Collider {
            standing: false,
            ends,
            radius: s.radius as f64 / METRE as f64,
            channels: s.channels,
            surface: Surface::read(rig, s.material),
        });
    }
    Ok(out)
}

/// Minimize squared distance on two closed segments. A sphere has zero span.
fn nearest([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> [Vec3; 2] {
    let u = b - a;
    let v = d - c;
    let w = a - c;
    let uu = u.dot(u);
    let uv = u.dot(v);
    let vv = v.dot(v);
    let uw = u.dot(w);
    let vw = v.dot(w);
    let det = uu * vv - uv * uv;
    let mut s = if det > 1e-12 * uu * vv {
        ((uv * vw - vv * uw) / det).clamp(0., 1.)
    } else {
        0.
    };
    let t = if vv > 0. {
        ((vw + uv * s) / vv).clamp(0., 1.)
    } else {
        0.
    };
    if uu > 0. {
        s = ((uv * t - uw) / uu).clamp(0., 1.)
    }
    [a + u * s, c + v * t]
}

#[derive(Clone, Copy)]
pub(super) struct Contact {
    a: usize,
    b: Option<usize>,
    floor: bool,
    point: Vec3,
    normal: Vec3,
    depth: f64,
    material: Surface,
    approach: f64,
}

impl Contact {
    fn delta(&self, bodies: &[Body], axis: Vec3) -> (Vec3, f64) {
        let a = &bodies[self.a];
        let ra = self.point - a.pose.at;
        let mut speed = a.velocity_at(ra);
        let mut response = a.response(ra, axis);
        if let Some(i) = self.b {
            let b = &bodies[i];
            let rb = self.point - b.pose.at;
            speed = speed - b.velocity_at(rb);
            response = response + b.response(rb, axis);
        }
        (speed, axis.dot(response))
    }

    fn solve(mut self, sim: &mut Simulation, last: bool) {
        if self.depth < -0.0005 {
            return;
        }
        let (velocity, mass) = self.delta(&sim.bodies, self.normal);
        if mass <= 0. {
            return;
        }
        self.approach = velocity.dot(self.normal);
        let push = self.normal * (self.depth.max(0.) / mass);
        let a = &mut sim.bodies[self.a];
        a.resolve(self.point, push, self.normal, self.depth);
        if let Some(i) = self.b {
            let b = &mut sim.bodies[i];
            b.resolve(self.point, -push, -self.normal, self.depth);
        }
        if last {
            sim.contacts.push(self)
        }
    }

    pub(super) fn apply(self, bodies: &mut [Body]) {
        let (speed, weight) = self.delta(bodies, self.normal);
        let normal = speed.dot(self.normal);
        let target = if self.approach < -0.6 {
            -self.approach * self.material.bounce
        } else {
            0.
        };
        let mut impulse = self.normal * ((target - normal).max(0.) / weight);
        let slip = speed - self.normal * normal;
        let speed = slip.length();
        if speed > 1e-8 {
            let tangent = slip * (1. / speed);
            let (_, lateral) = self.delta(bodies, tangent);
            // Include the support impulse already supplied by position projection.
            let limit =
                self.material.friction * (target - normal.min(self.approach)).max(0.) / weight;
            impulse = impulse - tangent * (speed / lateral).min(limit);
        }
        let a = &mut bodies[self.a];
        a.impulse(self.point - a.pose.at, impulse);
        if let Some(i) = self.b {
            let b = &mut bodies[i];
            b.impulse(self.point - b.pose.at, -impulse);
        }
    }
}

fn collide(a: usize, b: Option<usize>, left: Collider, right: Collider) -> Option<Contact> {
    let [p, q] = nearest(left.ends, right.ends);
    let r = left.radius + right.radius;
    let delta = p - q;
    if delta.dot(delta) > (r + 0.0005).powi(2) {
        return None;
    }
    let d = delta.length();
    let normal = if d > 1e-9 { delta * (1. / d) } else { Vec3::X };
    Some(Contact {
        a,
        b,
        floor: false,
        point: p - normal * left.radius,
        normal,
        depth: r - d,
        material: left.surface.pair(right.surface),
        approach: 0.,
    })
}

impl Environment {
    /// Keep the movement capsule fixed. A falling body cannot push its owner.
    pub(crate) fn stand(&mut self, walker: taktvale_compound::Walk, origin: Point) -> Result<()> {
        let capsule = walker.capsule()?;
        self.blockers.push(Collider {
            standing: true,
            ends: [capsule.a, capsule.b].map(|p| local_point(p, origin)),
            radius: capsule.radius as f64 / METRE as f64,
            channels: Channels {
                ragdoll: Response::Block,
                ..Default::default()
            },
            surface: Surface {
                friction: 0.72,
                bounce: 0.038,
            },
        });
        Ok(())
    }

    /// Use the current shapes directly in the shared local court frame.
    pub fn follow(&mut self, sim: &Simulation) {
        self.blockers.clear();
        for body in &sim.bodies {
            self.blockers
                .extend(body.shapes.iter().map(|c| c.placed(body.pose)));
        }
    }
}

impl Simulation {
    pub(super) fn solve_contacts(&mut self, env: &Environment, last: bool) {
        for i in 0..self.bodies.len() {
            if self.bodies[i].fixed {
                continue;
            }
            let layer = if self.bodies[i].cloth {
                Channel::Cloth
            } else {
                Channel::Ragdoll
            };
            for k in 0..self.bodies[i].shapes.len() {
                let shape = self.bodies[i].shapes[k];
                for j in 0..self.bodies.len() {
                    if i == j
                        || (!self.bodies[i].cloth && self.bodies[j].cloth)
                        || self.disabled[i] & (1 << j) != 0
                        || (j < i && !self.bodies[j].fixed)
                    {
                        continue;
                    }
                    let channel = if self.bodies[j].cloth {
                        Channel::Cloth
                    } else {
                        layer
                    };
                    if shape.channels.get(channel) != Response::Block {
                        continue;
                    }
                    for n in 0..self.bodies[j].shapes.len() {
                        let other = self.bodies[j].shapes[n];
                        if other.channels.get(channel) == Response::Block
                            && let Some(c) = collide(
                                i,
                                Some(j),
                                shape.placed(self.bodies[i].pose),
                                other.placed(self.bodies[j].pose),
                            )
                        {
                            c.solve(self, last);
                        }
                    }
                }
                if shape.channels.get(layer) != Response::Block {
                    continue;
                }
                for &wall in &env.blockers {
                    if wall.channels.get(layer) == Response::Block
                        && let Some(mut c) =
                            collide(i, None, shape.placed(self.bodies[i].pose), wall)
                    {
                        // An extended claw can already overlap a player when
                        // control transfers from animation. Limit the position
                        // correction per contact to 0.6 m/s across all sweeps.
                        if wall.standing {
                            c.depth = c.depth.min(0.6 * super::DT / super::SWEEPS as f64);
                        }
                        c.solve(self, last);
                    }
                }
                for end in
                    shape
                        .ends
                        .iter()
                        .take(if shape.ends[0] == shape.ends[1] { 1 } else { 2 })
                {
                    let p = self.bodies[i].pose.point(*end) - Vec3::Y * shape.radius;
                    Contact {
                        a: i,
                        b: None,
                        floor: true,
                        point: p,
                        normal: Vec3::Y,
                        depth: env.floor - p.1,
                        material: shape.surface,
                        approach: 0.,
                    }
                    .solve(self, last);
                }
            }
        }
    }

    /// Contact with a standing character never emits floor dust.
    pub(crate) fn support(&self, body: usize) -> Option<Vec3> {
        self.contacts
            .iter()
            .find(|c| c.a == body && c.floor)
            .map(|c| c.point)
    }

    pub fn lowest_point(&self) -> Option<f64> {
        self.bodies
            .iter()
            .filter(|b| !b.fixed)
            .flat_map(|b| {
                b.shapes.iter().map(|s| {
                    let [a, c] = s.ends.map(|p| b.pose.point(p).1);
                    a.min(c) - s.radius
                })
            })
            .reduce(f64::min)
    }
}
