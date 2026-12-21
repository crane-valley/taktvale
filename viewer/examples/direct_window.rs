//! A bounded flip-chain lifecycle check. It does not touch other windows.
#![forbid(unsafe_code)]

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    use anyhow::{Context, Result, ensure};
    use std::sync::Arc;
    use taktvale_d3d12::{Options, Presentation, Presenter, Validation};
    use winit::{
        application::ApplicationHandler,
        dpi::PhysicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::{Window, WindowId},
    };

    #[derive(Default)]
    struct Check {
        result: Option<Result<()>>,
        show: bool,
        validation: Validation,
    }
    impl Check {
        fn run(&self, events: &ActiveEventLoop) -> Result<()> {
            let window = Arc::new(
                events.create_window(
                    Window::default_attributes()
                        .with_title("Taktvale direct queue check")
                        .with_inner_size(PhysicalSize::new(640, 360))
                        .with_visible(self.show)
                        .with_active(false),
                )?,
            );
            let mut display = Presenter::new(
                window.clone(),
                [640, 360],
                Options {
                    validation: self.validation,
                    ..Default::default()
                },
            )?;
            let mut submitted = 0;
            let mut occluded = 0;
            for [w, h] in [[640, 360], [801, 453], [0, 0], [801, 453], [640, 360]] {
                if w != 0 {
                    let _ = window.request_inner_size(PhysicalSize::new(w, h));
                }
                display.resize([w, h])?;
                for n in 0..8 {
                    let status = display.clear([0.014, 0.055, 0.08 + n as f32 * 0.002, 1.])?;
                    ensure!(
                        (status == Presentation::Suspended) == (w == 0),
                        "Zero extent handling"
                    );
                    match status {
                        Presentation::Submitted => submitted += 1,
                        Presentation::Occluded => occluded += 1,
                        Presentation::Suspended => {}
                    }
                }
            }
            let warnings = display.finish()?;
            println!(
                "{}",
                serde_json::json!({"submitted":submitted,"occluded":occluded,"suspended":8,"warnings":warnings})
            );
            ensure!(
                submitted + occluded == 32 && warnings == 0,
                "Check presentation and debug messages"
            );
            Ok(())
        }
    }
    impl ApplicationHandler for Check {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            self.result = Some(self.run(events));
            events.exit();
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let mut app = Check::default();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--debug" => app.validation = Validation::Debug,
            "--gpu-validation" => app.validation = Validation::Gpu,
            "--show" => app.show = true,
            _ => anyhow::bail!("Expected [--show] [--debug|--gpu-validation]"),
        }
    }
    EventLoop::new()?.run_app(&mut app)?;
    app.result.context("Window check did not run")?
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Direct window check requires Windows x64")
}
