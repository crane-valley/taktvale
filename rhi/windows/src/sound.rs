//! Sound on the default output of the player: a stream that a game fills, and
//! short clips on top of one.
mod clips;
mod device;
mod stream;

pub use clips::Clips;
pub use stream::{RATE, Status, Stream};
