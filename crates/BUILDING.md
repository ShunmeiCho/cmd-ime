# Building CmdIME with its Rust core

You need macOS on Apple Silicon, Xcode or its command line tools, and Rust 1.90 or later from
<https://rustup.rs>.

The core on its own, on any platform:

```sh
cargo test --workspace --locked
```

On a Mac, the library the app links comes first, then the Swift package that wraps it and the app:

```sh
script/build_rust_core.sh
swift test --package-path crates/CmdimeCore
swift test
```

`script/build_rust_core.sh` writes `crates/CmdimeCore/CmdimeFFI.xcframework`. Run it again after a change
under `crates/`; without it SwiftPM reports that the binary target is missing.

The app as a zip in `dist/`, signed for this Mac only and not notarized:

```sh
CODESIGN_IDENTITY=- CMDIME_ALLOW_UNNOTARIZED=1 CMDIME_SKIP_NOTARIZE=1 ./script/package_app.sh
```

`script/package_app.sh` and `script/build_and_run.sh` build the library themselves.
