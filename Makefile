.PHONY: fmt lint test build build-ebpf check web
fmt:
	cargo fmt --all -- --check
lint:
	cargo clippy --workspace --exclude aegis-ebpf --all-targets -- -D warnings
test:
	cargo test --workspace --exclude aegis-ebpf
build:
	cargo build --workspace --exclude aegis-ebpf --release
build-ebpf:
	cargo +nightly build -Z build-std=core -p aegis-ebpf --release --target bpfel-unknown-none
web:
	cd web && npm ci && npm run build
check: fmt lint test build build-ebpf web
