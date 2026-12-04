use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use library_restapi::{Input, parse};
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

fn bench_parse(c: &mut Criterion) {
    let small = serde_json::to_vec(&body()).expect("serialize");
    let large = serde_json::to_vec(&body_padded(32)).expect("serialize");

    let mut table: HashMap<&str, Decode> = HashMap::new();
    table.insert("CreateUser", |bytes| {
        Ok(Box::new(serde_json::from_slice::<CreateUser>(bytes)?))
    });

    let mut group = c.benchmark_group("parse");
    for (name, bytes) in [("small", &small), ("large", &large)] {
        group.throughput(Throughput::Bytes(bytes.len() as u64));
        group.bench_function(format!("inventory_parse/{name}"), |b| {
            b.iter(|| parse(black_box("CreateUser"), black_box(bytes)).expect("parse"));
        });
        group.bench_function(format!("typed_dispatch/{name}"), |b| {
            b.iter(|| {
                let choose = *table.get(black_box("CreateUser")).expect("route");
                choose(black_box(bytes)).expect("deserialize")
            });
        });
        group.bench_function(format!("direct_deserialize/{name}"), |b| {
            b.iter(|| {
                serde_json::from_slice::<CreateUser>(black_box(bytes)).expect("deserialize")
            });
        });
        group.bench_function(format!("value_roundtrip/{name}"), |b| {
            b.iter(|| {
                let value: serde_json::Value =
                    serde_json::from_slice(black_box(bytes)).expect("deserialize");
                black_box(value);
            });
        });
    }
    group.finish();
}

fn bench_check(c: &mut Criterion) {
    let input = parse("CreateUser", &serde_json::to_vec(&body()).expect("serialize"))
        .expect("parse");
    c.bench_function("check/valid", |b| {
        b.iter(|| black_box(&input).check().expect("check"));
    });
}

criterion_group!(benches, bench_parse, bench_check);
criterion_main!(benches);