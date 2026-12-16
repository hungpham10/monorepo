.PHONY: test bench build clippy fmt check clean

test:
	cd pkgs/backend && cargo test --workspace

bench:
	cd pkgs/backend && cargo bench -p library-restapi

build:
	cd pkgs/backend && cargo build --workspace

clippy:
	cd pkgs/backend && cargo clippy --workspace --all-targets -- -D warnings

fmt:
	cd pkgs/backend && cargo fmt --all

check: fmt clippy test

clean:
	cd pkgs/backend && cargo clean