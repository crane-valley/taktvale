//! One portable adventure. The player owns the scene schema. A server can
//! recover the unmodified campaign without loading a graphics dependency.
use crate::{
    Result, book,
    record::{Reader, hash_bytes},
};
use taktvale_action::frontier::campaign::Book;

pub const FORMAT: &str = "TVGAME01";
pub const MAX_SCENE: usize = 16 * 1024;
pub(crate) const HEADER: usize = 8 + 4 + 4 + 32 + 32;
pub const MAX_GAME: usize = HEADER + book::MAX_BOOK + MAX_SCENE;
const _: () = assert!(MAX_GAME <= u32::MAX as usize);

pub struct Game<'a> {
    pub book: Book,
    pub product: &'a [u8],
    pub scene: &'a [u8],
    pub product_id: String,
    pub scene_id: String,
}

pub(crate) fn header(
    common: usize,
    visual: usize,
    product_id: blake3::Hash,
    scene_id: blake3::Hash,
) -> [u8; HEADER] {
    let mut out = [0; HEADER];
    out[..8].copy_from_slice(FORMAT.as_bytes());
    out[8..12].copy_from_slice(&(common as u32).to_le_bytes());
    out[12..16].copy_from_slice(&(visual as u32).to_le_bytes());
    out[16..48].copy_from_slice(product_id.as_bytes());
    out[48..].copy_from_slice(scene_id.as_bytes());
    out
}

/// Callers validate the scene against the exact campaign before publication.
pub fn cook(source: &Book, scene: &[u8]) -> Result<Vec<u8>> {
    if !(1..=MAX_SCENE).contains(&scene.len()) {
        return Err("game_scene_size");
    }
    let bytes = book::cook(source)?;
    let mut out = Vec::with_capacity(HEADER + bytes.len() + scene.len());
    out.extend(header(
        bytes.len(),
        scene.len(),
        blake3::hash(&bytes),
        blake3::hash(scene),
    ));
    out.extend(bytes);
    out.extend(scene);
    Ok(out)
}

/// Check the file identity, both sections, and the complete campaign. The
/// scene is still opaque and must pass the receiving player's own checks.
pub fn open<'a>(bytes: &'a [u8], expected: &str) -> Result<Game<'a>> {
    if !(HEADER..=MAX_GAME).contains(&bytes.len()) {
        return Err("game_size");
    }
    if hash_bytes(expected)? != *blake3::hash(bytes).as_bytes() {
        return Err("game_identity");
    }
    let mut r = Reader(bytes);
    if r.take(8)? != FORMAT.as_bytes() {
        return Err("game_format");
    }
    let common = r.number()? as usize;
    let visual = r.number()? as usize;
    if !(1..=book::MAX_BOOK).contains(&common)
        || !(1..=MAX_SCENE).contains(&visual)
        || HEADER + common + visual != bytes.len()
    {
        return Err("game_ranges");
    }
    let product_id = blake3::Hash::from_bytes(r.array()?).to_hex().to_string();
    let scene_digest = r.array::<32>()?;
    let product = r.take(common)?;
    let scene = r.take(visual)?;
    let actual = blake3::hash(scene);
    if scene_digest != *actual.as_bytes() {
        return Err("game_scene_identity");
    }
    let book = book::open(product, &product_id)?.book;
    Ok(Game {
        book,
        product,
        scene,
        product_id,
        scene_id: actual.to_hex().to_string(),
    })
}
