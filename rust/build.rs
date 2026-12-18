//! What `cargo build --features native` needs besides the crate: nothing is
//! done here without that feature.
//!
//! With it, `parlesc` makes programs of the system by itself (`-o`, see
//! `src/native.rs`), and so do the programs it makes of compilers: what
//! they do it with is the *load*, a file that is made here and that
//! `parlesc` is built with inside.  It is
//!
//! * the library that such a program is linked with, which is the static
//!   library of this crate: it is built here, by a `cargo` of its own, in
//!   the release profile and without the feature (`PARLES_RUNTIME` names a
//!   library to take in its place), and then relieved of what no program
//!   is linked with (`trim`), which is two thirds of it, and
//! * LLVM and its linker LLD as one shared library, by way of
//!   `native/shim.cpp`, which is compiled and linked here with the C++
//!   compiler (`CXX`, or `c++`) as `llvm-config` says (`LLVM_CONFIG`, or
//!   the `llvm-config` that is found: LLVM 18 or later, with its static
//!   libraries and those of LLD).
//!
//! Nothing of LLVM is linked into `parlesc` itself: it loads the shared
//! library from the bytes it carries, when it is asked for a program.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_NATIVE").is_none() {
        return;
    }
    for name in ["LLVM_CONFIG", "CXX", "PARLES_RUNTIME"] {
        println!("cargo:rerun-if-env-changed={}", name);
    }
    println!("cargo:rerun-if-changed=native/shim.cpp");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let target = std::env::var("TARGET").expect("TARGET");
    if !target.contains("linux") {
        stop(&format!(
            "the feature `native` is for Linux so far, and this is {}: \
             build without it, and give what `parlesc --llvm` writes to clang",
            target
        ));
    }
    runtime(&out, &target);
    trim(&out.join("libparles.a"));
    llvm(&out);
    // the load: how long it is, how long the two files are, and the files
    let read = |name: &str| -> Vec<u8> {
        let path = out.join(name);
        std::fs::read(&path).unwrap_or_else(|e| stop(&format!("{}: {}", path.display(), e)))
    };
    let (library, shared) = (read("libparles.a"), read("libparlesllvm.so"));
    let mut load = Vec::with_capacity(24 + library.len() + shared.len());
    for number in [24 + library.len() + shared.len(), library.len(), shared.len()] {
        load.extend((number as u64).to_le_bytes());
    }
    load.extend(library);
    load.extend(shared);
    let path = out.join("load");
    if let Err(e) = std::fs::write(&path, load) {
        stop(&format!("{}: {}", path.display(), e));
    }
}

fn stop(message: &str) -> ! {
    eprintln!("error: {}", message);
    std::process::exit(1);
}

/// What a command prints, if it ends well.
fn printed(command: &mut Command) -> Option<String> {
    let out = command.output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

/// The library that compiled programs are linked with, as
/// `$OUT_DIR/libparles.a`.
fn runtime(out: &Path, target: &str) {
    let library = out.join("libparles.a");
    if let Some(given) = std::env::var_os("PARLES_RUNTIME") {
        if let Err(e) = std::fs::copy(&given, &library) {
            stop(&format!("PARLES_RUNTIME: {}: {}", Path::new(&given).display(), e));
        }
        return;
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let dir = out.join("runtime");
    let mut build = Command::new(cargo);
    build
        .args(["build", "--release", "--lib", "--target", target, "--manifest-path"])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&dir);
    // (what is said to this script about the crate is not for that build)
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        if name.starts_with("CARGO_FEATURE_") || name.starts_with("CARGO_CFG_") || name == "CARGO_ENCODED_RUSTFLAGS" {
            build.env_remove(name);
        }
    }
    match build.status() {
        Ok(status) if status.success() => {}
        Ok(_) => stop("the library of compiled programs could not be built"),
        Err(e) => stop(&format!("cargo, for the library of compiled programs: {}", e)),
    }
    let built = dir.join(target).join("release").join("libparles.a");
    if let Err(e) = std::fs::copy(&built, &library) {
        stop(&format!("{}: {}", built.display(), e));
    }
}

/// Takes out of the library what the linker has no use for: what is there
/// for a debugger, and the LLVM code that the objects of Rust's own library
/// have beside their code (`.llvmbc`, `.llvmcmd`), which is for a compiler
/// that would put several of them together.  The library is 8 megabytes
/// after it and 28 before, and the programs that are made with it are the
/// same in all that is loaded (their tables of symbols are a little
/// shorter).
///
/// `llvm-objcopy` does it, which is where `llvm-config` is, or else the
/// `objcopy` of the system.  If there is neither, the library is carried
/// as it is, and cargo says so.
fn trim(library: &Path) {
    let (config, _) = llvm_config();
    let beside = printed(Command::new(&config).arg("--bindir")).map(|dir| Path::new(&dir).join("llvm-objcopy"));
    let tools = beside.into_iter().chain([PathBuf::from("llvm-objcopy"), PathBuf::from("objcopy")]);
    let trimmed = library.with_extension("trimmed");
    for tool in tools {
        let status = Command::new(&tool)
            .args(["--strip-debug", "--remove-section=.llvmbc", "--remove-section=.llvmcmd"])
            .arg(library)
            .arg(&trimmed)
            .status();
        if matches!(status, Ok(status) if status.success()) {
            if let Err(e) = std::fs::rename(&trimmed, library) {
                stop(&format!("{}: {}", library.display(), e));
            }
            return;
        }
    }
    let _ = std::fs::remove_file(&trimmed);
    println!(
        "cargo:warning=no llvm-objcopy and no objcopy: the library that the compiler carries is 20 megabytes \
         larger than it has to be"
    );
}

