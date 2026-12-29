//! Unsigned integers, timestamps, booleans and compact integers.

use sys::Ret;

use crate::types::*;
use crate::{json_expect_uint_text, json_expect_unquoted, FromJSON, JSONFormater, ToJSON};

macro_rules! impl_uint_json {
    ($($name:ty),+ $(,)?) => {
        $(
            impl ToJSON for $name {
                fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
                    self.uint().to_string()
                }
            }

            impl<C: Copy> FromJSON<C> for $name {
                fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
                    let v = json_expect_uint_text(json)?
                        .parse()
                        .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, format!("cannot parse {}", stringify!($name))))?;
                    *self = <$name>::from_checked(v).ok_or_else(|| {
                        sys::errc(sys::codes::INVALID_FORMAT, format!(
                            "{} value {} exceeds max {}",
                            stringify!($name),
                            v,
                            <$name>::MAX
                        ))
                    })?;
                    Ok(())
                }
            }
        )+
    };
}

impl_uint_json!(Uint1, Uint2, Uint3, Uint4, Uint5, Uint6, Uint7, Uint8, Uint10, Uint12, Uint16);

impl ToJSON for Timestamp {
    fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
        self.value().to_string()
    }
}

impl<C: Copy> FromJSON<C> for Timestamp {
    fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
        let value = json_expect_unquoted(json)?
            .parse()
            .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, "cannot parse Timestamp"))?;
        *self = Timestamp::from_checked(value)?;
        Ok(())
    }
}

impl ToJSON for Bool {
    fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
        if self.is_true() { "true" } else { "false" }.to_owned()
    }
}

impl<C: Copy> FromJSON<C> for Bool {
    fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
        *self = match json_expect_unquoted(json)?.trim() {
            "1" | "true" | "True" | "TRUE" => Bool::new(true),
            "0" | "false" | "False" | "FALSE" => Bool::new(false),
            other => return errf!("cannot parse Bool from {}", other),
        };
        Ok(())
    }
}

impl ToJSON for Fold64 {
    fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
        self.uint().to_string()
    }
}

impl<C: Copy> FromJSON<C> for Fold64 {
    fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
        *self = Fold64::from(
            json_expect_uint_text(json)?
                .parse()
                .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, "cannot parse Fold64"))?,
        )?;
        Ok(())
    }
}
