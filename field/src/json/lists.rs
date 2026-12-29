//! Encode and decode length-prefixed field lists as JSON arrays.

use sys::Ret;

use crate::types::*;
use crate::{json_split_array, FromJSON, JSONFormater, ToJSON};

macro_rules! impl_list_json {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<T: ToJSON> ToJSON for $name<T> {
                fn to_json_fmt(&self, fmt: &JSONFormater) -> String {
                    let mut s = String::new();
                    s.push('[');
                    for (i, v) in self.0.iter().enumerate() {
                        if i > 0 {
                            s.push(',');
                        }
                        s.push_str(&v.to_json_fmt(fmt));
                    }
                    s.push(']');
                    s
                }
            }

            impl<T: Default + FromJSON<C>, C: Copy> FromJSON<C> for $name<T> {
                fn from_json(&mut self, json: &str, ctx: C) -> Ret<()> {
                    let items = json_split_array(json)?;
                    let mut values = Vec::with_capacity(items.len());
                    for item in items {
                        let mut v = T::default();
                        v.from_json(item, ctx)?;
                        values.push(v);
                    }
                    *self = Self::from(values)?;
                    Ok(())
                }
            }
        )+
    };
}

impl_list_json!(ListW1, ListW2);
