use crate::rig_data::{Batch, Book};
use crate::{
    Launch,
    acting::Pose,
    figures,
    mesh::{GLOW, Mesh, PLANT, WOOD},
    scene::Scene,
    scene::origin,
    session::{Session, centre, metres},
    structures,
    vector::{V, X, Y, Z},
};
use anyhow::{Result, anyhow};
use std::f32::consts::TAU;
use std::sync::LazyLock;
use taktvale_action::space3::Solid;

pub(super) mod freight;

pub fn place(game: &Session<'_>, solid: Solid) -> (V, V) {
    let c = metres(centre(solid), origin(game));
    (V(c.0, 0., c.2), metres(solid.max, solid.min))
}

fn route(mesh: &mut Mesh, game: &Session<'_>) {
    let root = origin(game);
    for w in game.route.windows(2) {
        let start = metres(w[0], root);
        let finish = metres(w[1], root);
        let delta = finish - start;
        let n = delta.unit();
        let a = n * 0.04;
        let b = n.cross(Y) * 0.021;
        for i in 0..6 {
            let c = start + delta * ((i as f32 + 0.5) / 6.) + Y * 0.035;
            mesh.quad(
                [c - a - b, c + a - b, c + a + b, c - a + b],
                Y,
                0x78ffed,
                GLOW,
            );
        }
    }
}

fn motes(mesh: &mut Mesh, c: V, time: f32) {
    for j in 0..10 {
        let phase = j as f32 * 2.4;
        let p = c
            + Z.offset(phase + time * 0.57) * (0.8 + 0.18 * phase.cos())
            + Y * (0.45 + 0.3 * (phase + time * 2.4).sin());
        let w = 0.006 + 0.009 * (phase + time * 2.5).cos().abs();
        mesh.tri([p - X * w, p + Y * w * 2., p + X * w], Z, 0xffdf77, GLOW);
    }
}

// The stage's plain pass expects linear colours, while workshop pigments are sRGB.
pub(super) fn book() -> Result<&'static Book> {
    static BOOK: LazyLock<Result<Book>> = LazyLock::new(|| {
        let mut book = Book::default();
        book.add_with(include_bytes!("../../art/crossing.tvr"), |point| {
            for value in &mut point[12..15] {
                *value = crate::mesh::linear_code(*value);
            }
        })?;
        Ok(book)
    });
    BOOK.as_ref()
        .map_err(|e| anyhow!("Load Crossing models: {e:#}"))
}

pub struct Cast {
    pub data: Vec<u8>,
    pub batch: Batch,
    pub poses: [Option<Pose>; 4],
}

impl Cast {
    pub fn triangles(&self) -> usize {
        self.data.len() / 120 + self.batch.vertices as usize / 3
    }
}

impl Launch {
    pub fn cast(&self, game: &Session<'_>, scene: &Scene, seat: Option<u8>) -> Result<Cast> {
        let poses = self.acting.sample(game, scene);
        let mesh = posed(game, seat, scene.path, &poses);
        let batch = Batch::assemble(&book()?.ranges, mesh.joints.into_iter(), 0)?;
        Ok(Cast {
            data: mesh.data,
            batch,
            poses,
        })
    }
}

#[cfg(test)]
pub fn draw(game: &Session<'_>, seat: Option<u8>, show_path: bool) -> Mesh {
    posed(game, seat, show_path, &[None; 4])
}

