//! Read consecutive fields from one borrowed buffer.

use crate::Decode;
use sys::Ret;

pub struct Reader<'a, C> {
    buf: &'a [u8],
    pos: usize,
    ctx: C,
}

impl<'a, C: Copy> Reader<'a, C> {
    pub fn context(&self) -> C {
        self.ctx
    }
    pub fn new(buf: &'a [u8], ctx: C) -> Self {
        Self { buf, pos: 0, ctx }
    }

    pub fn read<T: Decode<C>>(&mut self) -> Ret<T> {
        let ctx = self.ctx;
        self.read_with(|buf| T::decode(buf, ctx))
    }

    /// Bounds-check and advance the cursor without returning the skipped bytes.
    pub fn skip(&mut self, n: usize) -> Ret<()> {
        // Compare before adding so even an oversized length cannot wrap the cursor.
        let remaining = self.remaining();
        if n > remaining {
            return normalf!("buffer too short: need {} got {}", n, remaining);
        }
        self.pos += n;
        Ok(())
    }

    pub fn read_bytes(&mut self, n: usize) -> Ret<&'a [u8]> {
        let start = self.pos;
        self.skip(n)?;
        Ok(&self.buf[start..self.pos])
    }

    /// Decode from the remaining slice via `decode`, then advance by the
    /// reported byte count. Dynamic dispatch still takes `&[u8]`.
    pub fn read_with<T, F>(&mut self, decode: F) -> Ret<T>
    where
        F: FnOnce(&[u8]) -> Ret<(T, usize)>,
    {
        let (value, used) = decode(&self.buf[self.pos..])?;
        self.skip(used)?;
        Ok(value)
    }

    pub fn used(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }
}
