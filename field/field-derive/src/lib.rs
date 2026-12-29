//! FieldCodec derive. Parse the input once, then generate each codec from the same field order.

mod expand;

use expand::{expand_codec_and_default, expand_json, expand_schema};

use proc_macro::TokenStream;
use quote::quote;
use syn::{
    parse::ParseStream, parse_macro_input, spanned::Spanned, Data, DeriveInput, Fields, Ident, Type,
};

/// Generates mechanical codecs for a named-field struct: Encode/Decode,
/// ToJSON/FromJSON, Default, FieldWireShape, StructSchemaProvider, and
/// WireElementName. Field types without `field::FieldWireShape` fail to
/// compile (no silent fallback).
///
/// `#[field_codec(json_only)]` keeps handwritten Encode/Decode/Default and
/// emits JSON plus schema. `optional FIELD when METHOD` and `check = path`
/// match `impl_struct_json!`. `schema = false` skips the schema trio when the
/// type already has a leaf `FieldWireShape` (e.g. AssetAmt).
#[proc_macro_derive(FieldCodec, attributes(field_codec))]
pub fn derive_field_codec(input: TokenStream) -> TokenStream {
    derive_codec(input, true)
}

/// The same codecs with no dependency on a protocol schema by default.
/// An explicit `schema = true` opts back in when those traits are available.
#[proc_macro_derive(BasicFieldCodec, attributes(field_codec))]
pub fn derive_basic_field_codec(input: TokenStream) -> TokenStream {
    derive_codec(input, false)
}

fn derive_codec(input: TokenStream, schema: bool) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_field_codec(input, schema) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.into_compile_error().into(),
    }
}

#[derive(Clone, Default)]
struct FieldCodecArgs {
    json_only: bool,
    generate_schema: bool,
    optional: Option<(Ident, Ident)>,
    check: Option<syn::Path>,
}

struct NamedField {
    ident: Ident,
    ty: Type,
    wire_override: Option<proc_macro2::TokenStream>,
}

fn parse_field_codec_args(
    input: &DeriveInput,
    generate_schema: bool,
) -> syn::Result<FieldCodecArgs> {
    let mut args = FieldCodecArgs {
        generate_schema,
        ..Default::default()
    };
    for attr in &input.attrs {
        if !attr.path().is_ident("field_codec") {
            continue;
        }
        attr.parse_args_with(|input: ParseStream| {
            while !input.is_empty() {
                let key: Ident = input.parse()?;
                if key == "json_only" {
                    args.json_only = true;
                } else if key == "optional" {
                    let field: Ident = input.parse()?;
                    let when: Ident = input.parse()?;
                    if when != "when" {
                        return Err(syn::Error::new(
                            when.span(),
                            "optional expects `optional FIELD when METHOD`",
                        ));
                    }
                    let method: Ident = input.parse()?;
                    args.optional = Some((field, method));
                } else if key == "check" {
                    let _: syn::Token![=] = input.parse()?;
                    args.check = Some(input.parse()?);
                } else if key == "schema" {
                    let _: syn::Token![=] = input.parse()?;
                    let value: syn::LitBool = input.parse()?;
                    args.generate_schema = value.value;
                } else {
                    return Err(syn::Error::new(
                        key.span(),
                        "unsupported field_codec option; expected json_only, optional FIELD when METHOD, check = path, or schema = bool",
                    ));
                }
                if input.peek(syn::Token![,]) {
                    let _: syn::Token![,] = input.parse()?;
                }
            }
            Ok(())
        })?;
    }
    Ok(args)
}

fn parse_field_wire_override(field: &syn::Field) -> syn::Result<Option<proc_macro2::TokenStream>> {
    let mut wire = None;
    for attr in &field.attrs {
        if !attr.path().is_ident("field_codec") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("wire") {
                let value = meta.value()?;
                let expr: syn::Expr = value.parse()?;
                wire = Some(quote! { ::field::FieldWire::#expr });
                Ok(())
            } else {
                Err(meta.error("unsupported field-level field_codec option; expected wire = ..."))
            }
        })?;
    }
    Ok(wire)
}

fn expand_field_codec(input: DeriveInput, schema: bool) -> syn::Result<proc_macro2::TokenStream> {
    let args = parse_field_codec_args(&input, schema)?;
    let name = input.ident;
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            input.generics,
            "FieldCodec does not support generic structs",
        ));
    }
    let fields = match input.data {
        Data::Struct(data) => match data.fields {
            Fields::Named(fields) => fields.named,
            _ => {
                return Err(syn::Error::new_spanned(
                    name,
                    "FieldCodec requires a struct with named fields",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new_spanned(
                name,
                "FieldCodec can only be derived for structs",
            ));
        }
    };
    if fields.is_empty() {
        return Err(syn::Error::new_spanned(
            name,
            "FieldCodec requires at least one field",
        ));
    }

    let mut named = Vec::new();
    for field in fields {
        let ident = field
            .ident
            .clone()
            .ok_or_else(|| syn::Error::new(field.span(), "FieldCodec requires named fields"))?;
        let wire_override = parse_field_wire_override(&field)?;
        named.push(NamedField {
            ident,
            ty: field.ty,
            wire_override,
        });
    }

    if let Some((optional_field, _)) = &args.optional {
        if !named.iter().any(|f| f.ident == *optional_field) {
            return Err(syn::Error::new(
                optional_field.span(),
                format!("optional field `{optional_field}` is not a member of {name}"),
            ));
        }
    }

    let json = expand_json(&name, &named, &args);
    let schema = if args.generate_schema {
        expand_schema(&name, &named, &args)
    } else {
        quote! {}
    };
    let rest = if args.json_only {
        quote! {}
    } else {
        expand_codec_and_default(&name, &named)
    };

    Ok(quote! {
        #rest
        #json
        #schema
    })
}
