use proc_macro::TokenStream;
use quote::quote;
use syn::{Error, ItemFn, LitStr, Meta, parse_macro_input};

fn parse_name(args: TokenStream) -> Result<LitStr, Error> {
    if args.is_empty() {
        return Err(Error::new(
            proc_macro2::Span::call_site(),
            "expected `name = \"...\"`",
        ));
    }
    match syn::parse::<Meta>(args) {
        Ok(Meta::NameValue(pair)) if pair.path.is_ident("name") => match pair.value {
            syn::Expr::Lit(lit) => match lit.lit {
                syn::Lit::Str(name) => Ok(name),
                other => Err(Error::new_spanned(other, "expected a string literal")),
            },
            other => Err(Error::new_spanned(other, "expected a string literal")),
        },
        Ok(other) => Err(Error::new_spanned(other, "expected `name = \"...\"`")),
        Err(err) => Err(err),
    }
}

fn reject_generics(item: &ItemFn) -> Result<(), Error> {
    if item.sig.generics.params.is_empty() {
        Ok(())
    } else {
        Err(Error::new_spanned(
            &item.sig.generics,
            "generic functions are not supported",
        ))
    }
}

#[proc_macro_attribute]
pub fn handler(args: TokenStream, input: TokenStream) -> TokenStream {
    let name = match parse_name(args.clone()) {
        Ok(name) => name,
        Err(err) => return err.to_compile_error().into(),
    };

    if let Ok(item) = syn::parse::<syn::ItemStruct>(input.clone()) {
        let ident = &item.ident;
        let expanded = quote! {
            #item

            library_restapi::__private::inventory::submit! {
                library_restapi::HandlerEntry {
                    name: #name,
                    build: || ::std::sync::Arc::new(#ident),
                }
            }
        };
        return expanded.into();
    }

    let item = parse_macro_input!(input as ItemFn);
    if let Err(err) = reject_generics(&item) {
        return err.to_compile_error().into();
    }
    let ident = &item.sig.ident;
    let expanded = quote! {
        #item

        library_restapi::__private::inventory::submit! {
            library_restapi::HandlerEntry {
                name: #name,
                build: #ident,
            }
        }
    };
    expanded.into()
}

#[proc_macro_attribute]
pub fn gate(args: TokenStream, input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as ItemFn);
    let name = match parse_name(args) {
        Ok(name) => name,
        Err(err) => return err.to_compile_error().into(),
    };
    if let Err(err) = reject_generics(&item) {
        return err.to_compile_error().into();
    }

    let ident = &item.sig.ident;
    let expanded = quote! {
        #item

        library_restapi::__private::inventory::submit! {
            library_restapi::GateEntry {
                name: #name,
                build: #ident,
            }
        }
    };
    expanded.into()
}

#[proc_macro_attribute]
pub fn component(args: TokenStream, input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as ItemFn);
    let name = match parse_name(args) {
        Ok(name) => name,
        Err(err) => return err.to_compile_error().into(),
    };
    if let Err(err) = reject_generics(&item) {
        return err.to_compile_error().into();
    }

    let ident = &item.sig.ident;
    let expanded = quote! {
        #item

        library_restapi::__private::inventory::submit! {
            library_restapi::ComponentEntry {
                name: #name,
                build: #ident,
            }
        }
    };
    expanded.into()
}
