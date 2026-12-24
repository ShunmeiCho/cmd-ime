// swift-tools-version: 6.0
import PackageDescription

// Swift's door to the Rust core. script/build_rust_core.sh makes CmdimeFFI.xcframework, which is not in
// the repository; run it before the first build and after a change under crates/.
let package = Package(
    name: "CmdimeCore",
    platforms: [
        .macOS(.v13),
    ],
    products: [
        .library(name: "CmdimeCore", targets: ["CmdimeCore"]),
    ],
    targets: [
        .binaryTarget(name: "CmdimeFFI", path: "CmdimeFFI.xcframework"),
        .target(name: "CmdimeCore", dependencies: ["CmdimeFFI"]),
        .testTarget(name: "CmdimeCoreTests", dependencies: ["CmdimeCore"]),
    ]
)
