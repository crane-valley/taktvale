#[cfg(feature = "host")]
mod frames {
    include!(concat!(env!("OUT_DIR"), "/frames.rs"));
}
pub mod frontier;
pub mod hunt;
#[cfg(feature = "host")]
pub mod observe;
#[cfg(feature = "host")]
pub mod party;
pub mod replay;
pub mod wilds;
