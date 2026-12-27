use crate::{
    math::{Lens, V},
    mesh::Mesh,
};
use serde_json::{Value, json};

pub use crate::mesh::Mode;

pub struct Frame<'a> {
    pub lens: Lens,
    pub focus: V,
    pub seconds: f32,
    pub mode: Mode,
    pub moving: &'a Mesh,
    pub overlay: &'a [u8],
    #[cfg(not(fir_creek_standalone))]
    #[cfg(alder_standalone)]
    pub(crate) settings: Option<&'a crate::player_services::Menu>,
}

pub fn distribution(mut times: Vec<u64>) -> Value {
    times.sort_unstable();
    let q = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    json!({"p50":q(50),"p95":q(95),"p99":q(99),"max":q(100),
        "over_60hz":times.iter().filter(|&&t|t>1_000_000_000/60).count()})
}
