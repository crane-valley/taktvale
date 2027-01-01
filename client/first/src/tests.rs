use super::*;
use std::time::{Duration, Instant};
use taktvale_client::{
    Wait,
    d3d12::{Adapter, Options, Validation},
    gpu::Acquired,
};

const SIZE: [u32; 2] = [96, 64];

#[test]
fn the_shape_is_where_the_game_says() {
    let options = Options {
        adapter: Adapter::Warp,
        validation: Validation::Off,
    };
    let mut device = Direct3d12::open(Config {
        options,
        ..Default::default()
    })
    .unwrap();
    let surface = device.create_offscreen(Format::Rgba8Unorm, SIZE).unwrap();
    let mut picture = Picture::new(&mut device, surface).unwrap();
    let mut seen = |at| {
        let game = Game { at, pull: 0. };
        let answer = picture.draw(&mut device, surface, &game.shape(SIZE));
        assert_eq!(answer.unwrap(), Acquired::Ready);
        let bytes = device.shown(surface).unwrap();
        let lit = |i: &usize| bytes[4 * i] > 128;
        let all: Vec<_> = (0..bytes.len() / 4).filter(lit).collect();
        let middle = |of: fn(usize) -> usize| {
            all.iter().map(|&i| of(i) as f32).sum::<f32>() / all.len() as f32
        };
        [middle(|i| i % 96), middle(|i| i / 96)]
    };
    for (at, [x, y]) in [([0.; 2], [48., 32.]), ([1., 0.5], [80., 16.])] {
        let [a, b] = seen(at);
        assert!(
            (a - x).abs() < 2. && (b - y).abs() < 2.,
            "{a} {b} at {at:?}"
        )
    }
}

#[test]
#[ignore = "needs a display adapter with Direct3D 12"]
fn the_game_goes_on_after_the_loss_of_its_device() {
    let config = window::Config {
        title: "first test".into(),
        size: window::Size::Pixels([320, 200]),
        full: false,
        activate: false,
        assets: PathBuf::new(),
        folder: PathBuf::new(),
    };
    run(&config, |client| {
        let window = client.window();
        let mut screen = Screen::open(|| open(window)).unwrap();
        let shape = Game::default().shape([320, 200]);
        let mut present = |frames: u32| {
            let (mut shown, mut wait, start) = (0, Wait::default(), Instant::now());
            while shown < frames {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{:?}",
                    screen.cause()
                );
                let input = client.frame(wait, None).input;
                let draw =
                    |o: &mut Open<_, Picture>| o.content.draw(&mut o.device, o.surface, &shape);
                shown += u32::from(screen.draw(&input, draw).unwrap() == Acquired::Ready);
                wait = screen.wait()
            }
            screen.cause().map(str::to_owned)
        };
        assert_eq!(present(5), None);
        taktvale_hand::remove_d3d12_device().unwrap();
        let cause = present(100).unwrap();
        println!("{cause}");
        assert!(cause.contains("device removed") && cause.contains("\"shape\""))
    })
    .unwrap()
}
