# trademark: build, test, lint and install, an offline `smoke`, and the `verify` gate CI runs.

BIN := trademark
CARGO := cargo
# Where cargo builds: a shared folder may stand in for ./target.
TARGET_DIR = $(shell $(CARGO) metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')

.PHONY: build release test lint fmt fmt-check smoke verify install dev clean

build: SIGN_TARGET = $(TARGET_DIR)/debug/$(BIN)
build:
	$(CARGO) build --locked
	@$(SIGN)

dev: build

release: SIGN_TARGET = $(TARGET_DIR)/release/$(BIN)
release:
	$(CARGO) build --release --locked
	@$(SIGN)

test:
	$(CARGO) test --locked

lint:
	$(CARGO) clippy --all-targets --locked -- -D warnings

fmt:
	$(CARGO) fmt

fmt-check:
	$(CARGO) fmt -- --check

# No network.
smoke: release
	"$(TARGET_DIR)/release/$(BIN)" --version
	"$(TARGET_DIR)/release/$(BIN)" --help > /dev/null
	"$(TARGET_DIR)/release/$(BIN)" info > /dev/null
	"$(TARGET_DIR)/release/$(BIN)" completions zsh > /dev/null

verify: fmt-check lint test smoke

install: SIGN_TARGET = $${CARGO_INSTALL_ROOT:-$$HOME/.cargo}/bin/$(BIN)
install:
	$(CARGO) install --path . --force --locked
	@$(SIGN)

clean:
	$(CARGO) clean -p trademark-cli

# The family's stable signing identity. A note, and no more, where it is absent (CI, Linux).
define SIGN
if [ -x "$$HOME/Dev/cli-common/scripts/dev-sign.sh" ]; then \
	"$$HOME/Dev/cli-common/scripts/dev-sign.sh" "$(SIGN_TARGET)"; \
else echo "cli-common/scripts/dev-sign.sh not found: $(SIGN_TARGET) left ad-hoc signed"; fi
endef
