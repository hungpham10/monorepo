//! YAML assembly/config benchmark (serde parse + gate resolve).
//!
//! Run with `cargo bench -p library-restapi --bench assembly`.

use library_restapi::{Gate, Module};
use std::hint::black_box;

fn module_yaml() -> &'static str {
    r#"
name: petverse
routes:
  - path: /v1/health
    input: HealthInput
    method: GET
    handler: petverse.health
  - path: /v1/search
    input: SearchInput
    method: GET
    branches:
      - when: always
        handler: petverse.search
      - when:
          all:
            - always
            - not: never
        handler: petverse.search_admin
"#
}

fn gate_yaml() -> &'static str {
    r#"
all:
  - always
  - any:
      - always
      - not: never
  - xor:
      - always
      - never
"#
}

#[divan::bench]
fn parse_module_yaml(bencher: divan::Bencher) {
    let yaml = module_yaml();
    bencher.bench(|| {
        black_box(serde_yaml::from_str::<Module>(black_box(yaml)).expect("parse module yaml"))
    });
}

#[divan::bench]
fn parse_gate_yaml(bencher: divan::Bencher) {
    let yaml = gate_yaml();
    bencher.bench(|| black_box(serde_yaml::from_str::<Gate>(black_box(yaml)).expect("parse gate")));
}

#[divan::bench]
fn parse_gate_and_resolve(bencher: divan::Bencher) {
    let yaml = gate_yaml();
    bencher.bench(|| {
        let gate: Gate = serde_yaml::from_str(yaml).expect("parse");
        black_box(gate.resolve_names().expect("resolve"))
    });
}

#[divan::bench]
fn parse_invalid_yaml(bencher: divan::Bencher) {
    let yaml = "name: [broken";
    bencher.bench(|| black_box(serde_yaml::from_str::<Module>(black_box(yaml)).is_err()));
}

fn main() {
    divan::main();
}