/// The `llvm-config` to ask, and the version it is of.
fn llvm_config() -> (String, u32) {
    let major = |name: &str| -> Option<u32> {
        printed(Command::new(name).arg("--version"))?.split('.').next()?.parse().ok()
    };
    if let Ok(given) = std::env::var("LLVM_CONFIG") {
        match major(&given) {
            Some(version) => return (given, version),
            None => stop(&format!("LLVM_CONFIG: {} does not run", given)),
        }
    }
    let mut names = vec!["llvm-config".to_string()];
    names.extend((18..=24).rev().map(|n| format!("llvm-config-{}", n)));
    let mut old = None;
    for name in names {
        match major(&name) {
            Some(version) if version >= 18 => return (name, version),
            Some(version) => old = Some(version),
            None => {}
        }
    }
    match old {
        Some(version) => stop(&format!("llvm-config is of LLVM {}: 18 or later is needed (LLVM_CONFIG names another)", version)),
        None => stop("the feature `native` needs LLVM 18 or later: no llvm-config was found (LLVM_CONFIG names one)"),
    }
}

/// The name that LLVM has for the processors of a system.
fn processors(system: &str) -> Option<&'static str> {
    let arch = system.split('-').next().unwrap_or("");
    Some(match arch {
        "x86_64" | "amd64" | "i386" | "i486" | "i586" | "i686" => "X86",
        "aarch64" | "arm64" => "AArch64",
        "riscv32" | "riscv64" => "RISCV",
        "powerpc" | "powerpc64" | "powerpc64le" | "ppc64" | "ppc64le" => "PowerPC",
        "s390x" => "SystemZ",
        "loongarch64" => "LoongArch",
        _ if arch.starts_with("arm") || arch.starts_with("thumb") => "ARM",
        _ => return None,
    })
}

/// Compiles `native/shim.cpp` and links it with LLVM and LLD, as
/// `$OUT_DIR/libparlesllvm.so`.
fn llvm(out: &Path) {
    let (config, version) = llvm_config();
    if version < 18 {
        stop(&format!("{} is of LLVM {}: 18 or later is needed", config, version));
    }
    let ask = |args: &[&str]| -> Vec<String> {
        match printed(Command::new(&config).args(args)) {
            Some(text) => text.split_whitespace().map(str::to_string).collect(),
            None => stop(&format!("{} {} failed", config, args.join(" "))),
        }
    };
    let compiler = std::env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let compile = |source: &Path, object: &Path| {
        let status = Command::new(&compiler)
            .args(ask(&["--cxxflags"]))
            .args(["-O1", "-fPIC", "-c"])
            .arg(source)
            .arg("-o")
            .arg(object)
            .status();
        match status {
            Ok(status) if status.success() => {}
            Ok(_) => stop(&format!("{} could not compile {}", compiler, source.display())),
            Err(e) => stop(&format!("{} (the C++ compiler; CXX names another): {}", compiler, e)),
        }
    };
    let shim = out.join("shim.o");
    compile(Path::new("native/shim.cpp"), &shim);
    let mut link = vec![shim.display().to_string()];

    // LLD prepares every kind of processor that LLVM was built for, since
    // it can be given LLVM code to link.  It is not given any here, so the
    // others are left out, and what would prepare them does nothing: the
    // compiler is half the size for it.
    let system = ask(&["--host-target"]).concat();
    let built = ask(&["--targets-built"]);
    let mut components = vec!["passes", "irreader", "lto", "option", "debuginfodwarf"];
    match processors(&system).filter(|own| built.iter().any(|name| name == own)) {
        Some(own) => {
            components.push("native");
            let mut stubs = String::from("extern \"C\" {\n");
            for name in built.iter().filter(|name| name.as_str() != own) {
                for part in ["Target", "TargetInfo", "TargetMC", "AsmParser", "AsmPrinter"] {
                    stubs.push_str(&format!("void LLVMInitialize{}{}() {{}}\n", name, part));
                }
            }
            stubs.push_str("}\n");
            let source = out.join("stubs.cpp");
            std::fs::write(&source, stubs).expect("the file is written");
            let object = out.join("stubs.o");
            compile(&source, &object);
            link.push(object.display().to_string());
        }
        None => components.push("all-targets"),
    }

    link.push(format!("-L{}", ask(&["--libdir"]).concat()));
    link.extend(["-llldELF", "-llldCommon"].map(str::to_string));
    let mut libs = vec!["--link-static", "--libs"];
    libs.extend(components.iter());
    link.extend(ask(&libs));
    link.extend(ask(&["--link-static", "--system-libs"]));
    // The library is whole in itself but for the system's own libraries:
    // what it has of C++ is inside it, nothing of it is seen from outside
    // but the functions of `shim.cpp`, and what is not used is left out.
    let shared = out.join("libparlesllvm.so");
    let status = Command::new(&compiler)
        .arg("-shared")
        .arg("-o")
        .arg(&shared)
        .args(&link)
        .args(["-static-libstdc++", "-static-libgcc"])
        .args(["-Wl,--gc-sections", "-Wl,--exclude-libs,ALL", "-Wl,-s", "-Wl,--no-undefined"])
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(_) => stop(&format!("{} could not link LLVM and LLD into a shared library", compiler)),
        Err(e) => stop(&format!("{} (the C++ compiler; CXX names another): {}", compiler, e)),
    }
}
