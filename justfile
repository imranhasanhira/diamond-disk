set shell := ["bash", "-euo", "pipefail"]

root := justfile_directory()
rust_manifest := root / "scanner-core/Cargo.toml"
rust_current := root / "scanner-core/target/current"
swift_pkg := root / "mac-app"
header_out := root / "mac-app/Sources/CScannerCore/scanner_core.h"

# Verify macOS CLT, Rust targets, cbindgen, and just
doctor:
    @echo "=== DiamondDisk Toolchain Doctor ==="
    @command -v xcode-select >/dev/null && echo "OK: CLT ($(xcode-select -p))" || echo "MISSING: xcode-select"
    @command -v rustc >/dev/null && echo "OK: $(rustc --version)" || echo "MISSING: rustc"
    @command -v cargo >/dev/null && echo "OK: $(cargo --version)" || echo "MISSING: cargo"
    @command -v swift >/dev/null && echo "OK: $(swift --version | head -n 1)" || echo "MISSING: swift"
    @command -v lipo >/dev/null && echo "OK: lipo" || echo "MISSING: lipo"
    @command -v iconutil >/dev/null && echo "OK: iconutil" || echo "MISSING: iconutil"
    @command -v cbindgen >/dev/null && echo "OK: cbindgen" || echo "OPTIONAL MISSING: cbindgen (using checked-in scanner_core.h)"
    @rustup target list --installed | grep -q aarch64-apple-darwin && echo "OK: rust target aarch64-apple-darwin" || echo "MISSING: rust target aarch64-apple-darwin"
    @rustup target list --installed | grep -q x86_64-apple-darwin && echo "OK: rust target x86_64-apple-darwin" || echo "OPTIONAL MISSING: rust target x86_64-apple-darwin (needed for universal release)"

# Regenerate C header via cbindgen if installed
header:
    @if command -v cbindgen >/dev/null 2>&1; then \
        cbindgen --config "{{root}}/scanner-core/cbindgen.toml" "{{root}}/scanner-core" --output "{{header_out}}"; \
        echo "Regenerated {{header_out}} via cbindgen"; \
    else \
        echo "cbindgen not installed; keeping existing {{header_out}}"; \
    fi

# Fast host-arch Rust debug build
rust-debug:
    cargo build --manifest-path "{{rust_manifest}}" --lib
    mkdir -p "{{rust_current}}"
    cp "{{root}}/scanner-core/target/debug/libscanner_core.a" "{{rust_current}}/libscanner_core.a"
    just header

# Universal arm64 + x86_64 Rust release build merged with lipo
rust-universal:
    cargo build --manifest-path "{{rust_manifest}}" --lib --release --target aarch64-apple-darwin
    cargo build --manifest-path "{{rust_manifest}}" --lib --release --target x86_64-apple-darwin
    mkdir -p "{{rust_current}}"
    lipo -create \
        "{{root}}/scanner-core/target/aarch64-apple-darwin/release/libscanner_core.a" \
        "{{root}}/scanner-core/target/x86_64-apple-darwin/release/libscanner_core.a" \
        -output "{{rust_current}}/libscanner_core.a"
    just header

# Host-arch debug build of Rust + Swift
build-debug: rust-debug
    swift build --package-path "{{swift_pkg}}"

# Universal release build of Rust + Swift
build-release: rust-universal
    swift build --package-path "{{swift_pkg}}" -c release --arch arm64 --arch x86_64 -Xlinker -dead_strip

# Assemble build/DiamondDisk.app (debug by default; pass release for universal release)
bundle mode="debug":
    bash "{{root}}/scripts/bundle.sh" "{{mode}}"

# Local dev signing for testing SMAppService helper registration
sign-dev identity="Apple Development":
    codesign --force --options runtime --timestamp=none \
        --sign "{{identity}}" \
        "{{root}}/build/DiamondDisk.app/Contents/Library/HelperTools/DiamondDiskHelper"
    codesign --force --options runtime --timestamp=none \
        --entitlements "{{root}}/resources/DiamondDisk.entitlements" \
        --sign "{{identity}}" \
        "{{root}}/build/DiamondDisk.app/Contents/MacOS/DiamondDisk"
    codesign --force --options runtime --timestamp=none \
        --entitlements "{{root}}/resources/DiamondDisk.entitlements" \
        --sign "{{identity}}" \
        "{{root}}/build/DiamondDisk.app"

run: bundle
    open "{{root}}/build/DiamondDisk.app"

test: rust-debug
    cargo test --manifest-path "{{rust_manifest}}"
    swift test --package-path "{{swift_pkg}}"

check: rust-debug
    cargo clippy --manifest-path "{{rust_manifest}}" --all-targets -- -D warnings
    cargo test --manifest-path "{{rust_manifest}}"
    swift test --package-path "{{swift_pkg}}"
    @if [ "$(uname -s)" = "Linux" ]; then \
        cargo clippy --manifest-path "{{root}}/linux-app/Cargo.toml" -- -D warnings; \
        cargo test --manifest-path "{{root}}/linux-app/Cargo.toml"; \
    fi
    @echo "=== Binary Sizes ==="
    @ls -lh "{{rust_current}}/libscanner_core.a"
    @if [ -f "{{root}}/build/DiamondDisk.app/Contents/MacOS/DiamondDisk" ]; then \
        ls -lh "{{root}}/build/DiamondDisk.app/Contents/MacOS/DiamondDisk"; \
        size "{{root}}/build/DiamondDisk.app/Contents/MacOS/DiamondDisk"; \
    fi
    @if [ -f "{{root}}/build/DiamondDisk.app/Contents/Library/HelperTools/DiamondDiskHelper" ]; then \
        ls -lh "{{root}}/build/DiamondDisk.app/Contents/Library/HelperTools/DiamondDiskHelper"; \
    fi

release:
    bash "{{root}}/scripts/release.sh"
