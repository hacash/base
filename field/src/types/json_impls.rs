use sys::Ret;

use crate::json::{
    json_decode_binary, json_expect_uint_text, json_expect_unquoted, json_split_array, FromJSON,
    JSONBinaryFormat, JSONFormater, ToJSON,
};
use crate::types::*;

macro_rules! impl_uint_json {
    ($($name:ty),+ $(,)?) => {
        $(
            impl ToJSON for $name {
                fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
                    self.uint().to_string()
                }
            }

            impl FromJSON for $name {
                fn from_json(&mut self, json: &str) -> Ret<()> {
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

impl FromJSON for Timestamp {
    fn from_json(&mut self, json: &str) -> Ret<()> {
        let value = json_expect_unquoted(json)?
            .parse()
            .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, "cannot parse Timestamp"))?;
        *self = Timestamp::from_checked(value)?;
        Ok(())
    }
}

impl<const N: usize> ToJSON for Fixed<N> {
    fn to_json_fmt(&self, fmt: &JSONFormater) -> String {
        if N == 1 {
            return self.0[0].to_string();
        }
        let mut s = String::with_capacity(2 + N * 2);
        s.push('"');
        match fmt.binary {
            JSONBinaryFormat::Hex => {
                s.push_str("0x");
                s.push_str(&hex::encode(self.0));
            }
            JSONBinaryFormat::Base64 => {
                use base64::prelude::*;
                s.push_str("b64:");
                s.push_str(&BASE64_STANDARD.encode(self.0));
            }
        }
        s.push('"');
        s
    }
}

impl<const N: usize> FromJSON for Fixed<N> {
    fn from_json(&mut self, json: &str) -> Ret<()> {
        if N == 1 && !json.trim().starts_with('"') {
            self.0[0] = json_expect_unquoted(json)?
                .parse()
                .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, "cannot parse Fixed1"))?;
            return Ok(());
        }
        let data = json_decode_binary(json)?;
        if data.len() != N {
            return errf!(
                "Fixed<{}> size invalid: expected {} bytes, got {}",
                N,
                N,
                data.len()
            );
        }
        self.0.copy_from_slice(&data);
        Ok(())
    }
}

impl ToJSON for Bool {
    fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
        if self.is_true() { "true" } else { "false" }.to_owned()
    }
}

impl FromJSON for Bool {
    fn from_json(&mut self, json: &str) -> Ret<()> {
        *self = match json_expect_unquoted(json)?.trim() {
            "1" | "true" | "True" | "TRUE" => Bool::new(true),
            "0" | "false" | "False" | "FALSE" => Bool::new(false),
            other => return errf!("cannot parse Bool from {}", other),
        };
        Ok(())
    }
}

macro_rules! impl_bytes_json {
    ($($name:ty),+ $(,)?) => {
        $(
            impl ToJSON for $name {
                fn to_json_fmt(&self, fmt: &JSONFormater) -> String {
                    let mut s = String::with_capacity(2 + self.as_ref().len() * 2);
                    s.push('"');
                    match fmt.binary {
                        JSONBinaryFormat::Hex => {
                            s.push_str("0x");
                            s.push_str(&hex::encode(self.as_ref()));
                        }
                        JSONBinaryFormat::Base64 => {
                            use base64::prelude::*;
                            s.push_str("b64:");
                            s.push_str(&BASE64_STANDARD.encode(self.as_ref()));
                        }
                    }
                    s.push('"');
                    s
                }
            }

            impl FromJSON for $name {
                fn from_json(&mut self, json: &str) -> Ret<()> {
                    *self = <$name>::from(json_decode_binary(json)?)?;
                    Ok(())
                }
            }
        )+
    };
}

impl_bytes_json!(BytesW1, BytesW2, BytesW4);

impl ToJSON for Fold64 {
    fn to_json_fmt(&self, _fmt: &JSONFormater) -> String {
        self.uint().to_string()
    }
}

impl FromJSON for Fold64 {
    fn from_json(&mut self, json: &str) -> Ret<()> {
        *self = Fold64::from(
            json_expect_uint_text(json)?
                .parse()
                .map_err(|_| sys::errc(sys::codes::INVALID_FORMAT, "cannot parse Fold64"))?,
        )?;
        Ok(())
    }
}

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
        )+
    };
}

