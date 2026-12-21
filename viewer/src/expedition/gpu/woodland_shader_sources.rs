//! One ordered input list for the reference renderer and offline compilation.
macro_rules! forest_sources {
    ($first:literal $(, $next:literal)* $(,)?) => {
        pub const PARTS: &[(&str, &str)] = &[
            (concat!("viewer/src/expedition/", $first), include_str!(concat!("../", $first))),
            $((concat!("viewer/src/expedition/", $next), include_str!(concat!("../", $next))),)*
        ];
        pub const SOURCE: &str = concat!(
            include_str!(concat!("../", $first)),
            $("\n", include_str!(concat!("../", $next)),)*
        );
    };
}
forest_sources!(
    "wind.wgsl",
    "gpu/woodland/view.wgsl",
    "gpu/woodland/lamps.wgsl",
    "gpu/woodland/layers.wgsl",
    "gpu/woodland/indirect.wgsl",
    "gpu/woodland/finish.wgsl",
    "gpu/woodland/history.wgsl",
    "particles.wgsl",
    "gpu/woodland/embers.wgsl",
);
