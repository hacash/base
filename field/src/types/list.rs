use std::ops::Deref;
use sys::Ret;

use crate::types::uint::{Uint1, Uint2};
use crate::{Decode, Encode, Reader};

macro_rules! list_w {
    ($name:ident, $len_ty:ty) => {
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name<T>(pub Vec<T>);

        impl<T> Deref for $name<T> {
            type Target = [T];

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl<'a, T> IntoIterator for &'a $name<T> {
            type Item = &'a T;
            type IntoIter = std::slice::Iter<'a, T>;

            fn into_iter(self) -> Self::IntoIter {
                self.0.iter()
            }
        }

        impl<T> $name<T> {
            pub fn from(v: Vec<T>) -> Ret<Self> {
                <$len_ty>::from_usize(v.len())?;
                Ok(Self(v))
            }
            pub fn as_vec(&self) -> &Vec<T> {
                &self.0
            }
            pub fn as_list(&self) -> &Vec<T> {
                self.as_vec()
            }
            // P1 exception: the name stays consistent with the as_list/as_vec
            // family; implementing the AsMut trait would change method
            // resolution at 28 call sites — the risk outweighs the benefit.
            #[allow(clippy::should_implement_trait)]
            pub fn as_mut(&mut self) -> &mut Vec<T> {
                &mut self.0
            }
            pub fn into_vec(self) -> Vec<T> {
                self.0
            }
            pub fn length(&self) -> usize {
                self.0.len()
            }
            pub fn push(&mut self, v: T) -> Ret<()> {
                <$len_ty>::from_usize(self.0.len() + 1)?;
                self.0.push(v);
                Ok(())
            }
            pub fn drop(&mut self, i: usize) -> Ret<T> {
                if i >= self.0.len() {
                    return errf!("list index overflow");
                }
                Ok(self.0.remove(i))
            }
        }

        impl<T: Encode> Encode for $name<T> {
            fn size(&self) -> usize {
                <$len_ty>::SIZE + self.0.iter().map(|v| v.size()).sum::<usize>()
            }

            fn encode_to(&self, out: &mut Vec<u8>) {
                <$len_ty>::from_usize(self.0.len())
                    .expect(concat!(stringify!($name), " length overflow"))
                    .encode_to(out);
                for v in &self.0 {
                    v.encode_to(out);
                }
            }
        }

        impl<T: Decode<C>, C: Copy> Decode<C> for $name<T> {
            fn validate(&self, ctx: C) -> sys::Ret<()> {
                for v in &self.0 {
                    v.validate(ctx)?;
                }
                Ok(())
            }
            fn decode(buf: &[u8], ctx: C) -> Ret<(Self, usize)> {
                let mut r = Reader::new(buf, ctx);
                let count = r.read::<$len_ty>()?.uint() as usize;
                // Limit the initial reservation on short input. Zero-byte
                // elements are valid, so the count still controls decoding.
                let mut vals = Vec::with_capacity(count.min(r.remaining()));
                for _ in 0..count {
                    vals.push(r.read()?);
                }
                Ok((Self(vals), r.used()))
            }
        }
    };
}

list_w!(ListW1, Uint1);
list_w!(ListW2, Uint2);