impl_list_json!(ListW1, ListW2);

macro_rules! impl_list_from_json {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<T: Default + FromJSON> FromJSON for $name<T> {
                fn from_json(&mut self, json: &str) -> Ret<()> {
                    let items = json_split_array(json)?;
                    let mut values = Vec::with_capacity(items.len());
                    for item in items {
                        let mut value = T::default();
                        value.from_json(item)?;
                        values.push(value);
                    }
                    *self = Self::from(values)?;
                    Ok(())
                }
            }
        )+
    };
}

impl_list_from_json!(ListW1, ListW2);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decode, Encode};

    #[test]
    fn uint_json_rejects_overflow_without_panic() {
        let mut v = Uint3::default();
        assert!(v.from_json("16777216").is_err());
        assert!(v.from_json("16777215").is_ok());

        let mut h = Uint5::default();
        assert!(h.from_json("1099511627776").is_err());
        assert!(h.from_json("1099511627775").is_ok());

        let mut big = Uint10::default();
        assert!(big.from_json("1208925819614629174706176").is_err());
        assert!(big.from_json("1208925819614629174706175").is_ok());

        // Uint1/2/4 parse through their exact underlying types and stay fine
        let mut small = Uint1::default();
        assert!(small.from_json("255").is_ok());
        assert!(small.from_json("256").is_err());
    }

    #[test]
    fn uint_json_accepts_exact_decimal_strings() {
        macro_rules! check {
            ($name:ty, $max:expr) => {{
                let mut value = <$name>::default();
                value.from_json(&format!("\"{}\"", $max)).unwrap();
                assert_eq!(value.uint(), $max);
            }};
        }
        check!(Uint1, Uint1::MAX);
        check!(Uint2, Uint2::MAX);
        check!(Uint3, Uint3::MAX);
        check!(Uint4, Uint4::MAX);
        check!(Uint5, Uint5::MAX);
        check!(Uint6, Uint6::MAX);
        check!(Uint7, Uint7::MAX);
        check!(Uint8, Uint8::MAX);
        check!(Uint10, Uint10::MAX);
        check!(Uint12, Uint12::MAX);
        check!(Uint16, Uint16::MAX);

        let mut fold = Fold64::default();
        fold.from_json(&format!("\"{}\"", Fold64::MAX)).unwrap();
        assert_eq!(fold.uint(), Fold64::MAX);

        let mut leading_zero = Uint2::default();
        leading_zero.from_json("\"00042\"").unwrap();
        assert_eq!(leading_zero.uint(), 42);
    }

    #[test]
    fn uint_json_strings_reject_non_integer_and_overflow_values() {
        let invalid = [
            "\"\"", "\" 1\"", "\"1 \"", "\"+1\"", "\"-1\"", "\"1.0\"", "\"1e2\"", "\"true\"", "001",
        ];
        for raw in invalid {
            let mut value = Uint8::default();
            assert!(value.from_json(raw).is_err(), "accepted {raw}");
        }

        let mut small = Uint1::default();
        assert!(small.from_json("\"256\"").is_err());
        let mut fold = Fold64::default();
        assert!(fold.from_json("\"2305843009213693952\"").is_err());
    }

    #[test]
    fn bool_json_emits_true_false_and_accepts_legacy_digits() {
        assert_eq!(Bool::new(true).to_json(), "true");
        assert_eq!(Bool::new(false).to_json(), "false");

        let mut value = Bool::new(false);
        for input in ["true", "True", "TRUE", "1"] {
            value.from_json(input).unwrap();
            assert!(value.is_true(), "{input}");
        }
        for input in ["false", "False", "FALSE", "0"] {
            value.from_json(input).unwrap();
            assert!(!value.is_true(), "{input}");
        }
        assert!(value.from_json("\"true\"").is_err());
        assert!(value.from_json("2").is_err());
        assert!(value.from_json("yes").is_err());

        // Binary contract is still a single 0/1 byte.
        assert_eq!(Bool::new(true).encode(), vec![1]);
        assert_eq!(Bool::new(false).encode(), vec![0]);
        assert!(Bool::decode(&[2]).is_err());
    }
}
