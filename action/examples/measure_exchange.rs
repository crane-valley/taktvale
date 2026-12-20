use std::hint::black_box;
use std::time::Instant;
use taktvale_action::{Action, Arena, Command, Side};
fn main() {
    let mut arena = Arena::default();
    let mut commands = Vec::new();
    for i in 0..4 {
        let side = if i % 2 == 0 {
            Side::Player
        } else {
            Side::Enemy
        };
        let actor = arena.spawn(i, side, i % 2, i / 2, 12).unwrap();
        if side == Side::Player {
            commands.push(Command {
                actor,
                action: Action::Attack,
            });
        }
    }
    // Discard the first block to warm the allocator. No I/O inside a block.
    for block in 0..=5 {
        let start = Instant::now();
        for _ in 0..100000 {
            let mut a = black_box(arena);
            black_box(a.step(black_box(&commands)).unwrap());
            for _ in 0..3 {
                black_box(a.step(&[]).unwrap());
            }
            assert_eq!(a.ready_players().count(), 0);
        }
        let ns_per_tick = start.elapsed().as_nanos() / 400000;
        if block > 0 {
            println!("block={block} ns_per_tick={ns_per_tick}");
        }
    }
}
