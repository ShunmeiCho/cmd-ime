//! What script/build_rust_core.sh deletes and how it names a build, and what script/check_linked_core.sh lets
//! pass. They run in a folder made for the test, with a cargo and a swift that only say what the test has them
//! say.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

const LINKED_BY_US: [&str; 3] = ["CmdIME", "keyboardctl", "CmdIMEPackageTests.xctest"];
const NOT_OURS: [&str; 2] = ["OtherPackageTests.xctest", "Other"];
const SOURCES: [&str; 6] = [
    "Cargo.toml",
    "Cargo.lock",
    "crates/cmdime-core/Cargo.toml",
    "crates/cmdime-core/src/lib.rs",
    "crates/cmdime-ffi/Cargo.toml",
    "crates/cmdime-ffi/src/lib.rs",
];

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
            "script/check_linked_core.sh",
            "crates/cmdime-ffi/include/cmdime.h",
            "crates/cmdime-ffi/include/module.modulemap",
            "crates/cmdime-ffi/xcframework.plist",
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::copy(here.join("../..").join(file), root.join(file)).unwrap();
        }
        for source in SOURCES {
            fs::create_dir_all(root.join(source).parent().unwrap()).unwrap();
            fs::write(root.join(source), source).unwrap();
        }
        let library = root.join("target/aarch64-apple-darwin/release");
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("libcmdime_ffi.a"), "one").unwrap();
        fs::create_dir_all(folder.join("bin")).unwrap();
        for (program, text) in [("cargo", "echo \"$CMDIME_CORE_BUILD\" > \"$0.build\""), ("swift", "echo \"$PRODUCTS\"")] {
            let path = folder.join("bin").join(program);
            fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { folder, root }
    }

    fn library(&self, text: &str) {
        fs::write(self.root.join("target/aarch64-apple-darwin/release/libcmdime_ffi.a"), text).unwrap();
    }

    /// The library in the place SwiftPM links it from.
    fn placed(&self) -> PathBuf {
        self.root.join("crates/CmdimeCore/CmdimeFFI.xcframework/macos-arm64/libcmdime_ffi.a")
    }

    /// Whether the script ends well, with SwiftPM naming this folder.
    fn build(&self, products: &str) -> bool {
        self.run("build_rust_core.sh", products, &[])
    }

    /// What the script told cargo the build is called.
    fn build_name(&self) -> String {
        fs::read_to_string(self.folder.join("bin/cargo.build")).unwrap().trim_end().to_owned()
    }

    /// Whether each of the programs passes for having the library in its place in it.
    fn check(&self, programs: &[&str]) -> bool {
        self.run("check_linked_core.sh", "", programs)
    }

    fn run(&self, script: &str, products: &str, arguments: &[&str]) -> bool {
        self.outcome(script, products, arguments).0
    }

    /// Whether the script ends well, and what it says.
    fn outcome(&self, script: &str, products: &str, arguments: &[&str]) -> (bool, String) {
        let path = format!("{}:/usr/bin:/bin", self.folder.join("bin").display());
        let output = Command::new("bash")
            .arg(self.root.join("script").join(script))
            .args(arguments)
            .current_dir(&self.folder)
            .env("PATH", path)
            .env("PRODUCTS", products)
            .output()
            .unwrap();
        let said = [output.stdout, output.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        println!("{said}");
        (output.status.success(), said)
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
        assert_eq!(fs::read_to_string(checkout.placed()).unwrap(), "two");

        fs::rename(&away, &header).unwrap();
        checkout.library(next);
        assert!(checkout.build(products.to_str().unwrap()));
        assert_eq!(left_in(&products), NOT_OURS, "{next}");

        fill(&products);
        assert!(checkout.build(products.to_str().unwrap()));
        assert_eq!(left_in(&products).len(), 5, "{next}: it was all removed");
    }
}

