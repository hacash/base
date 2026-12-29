//! Code generation for binary codecs, JSON and schema metadata.

use super::{FieldCodecArgs, NamedField};
use quote::quote;
use syn::Ident;

pub(super) fn expand_codec_and_default(
    name: &Ident,
    fields: &[NamedField],
) -> proc_macro2::TokenStream {
    let idents: Vec<_> = fields.iter().map(|f| &f.ident).collect();
    let types: Vec<_> = fields.iter().map(|f| &f.ty).collect();
    quote! {
        impl ::field::Encode for #name {
            fn size(&self) -> usize {
                0 #( + ::field::Encode::size(&self.#idents) )*
            }
            fn encode_to(&self, out: &mut Vec<u8>) {
                #( ::field::Encode::encode_to(&self.#idents, out); )*
            }
        }

        impl<__FieldContext: ::core::marker::Copy> ::field::Decode<__FieldContext> for #name where #(#types: ::field::Decode<__FieldContext>,)* {
            fn validate(&self, ctx: __FieldContext) -> ::sys::Ret<()> {
                #(::field::Decode::validate(&self.#idents, ctx)?;)*
                Ok(())
            }
            fn decode(buf: &[u8], ctx: __FieldContext) -> ::sys::Ret<(Self, usize)> {
                let mut reader = ::field::Reader::new(buf, ctx);
                #( let #idents: #types = reader.read()?; )*
                Ok((Self { #( #idents ),* }, reader.used()))
            }
        }

        impl Default for #name {
            fn default() -> Self {
                Self {
                    #( #idents: Default::default(), )*
                }
            }
        }
    }
}

pub(super) fn expand_json(
    name: &Ident,
    fields: &[NamedField],
    args: &FieldCodecArgs,
) -> proc_macro2::TokenStream {
    let name_str = name.to_string();
    let optional = args.optional.as_ref();
    let types: Vec<_> = fields.iter().map(|f| &f.ty).collect();
    let field_count = fields.len();
    let to_json_fields = fields.iter().map(|field| {
        let ident = &field.ident;
        let key = format!("\"{ident}\":");
        let write_field = quote! {
            s.push_str(#key);
            s.push_str(&::field::ToJSON::to_json_fmt(&self.#ident, fmt));
            s.push(',');
        };
        if let Some((_, method)) = optional.filter(|(opt, _)| opt == ident) {
            quote! {
                if self.#method() {
                    #write_field
                }
            }
        } else {
            write_field
        }
    });

    let allowed: Vec<_> = fields
        .iter()
        .map(|f| syn::LitStr::new(&f.ident.to_string(), f.ident.span()))
        .collect();
    let match_arms = fields.iter().enumerate().map(|(index, field)| {
        let ident = &field.ident;
        let ident_str = ident.to_string();
        quote! {
            #ident_str => {
                ::field::FromJSON::from_json(&mut next.#ident, value, ctx)?;
                seen[#index] = true;
            }
        }
    });
    let require_seen = fields.iter().enumerate().filter_map(|(index, field)| {
        if optional.is_some_and(|(opt, _)| opt == &field.ident) {
            return None;
        }
        let ident_str = field.ident.to_string();
        Some(quote! {
            if !seen[#index] {
                return Err(::sys::Error::fault(format!(
                    "{} JSON missing field {}",
                    #name_str,
                    #ident_str
                )));
            }
        })
    });
    let assign = if let Some(check) = &args.check {
        quote! { *self = (#check)(next)?; }
    } else {
        quote! { *self = next; }
    };

    quote! {
        impl ::field::ToJSON for #name {
            fn to_json_fmt(&self, fmt: &::field::JSONFormater) -> String {
                let mut s = String::new();
                s.push('{');
                #( #to_json_fields )*
                if s.len() > 1 {
                    s.pop();
                }
                s.push('}');
                s
            }
        }

        impl<__FieldContext: ::core::marker::Copy> ::field::FromJSON<__FieldContext> for #name where #(#types: ::field::FromJSON<__FieldContext>,)* {
            fn from_json(&mut self, json: &str, ctx: __FieldContext) -> ::sys::Ret<()> {
                let mut next = self.clone();
                let mut seen = [false; #field_count];
                ::field::json_object_fields(json, &[#( #allowed ),*], &mut |key, value| {
                    match key {
                        #( #match_arms )*
                        _ => {
                            return Err(::sys::Error::fault(format!(
                                "{} JSON field {} is unknown",
                                #name_str,
                                key
                            )))
                        }
                    }
                    Ok(())
                })?;
                #( #require_seen )*
                #assign
                Ok(())
            }
        }
    }
}

pub(super) fn expand_schema(
    name: &Ident,
    fields: &[NamedField],
    args: &FieldCodecArgs,
) -> proc_macro2::TokenStream {
    let name_str = name.to_string();
    let optional = args.optional.as_ref().map(|(field, _)| field);
    let schema_fields = fields.iter().map(|field| {
        let ident_str = field.ident.to_string();
        let wire = field.wire_override.clone().unwrap_or_else(|| {
            let ty = &field.ty;
            quote! { <#ty as ::field::FieldWireShape>::WIRE }
        });
        if optional.is_some_and(|opt| opt == &field.ident) {
            quote! {
                ::field::FieldSchema::optional(#ident_str, #wire)
            }
        } else {
            quote! {
                ::field::FieldSchema::new(#ident_str, #wire)
            }
        }
    });
    quote! {
        impl ::field::FieldWireShape for #name {
            const WIRE: ::field::FieldWire = ::field::FieldWire::Struct(#name_str);
        }

        impl ::field::StructSchemaProvider for #name {
            const STRUCT_SCHEMA: ::field::StructSchema = ::field::StructSchema {
                name: #name_str,
                fields: &[ #( #schema_fields ),* ],
            };
        }

        impl ::field::WireElementName for #name {
            const NAME: &'static str = #name_str;
        }
    }
}
