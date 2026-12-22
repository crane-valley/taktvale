use sha2::{Digest, Sha256};
use std::{env, fs, process::Command};

fn main() {
    let mut hash = Sha256::new();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "src/lib.rs",
        "src/frontier.rs",
        "src/frontier/crew.rs",
        "src/frontier/crew/store.rs",
        "src/frontier/crew/host.rs",
        "src/frontier/crew/guest.rs",
        "src/frontier/journal.rs",
        "src/scenario/crossing.rs",
        "src/scenario/frontier.rs",
        "src/frontier/field.rs",
        "src/frontier/mission.rs",
        "src/frontier/land.rs",
        "src/frontier/guide.rs",
        "src/frontier/compose.rs",
        "examples/emberford-cues.json",
        "src/frontier/report.rs",
        "examples/emberford.json",
        "src/wilds.rs",
        "src/wilds/feed.rs",
        "src/wilds/herd.rs",
        "src/wilds/hike.rs",
        "src/wilds/view.rs",
        "src/scenario/wilds.rs",
        "examples/ridgewater.json",
        "src/camp.rs",
        "src/scenario/camp.rs",
        "src/camp/order.rs",
        "src/camp/regions.rs",
        "src/camp/economy.rs",
        "src/camp/store.rs",
        "src/camp/store/codec.rs",
        "src/publication.rs",
        "src/camp/store/image.rs",
        "src/bin/taktvale-camp.rs",
        "examples/alder-reach.json",
        "src/party/codec.rs",
        "src/party/tape.rs",
        "src/party.rs",
        "src/bin/taktvale-party.rs",
        "src/bin/party/frontier.rs",
        "src/bin/party/frontier/store.rs",
        "src/party/host.rs",
        "src/party/client.rs",
        "src/hunt.rs",
        "src/hunt/control.rs",
        "src/hunt/guardian.rs",
        "src/hunt/bellback.physics.json",
        "../physics/compound/Cargo.toml",
        "../physics/compound/src/lib.rs",
        "../physics/compound/src/coords.rs",
        "../physics/compound/src/asset.rs",
        "../physics/compound/src/geometry.rs",
        "../physics/compound/src/geometry/ray.rs",
        "../physics/compound/src/movement.rs",
        "../physics/compound/src/world.rs",
        "../physics/compound/src/world/motion.rs",
        "../physics/compound/src/world/ray.rs",
        "src/hunt/transcript.rs",
        "src/scenario/hunt.rs",
        "src/hunt/data.rs",
        "src/hunt/strike.rs",
        "examples/bellback.json",
        "src/save.rs",
        "src/session.rs",
        "src/space3.rs",
        "src/crossing.rs",
        "src/crossing/plan.rs",
        "src/crossing/replay.rs",
        "src/crossing/transport.rs",
        "src/bin/party/crossing.rs",
        "examples/timber-crossing.json",
        "src/navigation.rs",
        "src/navigation/search.rs",
        "src/bin/party/route.rs",
        "examples/log-crossing.json",
        "src/room3.rs",
        "src/scenario/room3.rs",
        "examples/lantern-tor.json",
        "src/prediction.rs",
        "src/world.rs",
        "src/world/ring.rs",
        "src/wire.rs",
        "src/wire/codec.rs",
        "src/scenario/session.rs",
        "src/scenario/audit.rs",
        "examples/session.json",
        "src/main.rs",
        "src/commands.rs",
        "src/mcp.rs",
        "src/mcp/message.rs",
        "src/scenario.rs",
        "src/scenario/checkpoint.rs",
        "src/compare.rs",
        "src/scenario/reduce.rs",
        "src/scenario/playtest.rs",
        "src/artifact.rs",
        "src/windup.rs",
        "examples/crossfire.json",
        "scenario.schema.json",
        "compare.schema.json",
    ] {
        println!("cargo:rerun-if-changed={path}");
        let data = fs::read(path).expect("read action build input");
        hash.update((data.len() as u64).to_le_bytes());
        hash.update(data);
    }
    let version = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-V")
        .output()
        .expect("rustc version");
    assert!(version.status.success());
    println!(
        "cargo:rustc-env=ACTION_RUSTC={}",
        String::from_utf8(version.stdout).unwrap().trim()
    );
    println!("cargo:rustc-env=ACTION_SOURCE={:x}", hash.finalize());
    for key in ["TARGET", "PROFILE"] {
        println!("cargo:rustc-env=ACTION_{key}={}", env::var(key).unwrap());
    }
}