fn posed(game: &Session<'_>, seat: Option<u8>, show_path: bool, poses: &[Option<Pose>; 4]) -> Mesh {
    let mut mesh = Mesh::default();
    let world = &game.world;
    let state = &world.state;
    let hauling = world.hauling.zip(state.hauling);
    let t = game.tick();
    let seconds = t as f32 / 60.;
    let root = origin(game);
    if show_path {
        route(&mut mesh, game);
    }
    if state.supplies.felled_by.is_some() {
        let (p, sz) = place(game, world.log);
        structures::log(&mut mesh, p, sz);
        if let Some((_, stock)) = hauling {
            let shelter = place(game, world.shelter).0;
            freight::cache(&mut mesh, p, sz, shelter, stock.at_log);
        }
        let (p, sz) = place(game, world.tree);
        let r = sz.0.min(sz.2).min(0.42) * 0.53;
        mesh.taper(p, p + Y * 0.15, [r * 1.25, r], 9, 0x704028, WOOD);
        mesh.taper(
            p + Y * 0.15,
            p + Y * 0.16,
            [r * 0.91, r * 0.93],
            9,
            0xf3bb78,
            WOOD,
        );
        for i in 0..8 {
            let p = p + Z.offset(i as f32 * 2.4) * (r + 0.14);
            mesh.stone(p, V(0.036, 0.022, 0.029), 4, 0xc29452, WOOD);
        }
    } else {
        let (p, sz) = place(game, world.tree);
        structures::tree(&mut mesh, p, sz);
    }
    if state.supplies.built_by.is_some() {
        let (p, sz) = place(game, world.shelter);
        structures::shelter(&mut mesh, p, sz);
    } else {
        let (p, sz) = place(game, world.shelter);
        for i in [-1., 1.] {
            for j in [-1., 1.] {
                let q = p + V(sz.0 * i, 0., sz.2 * j) * 0.42;
                mesh.taper(q, q + Y * 0.18, [0.023, 0.019], 5, 0x8c552b, WOOD);
                mesh.tri(
                    [q + Y * 0.09, q + Y * 0.18, q + Y * 0.14 + X * 0.14],
                    Z,
                    0xe59432,
                    PLANT,
                );
            }
        }
    }
    if let (Some(rule), Some(fire)) = (world.survival, state.fire) {
        let centre = metres(rule.hearth, root);
        crate::hearth::draw(&mut mesh, centre, t, fire.lit(t));
        if show_path {
            let radius = rule.radius as f32 / taktvale_action::space3::METRE as f32;
            for j in 0..48 {
                let a = j as f32 * TAU / 48.;
                let p = centre + Y * 0.026 + Z.offset(a) * radius;
                let dx = X.offset(a) * (radius * 0.037);
                let dz = Z.offset(a) * (radius * 0.008).min(0.02);
                mesh.quad(
                    [p - dx - dz, p + dx - dz, p + dx + dz, p - dx + dz],
                    Y,
                    if fire.lit(t) { 0xffbc60 } else { 0xd1b7a4 },
                    GLOW,
                );
            }
        }
    }
    if let Some((rule, _)) = hauling {
        freight::depot(&mut mesh, metres(rule.depot, root), state.supplies.timber);
    }
    for (i, m) in game.workers.iter().enumerate() {
        let here = metres(state.players[i], root);
        let carried = hauling.map_or(0, |(_, stock)| stock.carried[i]);
        figures::worker(
            &mut mesh,
            i as u8 + 1,
            here,
            poses[i].unwrap_or(Pose {
                yaw: m.yaw,
                ..Pose::default()
            }),
            m.gait(t),
            m.work(t),
            carried,
        );
        if seat == Some(i as u8 + 1) {
            for k in 0..20 {
                let a = (k as f32) * TAU / 20.;
                let p = here + Y * 0.021 + Z.offset(a) * 0.31;
                let dx = X.offset(a) * 0.035;
                let dz = Z.offset(a) * 0.015;
                mesh.quad(
                    [p - dx - dz, p + dx - dz, p + dx + dz, p - dx + dz],
                    Y,
                    0xffed86,
                    GLOW,
                );
            }
        }
    }
    let fox = metres(state.creature, root);
    figures::fox(
        &mut mesh,
        fox,
        game.animal.yaw,
        game.animal.gait(t),
        seconds,
    );
    motes(&mut mesh, metres(world.goal, root), seconds);
    mesh
}
