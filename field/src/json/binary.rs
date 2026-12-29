//! Fixed-size and length-prefixed bytes share the configured binary representation.

use sys::Ret;

use crate::types::*;
use crate::{
    json_decode_binary, json_expect_unquoted, FromJSON, JSONBinaryFormat, JSONFormater, ToJSON,
};

fn encode_binary(bytes: &[u8], format: JSONBinaryFormat) -> String {
    match format {
        JSONBinaryFormat::Hex => {
            let end = 3 + 2 * bytes.len();
            let mut out = vec![b'"'; end + 1];
            out[1..3].copy_from_slice(b"0x");
            hex::encode_to_slice(bytes, &mut out[3..end]).expect("exact hex output length");
            String::from_utf8(out).expect("hex output is ASCII")
        }
        JSONBinaryFormat::Base64 => {
            use base64::prelude::*;
            let len = base64::encoded_len(bytes.len(), true).expect("base64 output length");
            let mut out = String::with_capacity(6 + len);
            out.push_str("\"b64:");
            BASE64_STANDARD.encode_string(bytes, &mut out);
            out.push('"');
            out
        }
    }
}

impl<const N: usize> ToJSON for Fixed<N> {
    fn to_json_fmt(&self, fmt: &JSONFormater) -> String {
        if N == 1 {
            return self.0[0].to_string();
        }
        encode_binary(self.as_ref(), fmt.binary)
    }
}

impl<C: Copy, const N: usize> FromJSON<C> for Fixed<N> {
    fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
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

macro_rules! impl_bytes_json {
    ($($name:ty),+ $(,)?) => {
        $(
            impl ToJSON for $name {
                fn to_json_fmt(&self, fmt: &JSONFormater) -> String {
                    encode_binary(self.as_ref(), fmt.binary)
                }
            }

            impl<C: Copy> FromJSON<C> for $name {
                fn from_json(&mut self, json: &str, _ctx: C) -> Ret<()> {
                    *self = <$name>::from(json_decode_binary(json)?)?;
                    Ok(())
                }
            }
        )+
    };
}

impl_bytes_json!(BytesW1, BytesW2, BytesW4);
