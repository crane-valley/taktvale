#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Mode {
    Colour = 0,
    Depth = 1,
    Contact = 2,
}
