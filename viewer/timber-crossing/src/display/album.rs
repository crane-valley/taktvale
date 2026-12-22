use super::{
    Frame, Launch, Mesh, Scene, Session, Stage, actors::Cast, finish, lighting, options, sampling,
    world, write_png,
};
use crate::{
    publish,
    storyboard::album::{Proof, html},
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(crate) struct Album<'a> {
    root: &'a Path,
    stage: Stage,
    proof: Proof,
    next: usize,
}

impl<'a> Album<'a> {
    pub fn open(root: &'a Path, config: &Launch, land: &Mesh, count: usize) -> Result<Self> {
        let scene = &config.scene;
        fs::create_dir(root).context("Choose a new storyboard folder under an existing parent")?;
        let stage = super::dress(Stage::offscreen_sampled(
            scene.size,
            world(land, scene),
            options(config),
            sampling(scene),
        )?)?;
        Ok(Self {
            root,
            stage,
            proof: Proof::new(count)?,
            next: 0,
        })
    }

    pub fn capture(
        &mut self,
        game: &Session<'_>,
        scene: &Scene,
        actors: &Cast,
        shot: &mut Value,
    ) -> Result<()> {
        let pixels = self.stage.capture_posed(
            &Frame {
                light: lighting(game, scene),
                actors: &actors.data,
                overlay: &[],
            },
            actors.skin(),
        )?;
        let name = format!("frame-{:02}.png", self.next + 1);
        shot["thumbnail_px"] = json!(self.proof.add(self.next, &pixels)?);
        shot["image"] = json!(name);
        shot["rgba_sha256"] = json!(format!("{:x}", Sha256::digest(&pixels)));
        write_png(&self.root.join(name), scene.size, &pixels)?;
        self.next += 1;
        Ok(())
    }

    pub fn publish(mut self, config: &Launch, board: &mut Value) -> Result<()> {
        board["graphics"] = finish(&mut self.stage, config)?;
        board["rendered"] = json!(true);
        board["overview"] = json!("overview.png");
        write_png(
            &self.root.join("overview.png"),
            self.proof.size,
            &self.proof.pixels,
        )?;
        publish(
            &self.root.join("board.json"),
            &serde_json::to_vec_pretty(board)?,
        )?;
        publish(&self.root.join("index.html"), html(board)?.as_bytes())
    }
}
