//! What script/build_rust_core.sh deletes. It runs in a folder made for the test, with a cargo and a swift
//! that only say what the test has them say.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

const LINKED_BY_US: [&str; 3] = ["CmdIME", "keyboardctl", "CmdIMEPackageTests.xctest"];
const NOT_OURS: [&str; 2] = ["OtherPackageTests.xctest", "Other"];

struct Checkout {
    folder: PathBuf,
    root: PathBuf,
}

impl Checkout {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("cmdime-build-script-{}-{name}", std::process::id()));
        // A folder as the system names it: /tmp is a link on a Mac.
        fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let root = folder.join("checkout");
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in [
            "script/build_rust_core.sh",
            "crates/cmdime-ffi/include/cmdime.h",
            "crates/cmdime-ffi/include/module.modulemap",
            "crates/cmdime-ffi/xcframework.plist",
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::copy(here.join("../..").join(file), root.join(file)).unwrap();
        }
        let library = root.join("target/aarch64-apple-darwin/release");
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("libcmdime_ffi.a"), "one").unwrap();
        fs::create_dir_all(folder.join("bin")).unwrap();
        for (program, text) in [("cargo", "exit 0"), ("swift", "echo \"$PRODUCTS\"")] {
            let path = folder.join("bin").join(program);
            fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { folder, root }
    }

    fn library(&self, text: &str) {
        fs::write(self.root.join("target/aarch64-apple-darwin/release/libcmdime_ffi.a"), text).unwrap();
    }

    /// Whether the script ends well, with SwiftPM naming this folder.
    fn build(&self, products: &str) -> bool {
        let path = format!("{}:/usr/bin:/bin", self.folder.join("bin").display());
        let output = Command::new("bash")
            .arg(self.root.join("script/build_rust_core.sh"))
            .env("PATH", path)
            .env("PRODUCTS", products)
            .output()
            .unwrap();
        println!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        output.status.success()
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).unwrap();
    }
}

fn fill(folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    for name in LINKED_BY_US.iter().chain(&NOT_OURS) {
        if name.ends_with(".xctest") {
            fs::create_dir_all(folder.join(name)).unwrap();
            fs::write(folder.join(name).join("inside"), name).unwrap();
        } else {
            fs::write(folder.join(name), name).unwrap();
        }
    }
}

fn left_in(folder: &Path) -> Vec<&'static str> {
    LINKED_BY_US.into_iter().chain(NOT_OURS).filter(|name| folder.join(name).exists()).collect()
}

#[test]
fn a_new_library_removes_what_this_package_has_linked_and_nothing_else() {
    let checkout = Checkout::new("own");
    let products = checkout.root.join(".build/arm64-apple-macosx/debug");
    fill(&products);

    assert!(checkout.build(products.to_str().unwrap()));
    assert_eq!(left_in(&products), NOT_OURS);

    // The same library again: what was linked since has it.
    fill(&products);
    assert!(checkout.build(products.to_str().unwrap()));
    assert_eq!(left_in(&products).len(), 5);
}

/// The new library is in its place, and the run ends before anything is removed: what is there still has the old one.
#[test]
fn a_run_cut_short_leaves_the_next_one_with_everything_to_remove() {
    let checkout = Checkout::new("cut-short");
    let products = checkout.root.join(".build/debug");
    fill(&products);
    assert!(checkout.build(products.to_str().unwrap()));

    let header = checkout.root.join("crates/cmdime-ffi/include/cmdime.h");
    let away = header.with_extension("away");
    // Then the same library again, and then the one from before: somebody may have linked in between.
    for next in ["two", "one"] {
        fill(&products);
        checkout.library("two");
        fs::rename(&header, &away).unwrap();
        assert!(!checkout.build(products.to_str().unwrap()), "there is no header to copy");
        assert_eq!(left_in(&products).len(), 5);
        let placed = checkout.root.join("crates/CmdimeCore/CmdimeFFI.xcframework/macos-arm64/libcmdime_ffi.a");
        assert_eq!(fs::read_to_string(placed).unwrap(), "two");

        fs::rename(&away, &header).unwrap();
        checkout.library(next);
        assert!(checkout.build(products.to_str().unwrap()));
        assert_eq!(left_in(&products), NOT_OURS, "{next}");

        fill(&products);
        assert!(checkout.build(products.to_str().unwrap()));
        assert_eq!(left_in(&products).len(), 5, "{next}: it was all removed");
    }
}

#[test]
fn a_build_folder_that_is_a_link_is_left_alone() {
    let checkout = Checkout::new("linked");
    let outside = checkout.folder.join("somebody else's");
    fill(&outside.join("debug"));
    fs::write(outside.join("cmdime-core.sha256"), "theirs").unwrap();
    symlink(&outside, checkout.root.join(".build")).unwrap();

    for _ in 0..2 {
        assert!(!checkout.build(checkout.root.join(".build/debug").to_str().unwrap()));
    }
    assert_eq!(left_in(&outside.join("debug")).len(), 5);
    assert_eq!(fs::read_to_string(outside.join("cmdime-core.sha256")).unwrap(), "theirs");
}

#[test]
fn a_folder_outside_this_checkout_is_left_alone() {
    let checkout = Checkout::new("outside");
    let outside = checkout.folder.join("somebody else's");
    fill(&outside);
    let link = checkout.root.join(".build/debug");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&outside, &link).unwrap();
    let beside = checkout.folder.join("checkout.build/debug");
    fill(&beside);

    // Every time, not only the first: the old core may still be in what is there.
    for products in [&link, &link, &outside, &beside, &checkout.root.join(".build/../../checkout.build/debug")] {
        assert!(!checkout.build(products.to_str().unwrap()), "{products:?}");
    }
    assert_eq!(left_in(&outside).len(), 5);
    assert_eq!(left_in(&beside).len(), 5);
}

#[test]
fn a_folder_that_is_not_there_yet_has_nothing_to_remove_and_no_folder_at_all_is_an_error() {
    let checkout = Checkout::new("none");
    assert!(!checkout.build(""));
    assert!(checkout.build(checkout.root.join(".build/debug").to_str().unwrap()));
}
