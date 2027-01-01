.PHONY: fmt lint test build build-ebpf check
fmt:
	cargo fmt --all -- --check
lint:
	cargo clippy --workspace --all-targets -- -D warnings
test:
	cargo test --workspace
build:
	cargo build --workspace --release
build-ebpf:
	cargo build -p aegis-ebpf --release --target bpfel-unknown-none
check: fmt lint test build build-ebpf