/// Somebody puts another library there, or takes it away, and links with what is there then.
#[test]
fn a_library_that_is_not_the_one_put_there_leaves_everything_to_remove() {
    let checkout = Checkout::new("swapped");
    let products = checkout.root.join(".build/debug");
    fill(&products);
    assert!(checkout.build(products.to_str().unwrap()));

    for swap in [|placed: &Path| fs::write(placed, "somebody's"), |placed: &Path| fs::remove_file(placed)] {
        fill(&products);
        swap(&checkout.placed()).unwrap();
        assert!(checkout.build(products.to_str().unwrap()));
        assert_eq!(fs::read_to_string(checkout.placed()).unwrap(), "one");
        assert_eq!(left_in(&products), NOT_OURS);
    }
}

/// A link that says everything was removed says it of another folder.
#[test]
fn what_a_link_says_was_removed_is_not_believed() {
    let checkout = Checkout::new("believed");
    let products = checkout.root.join(".build/debug");
    fill(&products);
    assert!(checkout.build(products.to_str().unwrap()));
    let note = checkout.root.join(".build/cmdime-core.sha256");
    let outside = checkout.folder.join("somebody else's");
    fs::create_dir_all(&outside).unwrap();
    fs::rename(&note, outside.join("note")).unwrap();
    let theirs = fs::read_to_string(outside.join("note")).unwrap();
    symlink(outside.join("note"), &note).unwrap();
    fill(&products);

    assert!(checkout.build(products.to_str().unwrap()));
    assert_eq!(left_in(&products), NOT_OURS);
    assert_eq!(fs::read_to_string(outside.join("note")).unwrap(), theirs);
    assert!(!note.is_symlink());

    // The whole folder now, with a note that is right.
    fill(&products);
    fs::rename(checkout.root.join(".build"), outside.join("build")).unwrap();
    symlink(outside.join("build"), checkout.root.join(".build")).unwrap();
    assert!(!checkout.build(products.to_str().unwrap()));
    assert_eq!(left_in(&products).len(), 5);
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

/// Every file under a folder with what is in it, and every link with where it leads.
fn all_in(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_symlink() {
            found.push((path.clone(), fs::read_link(&path).unwrap().display().to_string()));
        } else if path.is_dir() {
            found.extend(all_in(&path));
        } else {
            found.push((path.clone(), fs::read_to_string(&path).unwrap()));
        }
    }
    found.sort();
    found
}

/// What the script writes goes into this checkout: a link where the library goes may lead anywhere.
#[test]
fn a_link_where_the_library_goes_stops_the_run_and_nothing_is_written() {
    const FRAMEWORK: &str = "crates/CmdimeCore/CmdimeFFI.xcframework";
    let places = [
        "",
        "Info.plist",
        "macos-arm64",
        "macos-arm64/libcmdime_ffi.a",
        "macos-arm64/Headers",
        "macos-arm64/Headers/cmdime.h",
        "macos-arm64/Headers/module.modulemap",
    ];
    for (number, place) in places.into_iter().enumerate() {
        for leads_somewhere in [true, false] {
            let checkout = Checkout::new(&format!("link-{number}-{leads_somewhere}"));
            let products = checkout.root.join(".build/debug");
            let products = products.to_str().unwrap();
            assert!(checkout.build(products));

            let framework = checkout.root.join(FRAMEWORK);
            let link = if place.is_empty() { framework } else { framework.join(place) };
            let outside = checkout.folder.join("somebody else's");
            fs::rename(&link, &outside).unwrap();
            if outside.is_file() {
                fs::write(&outside, "theirs").unwrap();
            }
            let away = checkout.folder.join("away");
            if !leads_somewhere {
                fs::rename(&outside, &away).unwrap();
            }
            symlink(&outside, &link).unwrap();
            // Everything it would write is another now.
            for source in ["include/cmdime.h", "include/module.modulemap", "xcframework.plist"] {
                fs::write(checkout.root.join("crates/cmdime-ffi").join(source), "new").unwrap();
            }
            checkout.library("two");
            fs::remove_file(checkout.folder.join("bin/cargo.build")).unwrap();
            let before = all_in(&checkout.folder);

            let (ended_well, said) = checkout.outcome("build_rust_core.sh", products, &[]);
            assert!(all_in(&checkout.folder) == before, "{place:?}: it wrote something");
            assert!(!ended_well, "{place:?}");
            assert!(said.contains(&format!("{} is a link", link.display())), "{place:?}: {said}");

            // With what was there back in its place, it runs as ever.
            fs::remove_file(&link).unwrap();
            fs::rename(if leads_somewhere { &outside } else { &away }, &link).unwrap();
            assert!(checkout.build(products), "{place:?}");
            assert_eq!(fs::read_to_string(checkout.placed()).unwrap(), "two");
        }
    }
}

