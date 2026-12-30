#![cfg(windows)]
use std::{env, time::Duration};
use taktvale_conformance::{Act, Bench, Shaders, Stage, run, run_in_window, run_outside};
use taktvale_d3d12::{
    Options, Validation,
    gpu::{Barriers, Config, Direct3d12},
};
use taktvale_gpu::{Commands, Device, Error, Pace, Recording, SurfaceDesc};
use taktvale_shaders::Form;
use taktvale_shell::{Event, Shell};
use taktvale_windows::window::{self, Window};

mod outside;

fn bench<'a>(barriers: Barriers) -> Bench<'a, Direct3d12> {
    let open = move || {
        Direct3d12::open(Config {
            options: Options {
                validation: Validation::Debug,
                ..Default::default()
            },
            barriers,
            within: None,
        })
    };
    Bench {
        shaders: Shaders::compiled(Form::Dxil),
        open: Box::new(open),
        surface: |d, format, size| d.create_offscreen(format, size),
        shown: |d, surface| d.shown(surface),
        quiet: |d| match d.messages()? {
            0 => Ok(()),
            _ => Err(Error::invalid("the debug layer warned")),
        },
        window: None,
    }
}

fn stage(window: Window<'_>) -> Stage<'_, Direct3d12> {
    Stage {
        create: Box::new(move |d, desc| d.create_surface(&window, desc)),
        away: Box::new(|d, surface| d.destroy_surface(surface)),
        back: Box::new(move |d, _| {
            let desc = SurfaceDesc {
                formats: &[taktvale_gpu::Format::Bgra8Unorm],
                pace: Pace::Display,
            };
            d.create_surface(&window, &desc)
        }),
        act: Box::new(move |act| {
            match act {
                Act::Size(size) => taktvale_hand::resize(&window, size),
                Act::Minimise => taktvale_hand::minimise(&window),
                Act::Restore => taktvale_hand::restore(&window),
            }
            .unwrap();
            true
        }),
        seen: Box::new(move || taktvale_hand::picture(&window).unwrap()),
        notices: true,
    }
}

fn both(play: impl Fn(Barriers) -> Vec<String>) {
    let mut failed = vec![];
    for barriers in [Barriers::Newest, Barriers::States] {
        println!("{barriers:?}");
        let faults = play(barriers);
        failed.extend(faults.iter().map(|f| format!("{barriers:?}, {f}")))
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"))
}

#[test]
#[ignore = "needs a Direct3D 12 device, its debug layer and TAKTVALE_SHADERS_DXC"]
fn the_driver_does_what_the_contract_says() {
    both(|barriers| {
        let bench = bench(barriers);
        [run(&bench), run_outside::<_, outside::Own>(&bench)].concat()
    })
}

#[test]
#[ignore = "needs a Direct3D 12 device and its debug layer"]
fn commands_of_an_abandoned_recording_are_stale() {
    let mut d = (bench(Barriers::Newest).open)().unwrap();
    let abandoned = d.record().unwrap();
    let old = abandoned.commands().unwrap().finish();
    let refused = d.record().unwrap().submit([old]);
    assert!(matches!(refused, Err(Error::Stale(_))));
    let next = d.record().unwrap();
    let new = next.commands().unwrap().finish();
    next.submit([new]).unwrap();
}

#[test]
#[ignore = "as above, and a desktop to open a window on"]
fn a_window_does_what_the_contract_says() {
    let config = window::Config {
        title: "taktvale-d3d12".into(),
        size: [320, 240],
        full: false,
        activate: false,
        assets: env::temp_dir(),
        folder: env::temp_dir(),
    };
    window::run(&config, |shell| {
        let Some(Event::Shown(window)) = shell.next(Some(Duration::from_secs(5))) else {
            panic!("no window")
        };
        both(|barriers| {
            run_in_window(&Bench {
                window: Some(stage(window)),
                ..bench(barriers)
            })
        })
    })
    .unwrap()
}
