# Building with the Rust core

You need macOS on Apple Silicon, Xcode or its command line tools, and Rust 1.90 or later from
<https://rustup.rs>.

The core on its own, on any platform:

```sh
cargo test --workspace --locked
```

The Swift package that wraps it, on a Mac:

```sh
script/build_rust_core.sh
swift test --package-path crates/CmdimeCore
```

`script/build_rust_core.sh` writes `crates/CmdimeCore/CmdimeFFI.xcframework`. Run it again after a change
under `crates/`; without it SwiftPM reports that the binary target is missing.
