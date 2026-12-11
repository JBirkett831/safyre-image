//! A selection: how much of each picture pixel is chosen (0–255).

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub a: Vec<u8>,
}
