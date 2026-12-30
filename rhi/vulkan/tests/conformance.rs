use std::{env, sync::OnceLock};
use taktvale_conformance::{Bench, Shaders, run};
use taktvale_gpu::{Commands, Device, Error, Format, FormatTable, Recording, Support};
use taktvale_vulkan::{Checks, Config, Instance, Pick, Vulkan};

#[cfg(windows)]
mod outside;

/// One for all tests of the process, see `Instance`.
fn instance() -> &'static Instance {
    static ONE: OnceLock<Instance> = OnceLock::new();
    ONE.get_or_init(|| {
        let checks = Checks {
            core: true,
            sync: true,
            gpu: false,
        };
        Instance::open(checks).unwrap()
    })
}

#[cfg(windows)]
fn shaders() -> Shaders {
    Shaders::compiled(taktvale_shaders::Form::Spirv)
}
#[cfg(not(windows))]
fn shaders() -> Shaders {
    Shaders::folder(env::var_os("SHADERS").expect("SHADERS names what save_shaders wrote"))
}

/// WITHOUT=Astc is for the Android emulator, which freezes when a queue that
/// only copies writes such a texture. WITHOUT=StoreNone is a driver that writes
/// what a pass only reads.
fn within() -> Option<Support> {
    let without = env::var("WITHOUT").ok()?;
    let mut known = open(Config::default()).support().clone();
    if without == "StoreNone" {
        known.caps.sampled_depth_attachment = false;
        return Some(known);
    }
    let all = std::mem::replace(&mut known.formats, FormatTable::empty());
    let keeps = |f: &&Format| !format!("{f:?}").starts_with(&without);
    let set = |t: FormatTable, f: &Format| t.set(&[*f], all.uses(*f));
    known.formats = Format::ALL.iter().filter(keeps).fold(known.formats, set);
    Some(known)
}
fn open(config: Config) -> Vulkan {
    Vulkan::open(instance(), config).unwrap()
}

fn bench<'a>() -> Bench<'a, Vulkan> {
    bench_of(config())
}
fn config() -> Config {
    Config {
        pick: env::var("DEVICE").map_or(Pick::Best, Pick::Named),
        within: within(),
        ..Config::default()
    }
}
fn bench_of<'a>(config: Config) -> Bench<'a, Vulkan> {
    println!("{}", open(config.clone()).describe());
    Bench {
        shaders: shaders(),
        open: Box::new(move || Vulkan::open(instance(), config.clone())),
        surface: |d, format, size| d.create_offscreen(format, size),
        shown: |d, surface| d.shown(surface),
        quiet: |d| d.messages().map(|_| ()),
        window: None,
    }
}

#[test]
#[ignore = "needs the validation layer, TAKTVALE_SHADERS_DXC or SHADERS and a Vulkan device, DEVICE picks one by name"]
fn the_driver_does_what_the_contract_says() {
    #[allow(unused_mut)]
    let mut failed = run(&bench());
    #[cfg(windows)]
    {
        use taktvale_gpu::Beyond;
        let meshes = open(config()).support().beyond;
        let config = if meshes.contains(Beyond::MESH_SHADING) {
            outside::with_meshes(config())
        } else {
            config()
        };
        let bench = bench_of(config);
        failed.extend(taktvale_conformance::run_outside::<_, outside::Own>(&bench))
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"))
}

#[test]
#[ignore = "needs a Vulkan device"]
fn commands_of_an_abandoned_recording_are_stale() {
    let mut d = open(Config::default());
    let abandoned = d.record().unwrap();
    let old = abandoned.commands().unwrap().finish();
    let refused = d.record().unwrap().submit([old]);
    assert!(matches!(refused, Err(Error::Stale(_))));
    let next = d.record().unwrap();
    let new = next.commands().unwrap().finish();
    next.submit([new]).unwrap();
}

#[test]
#[ignore = "as above"]
fn a_device_without_an_extension_does_not_fit() {
    let config = Config {
        extensions: vec![c"VK_KHR_nobody_has_this"],
        ..config()
    };
    let refused = Vulkan::open(instance(), config).err().unwrap();
    assert!(matches!(refused, taktvale_gpu::Error::Unsupported(_)));
    assert!(refused.to_string().contains("VK_KHR_nobody_has_this"))
}

#[cfg(windows)]
#[test]
#[ignore = "as above, and a desktop to open a window on"]
fn a_window_does_what_the_contract_says() {
    use std::time::Duration;
    use taktvale_conformance::{Act, Stage, run_in_window};
    use taktvale_shell::{Event, Shell};
    use taktvale_windows::window;

    let config = window::Config {
        title: "taktvale-vulkan".into(),
        size: [320, 240],
        full: false,
        activate: false,
        assets: env::temp_dir(),
        folder: env::temp_dir(),
    };
    let failed = window::run(&config, |shell| {
        let Some(Event::Shown(window)) = shell.next(Some(Duration::from_secs(5))) else {
            panic!("no window")
        };
        run_in_window(&Bench {
            window: Some(Stage {
                create: Box::new(move |d: &mut Vulkan, desc| d.create_surface(&window, desc)),
                away: Box::new(|d, surface| d.set_window(surface, None)),
                back: Box::new(move |d, surface| {
                    d.set_window(surface, Some(&window))?;
                    Ok(surface)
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
            }),
            ..bench()
        })
    });
    let failed = failed.unwrap();
    assert!(failed.is_empty(), "{}", failed.join("\n"))
}

#[cfg(target_os = "android")]
#[test]
#[ignore = "as above"]
fn a_window_does_what_the_contract_says() {
    use std::cell::RefCell;
    use taktvale_conformance::{Act, Stage, run_in_window};
    use taktvale_hand::Reader;

    let size = [320, 240];
    let reader = RefCell::new(Reader::new(size).unwrap());
    let failed = run_in_window(&Bench {
        window: Some(Stage {
            create: Box::new(|d: &mut Vulkan, desc| d.create_surface(&*reader.borrow(), desc)),
            away: Box::new(|d, surface| {
                d.set_window(surface, None)?;
                reader.replace(Reader::new(size).unwrap());
                Ok(())
            }),
            back: Box::new(|d, surface| {
                d.set_window(surface, Some(&*reader.borrow()))?;
                Ok(surface)
            }),
            act: Box::new(|act| match act {
                Act::Size(size) => reader.borrow().resize(size).is_ok(),
                Act::Minimise => false,
                Act::Restore => true,
            }),
            seen: Box::new(|| reader.borrow().picture().unwrap()),
            notices: false,
        }),
        ..bench()
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"))
}
