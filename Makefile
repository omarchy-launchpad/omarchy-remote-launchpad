.PHONY: build run dev debug test test-fast test-ui check dmg
build:
	./scripts/build-macos
run: build
	open dist/omarchy-launchpad.app
dev:
	./scripts/dev-macos
debug:
	cargo build --locked --bin omarchy-launchpad
	rust-lldb target/debug/omarchy-launchpad
test:
	cargo test --locked
test-fast:
	cargo test --locked --offline --lib --bins
	python3 -m unittest discover -s tests -p 'test_*.py'
test-ui:
	./scripts/agent-ui test
check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
dmg: build
	hdiutil create -volname omarchy-launchpad -srcfolder dist/omarchy-launchpad.app -ov -format UDZO dist/omarchy-launchpad.dmg
