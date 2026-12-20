//! Parse benchmark: config-name dispatch versus hand-written alternatives.
//!
//! Four decode strategies, measured over a small body and a padded one. Divan prints
//! fastest/slowest/median/mean per case; the per-case spread is the reliability signal
//! that the old CV table reported explicitly.
//!
//! Run with `cargo bench -p library-restapi --bench parse_data`.

use library_restapi::{Input, parse_data};
use serde::Deserialize;
use std::collections::HashMap;
use std::hint::black_box;

#[derive(Debug, Deserialize)]
struct CreateUser {
    name: String,
    email: String,
}

#[library_typetag::register]
impl Input for CreateUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        if self.name.trim().is_empty() {
            return Err(vec![library_restapi::FieldError {
                field: "name",
                message: "required",
            }]);
        }
        if !self.email.contains('@') {
            return Err(vec![library_restapi::FieldError {
                field: "email",
                message: "invalid",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn body() -> serde_json::Value {
    serde_json::json!({
        "name": "ada",
        "email": "ada@example.com",
    })
}

fn body_padded(fields: usize) -> serde_json::Value {
    let mut value = body();
    let object = value.as_object_mut().expect("object");
    for index in 0..fields {
        object.insert(format!("field_{index}"), serde_json::json!(index));
    }
    value
}

type Decode = fn(&[u8]) -> Result<Box<dyn Input>, serde_json::Error>;

/// Decode `CreateUser` from raw bytes.
fn decode_user(bytes: &[u8]) -> Result<Box<dyn Input>, serde_json::Error> {
    Ok(Box::new(serde_json::from_slice::<CreateUser>(bytes)?))
}

fn decode_table() -> HashMap<&'static str, Decode> {
    HashMap::from([("CreateUser", decode_user as Decode)])
}

/// Small body: `{"name","email"}`.
#[divan::bench]
fn small_inventory_parse(bencher: divan::Bencher) {
    let bytes = serde_json::to_vec(&body()).expect("serialize");
    bencher.bench(|| {
        black_box(parse_data(black_box("CreateUser"), black_box(&bytes)).expect("parse_data"))
    });
}

#[divan::bench]
fn small_typed_dispatch(bencher: divan::Bencher) {
    let bytes = serde_json::to_vec(&body()).expect("serialize");
    let table = decode_table();
    bencher.bench(|| {
        let choose = *table.get(black_box("CreateUser")).expect("route");
        black_box(choose(black_box(&bytes)).expect("deserialize"))
    });
}

#[divan::bench]
fn small_direct_deserialize(bencher: divan::Bencher) {
    let bytes = serde_json::to_vec(&body()).expect("serialize");
    bencher.bench(|| {
        black_box(serde_json::from_slice::<CreateUser>(black_box(&bytes)).expect("deserialize"))
    });
}

#[divan::bench]
fn small_value_roundtrip(bencher: divan::Bencher) {
    let bytes = serde_json::to_vec(&body()).expect("serialize");
    bencher.bench(|| {
        let value: serde_json::Value =
            serde_json::from_slice(black_box(&bytes)).expect("deserialize");
        black_box(value)
    });
}

/// Padded body: the same fields plus `extra` filler fields.
#[divan::bench(args = [32, 64, 128, 256, 512, 1024])]
fn large_inventory_parse(bencher: divan::Bencher, extra: usize) {
    let bytes = serde_json::to_vec(&body_padded(extra)).expect("serialize");
    bencher
        .counter(divan::counter::BytesCount::of_slice(&bytes))
        .bench(|| {
            black_box(parse_data(black_box("CreateUser"), black_box(&bytes)).expect("parse_data"))
        });
}

#[divan::bench(args = [32, 64, 128, 256, 512, 1024])]
fn large_typed_dispatch(bencher: divan::Bencher, extra: usize) {
    let bytes = serde_json::to_vec(&body_padded(extra)).expect("serialize");
    let table = decode_table();
    bencher
        .counter(divan::counter::BytesCount::of_slice(&bytes))
        .bench(|| {
            let choose = *table.get(black_box("CreateUser")).expect("route");
            black_box(choose(black_box(&bytes)).expect("deserialize"))
        });
}

#[divan::bench(args = [32, 64, 128, 256, 512, 1024])]
fn large_direct_deserialize(bencher: divan::Bencher, extra: usize) {
    let bytes = serde_json::to_vec(&body_padded(extra)).expect("serialize");
    bencher
        .counter(divan::counter::BytesCount::of_slice(&bytes))
        .bench(|| {
            black_box(serde_json::from_slice::<CreateUser>(black_box(&bytes)).expect("deserialize"))
        });
}

#[divan::bench(args = [32, 64, 128, 256, 512, 1024])]
fn large_value_roundtrip(bencher: divan::Bencher, extra: usize) {
    let bytes = serde_json::to_vec(&body_padded(extra)).expect("serialize");
    bencher
        .counter(divan::counter::BytesCount::of_slice(&bytes))
        .bench(|| {
            let value: serde_json::Value =
                serde_json::from_slice(black_box(&bytes)).expect("deserialize");
            black_box(value)
        });
}

fn main() {
    divan::main();
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct QueryUser {
    name: String,
    email: String,
}

#[library_typetag::register]
impl Input for QueryUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn user_json() -> Vec<u8> {
    serde_json::to_vec(&body()).expect("serialize")
}

#[divan::bench]
fn parse_query_missing_field(bencher: divan::Bencher) {
    bencher.bench(|| {
        black_box(
            library_restapi::parse_query(black_box("QueryUser"), black_box(b"name=ada")).err(),
        );
    });
}

#[divan::bench]
fn parse_unknown_input(bencher: divan::Bencher) {
    let bytes = user_json();
    bencher.bench(|| {
        black_box(parse_data(black_box("Nope"), black_box(&bytes)).err());
    });
}