/// Two names of one file: writing into it would change what the other one is a name of.
#[test]
fn a_file_that_has_another_name_elsewhere_is_not_written_into() {
    let checkout = Checkout::new("two-names");
    let products = checkout.root.join(".build/debug");
    assert!(checkout.build(products.to_str().unwrap()));
    let outside = checkout.folder.join("somebody else's");
    fs::hard_link(checkout.placed(), &outside).unwrap();

    checkout.library("two");
    assert!(checkout.build(products.to_str().unwrap()));
    assert_eq!(fs::read_to_string(checkout.placed()).unwrap(), "two");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "one");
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

#[test]
fn a_build_is_named_after_what_it_is_built_from() {
    let checkout = Checkout::new("named");
    let name = || {
        assert!(checkout.build(checkout.root.join(".build/debug").to_str().unwrap()));
        checkout.build_name()
    };
    let first = name();
    let digest = first.strip_prefix("cmdime-core-build:").and_then(|rest| rest.strip_suffix(';')).unwrap();
    assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()), "{first}");
    assert_eq!(name(), first);

    let mut names = vec![first];
    for source in SOURCES {
        fs::write(checkout.root.join(source), "changed").unwrap();
        let next = name();
        assert!(!names.contains(&next), "{source}");
        names.push(next);
    }
    let added = checkout.root.join("crates/cmdime-core/src/more/added.rs");
    fs::create_dir_all(added.parent().unwrap()).unwrap();
    fs::write(added, "").unwrap();
    assert!(!names.contains(&name()));

    fs::remove_file(checkout.root.join(SOURCES[0])).unwrap();
    assert!(!checkout.build(checkout.root.join(".build/debug").to_str().unwrap()), "one is missing");
}

#[test]
fn a_program_passes_only_with_the_core_that_was_built() {
    let checkout = Checkout::new("linked-core");
    let build = |letter: &str| format!("cmdime-core-build:{};", letter.repeat(64));
    let write = |path: &Path, text: String| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Text of a program lies among other bytes, some of them right behind it.
        fs::write(path, [b"\0\xff\n", text.as_bytes(), b"abc\0\xfe"].concat()).unwrap();
    };
    let programs = [
        ("current", build("a")),
        ("twice", build("a") + &build("a")),
        ("older", build("b")),
        ("both", build("a") + &build("b")),
        ("none", String::new()),
        ("unmarked", "cmdime-core-build:unmarked;".to_owned()),
        ("cut", build("a").replace(';', "")),
    ];
    for (name, text) in &programs {
        write(&checkout.folder.join(name), text.clone());
    }
    assert!(!checkout.check(&["current"]), "there is no library yet");

    write(&checkout.placed(), build("a") + &build("a"));
    assert!(checkout.check(&["current", "twice"]));
    for (name, _) in &programs[2..] {
        assert!(!checkout.check(&["current", name]), "{name}");
        assert!(!checkout.check(&[name, "current"]), "{name}");
    }
    assert!(!checkout.check(&["not there"]));
    assert!(!checkout.check(&[]));

    // A library that does not say what it was built from proves nothing, not even for a program like it.
    for (name, text) in &programs[3..] {
        write(&checkout.placed(), text.clone());
        assert!(!checkout.check(&[name]), "{name}");
    }
}
