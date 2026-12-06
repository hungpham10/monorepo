//! Attribute macro backing `library_typetag::register`.
//!
//! Mirrors `typetag`'s split: `define_registry!` emits an inherent
//! `const fn typetag_register_input` on `impl dyn Trait`, and this macro calls it
//! from inside `inventory::submit!`. Registration therefore never names the
//! registry entry type, which is what made earlier macro versions fail to resolve.

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{ToTokens, quote};
use syn::{Error, ItemImpl, LitStr, Meta, parse_macro_input};

/// Register the impl's self type under a config name.
///
/// ```ignore
/// #[typetag::serde]
/// #[library_typetag::register]
/// impl Input for CreateUser { ... }
/// ```
///
/// `#[library_typetag::register(name = "custom")]` overrides the config name,
/// which defaults to the self type's identifier.
#[proc_macro_attribute]
pub fn register(args: TokenStream, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as ItemImpl);

    let Some((_, trait_path, _)) = &input.trait_ else {
        return Error::new_spanned(&input.self_ty, "`#[register]` goes on a trait impl")
            .to_compile_error()
            .into();
    };

    if !input.generics.params.is_empty() {
        return Error::new_spanned(&input.generics, "generic impls are not supported")
            .to_compile_error()
            .into();
    }

    let name = match registration_name(args, &input) {
        Ok(name) => name,
        Err(error) => return error.to_compile_error().into(),
    };

    let self_ty = &input.self_ty;
    let trait_path = trait_path.clone();

    quote! {
        #input

        library_typetag::__private::inventory::submit! {
            <dyn #trait_path>::typetag_register_input(#name, {
                fn decode_data(
                    bytes: &[u8],
                ) -> ::core::result::Result<
                    ::std::boxed::Box<dyn #trait_path>,
                    library_typetag::__private::serde_json::Error,
                > {
                    let value: #self_ty =
                        library_typetag::__private::serde_json::from_slice(bytes)?;
                    ::core::result::Result::Ok(::std::boxed::Box::new(value))
                }
                decode_data
            }, {
                fn decode_query(
                    query: &[u8],
                ) -> ::core::result::Result<
                    ::std::boxed::Box<dyn #trait_path>,
                    library_typetag::__private::serde_urlencoded::de::Error,
                > {
                    let value: #self_ty =
                        library_typetag::__private::serde_urlencoded::from_bytes(query)?;
                    ::core::result::Result::Ok(::std::boxed::Box::new(value))
                }
                decode_query
            })
        }
    }
    .into()
}

fn registration_name(args: TokenStream, input: &ItemImpl) -> syn::Result<LitStr> {
    if args.is_empty() {
        return Ok(default_name(input));
    }

    match syn::parse::<Meta>(args)? {
        Meta::NameValue(pair) if pair.path.is_ident("name") => match pair.value {
            syn::Expr::Lit(lit) => match lit.lit {
                syn::Lit::Str(name) => Ok(name),
                other => Err(Error::new_spanned(other, "expected a string literal")),
            },
            other => Err(Error::new_spanned(other, "expected a string literal")),
        },
        other => Err(Error::new_spanned(other, "expected `name = \"...\"`")),
    }
}

fn default_name(input: &ItemImpl) -> LitStr {
    match input.self_ty.as_ref() {
        syn::Type::Path(path) => match path.path.segments.last() {
            Some(segment) => LitStr::new(&segment.ident.to_string(), segment.ident.span()),
            None => LitStr::new("", Span::call_site()),
        },
        other => {
            let span = other
                .to_token_stream()
                .into_iter()
                .next()
                .map_or_else(Span::call_site, |token| token.span());
            LitStr::new("", span)
        }
    }
}
