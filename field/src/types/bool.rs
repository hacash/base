use sys::Ret;

use crate::codec::{Decode, Encode};
use crate::types::fixed::Fixed1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Bool(Fixed1);

impl Bool {
    pub fn new(v: bool) -> Self {
        Self(Fixed1::from([if v { 1 } else { 0 }]))
    }

    pub fn is_true(&self) -> bool {
        self.0[0] != 0
    }
}

impl Encode for Bool {
    fn size(&self) -> usize {
        1
    }
    fn encode_to(&self, out: &mut Vec<u8>) {
        self.0.encode_to(out);
    }
}

impl<C: Copy> Decode<C> for Bool {
    fn validate(&self, _ctx: C) -> sys::Ret<()> {
        Ok(())
    }
    fn decode(buf: &[u8], _ctx: C) -> Ret<(Self, usize)> {
        let (v, n) = Fixed1::decode(buf, ())?;
        if v[0] > 1 {
            return normalf!("Bool value {} invalid", v[0]);
        }
        Ok((Self(v), n))
    }
}
