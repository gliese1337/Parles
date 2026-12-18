//! Programs of the system, made by the compiler itself (`parlesc -o`).
//!
//! This is part of `parlesc` when the crate is built with the feature
//! `native`, and of nothing else.  The LLVM code of a program (`llvm.rs`)
//! is not written out for `clang`: LLVM is in the compiler, and makes the
//! object file of it; LLVM's linker, LLD, is in the compiler too, and links
//! that file with the library of compiled programs (`vm::rt`), which the
//! compiler carries as well (`build.rs` puts it there).  No other program
//! is run, and nothing of Parles has to be anywhere on the machine.
//!
//! What has to be there is what a program of the system is always made
//! with: its C library, and the files that begin and end a program
//! (`Scrt1.o`, `crti.o`, `crtn.o` of the C library; `crtbeginS.o`,
//! `crtendS.o`, `libgcc` of GCC).  `Linux::find` says where they are looked
//! for.
//!
//! The object file is the one that `clang -c` makes of the same code, to
//! the byte (`native/shim.cpp`), and the program is linked as `clang`
//! would have it linked, but that what the program does not use of the
//! library is left out of it, as is what a debugger would read.

use std::ffi::{c_char, c_int, CStr, CString};
use std::path::{Path, PathBuf};

extern "C" {
    fn parles_native_object(
        ir: *const u8,
        length: usize,
        level: c_int,
        name: *const c_char,
        path: *const c_char,
        message: *mut *mut c_char,
    ) -> c_int;
    fn parles_native_link(arguments: *const *const c_char, count: usize, message: *mut *mut c_char) -> c_int;
    fn parles_native_target(triple: *mut *mut c_char);
    fn parles_native_version(version: *mut *mut c_char);
    fn parles_native_free(message: *mut c_char);
}

/// The library that a compiled program is linked with.
static LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libparles.a"));

/// The text that the other side hands over, which is then let go of.
unsafe fn taken(text: *mut c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    let owned = CStr::from_ptr(text).to_string_lossy().trim_end().to_string();
    parles_native_free(text);
    owned
}

fn c_string(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| format!("{:?}: a name cannot have the character 0 in it", text))
}

fn c_path(path: &Path) -> Result<CString, String> {
    c_string(&path.to_string_lossy())
}

/// The system that programs are made for (`x86_64-pc-linux-gnu`).
pub fn target() -> String {
    let mut triple = std::ptr::null_mut();
    unsafe {
        parles_native_target(&mut triple);
        taken(triple)
    }
}

/// The version of the LLVM that is in the compiler.
pub fn version() -> String {
    let mut version = std::ptr::null_mut();
    unsafe {
        parles_native_version(&mut version);
        taken(version)
    }
}

/// Writes the object file `path` of the LLVM code `code`, which is called
/// `name`; `level` is 0 to 3, as the `-O` of clang.
pub fn object(code: &str, level: u8, name: &str, path: &Path) -> Result<(), String> {
    let (name, path) = (c_string(name)?, c_path(path)?);
    let mut message = std::ptr::null_mut();
    let failed = unsafe {
        parles_native_object(code.as_ptr(), code.len(), level as c_int, name.as_ptr(), path.as_ptr(), &mut message)
    };
    if failed == 0 {
        Ok(())
    } else {
        Err(unsafe { taken(message) })
    }
}

/// Runs the linker that is in the compiler, as `ld.lld` with these
/// arguments.
fn link(arguments: &[String]) -> Result<(), String> {
    let mut owned = vec![c_string("ld.lld")?];
    for argument in arguments {
        owned.push(c_string(argument)?);
    }
    let pointers: Vec<*const c_char> = owned.iter().map(|argument| argument.as_ptr()).collect();
    let mut message = std::ptr::null_mut();
    let failed = unsafe { parles_native_link(pointers.as_ptr(), pointers.len(), &mut message) };
    if failed == 0 {
        Ok(())
    } else {
        Err(unsafe { taken(message) })
    }
}

/// Where a Linux system keeps what its programs are linked with.
struct Linux {
    /// What the linker calls the kind of program (`-m`).
    emulation: &'static str,
    /// The program that loads the program's libraries when it starts.
    loader: &'static str,
    /// The directory of `Scrt1.o`, `crti.o` and `crtn.o`: the C library's.
    libc: PathBuf,
    /// The directory of `crtbeginS.o`, `crtendS.o` and `libgcc.a`: GCC's.
    gcc: PathBuf,
    /// The directories that libraries are looked for in.
    libraries: Vec<PathBuf>,
}

impl Linux {
    /// Looks for them as the C compilers do: the C library's files in the
    /// directory of the system's kind (`/usr/lib/x86_64-linux-gnu`), or in
    /// `/usr/lib64` or `/usr/lib`; GCC's in the directory of its latest
    /// version (`/usr/lib/gcc/x86_64-linux-gnu/13`).
    fn find(target: &str) -> Result<Linux, String> {
        let arch = target.split('-').next().unwrap_or("");
        let (emulation, loader, kind) = match arch {
            "x86_64" => ("elf_x86_64", "/lib64/ld-linux-x86-64.so.2", "x86_64-linux-gnu"),
            "aarch64" => ("aarch64linux", "/lib/ld-linux-aarch64.so.1", "aarch64-linux-gnu"),
            _ => return Err(format!("no programs are made for {} yet: x86_64 and aarch64 Linux only", target)),
        };
        if !target.contains("linux") || target.contains("musl") || target.contains("android") {
            return Err(format!("no programs are made for {} yet: Linux with the GNU C library only", target));
        }
        let places: Vec<PathBuf> = [
            format!("/usr/lib/{}", kind),
            "/usr/lib64".to_string(),
            format!("/lib/{}", kind),
            "/lib64".to_string(),
            "/usr/lib".to_string(),
            "/lib".to_string(),
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
        .collect();
        let libc = places
            .iter()
            .find(|dir| ["Scrt1.o", "crti.o", "crtn.o"].iter().all(|file| dir.join(file).is_file()))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "the C library's files for making programs (Scrt1.o, crti.o, crtn.o) are not on this machine \
                     (looked in /usr/lib/{}, /usr/lib64, /usr/lib): the package is libc6-dev, or glibc-devel",
                    kind
                )
            })?;
        // GCC's: the directories are named after the system (in more ways
        // than one) and then after the version
        let mut found: Vec<(Vec<u32>, PathBuf)> = Vec::new();
        for root in ["/usr/lib/gcc", "/usr/lib64/gcc", "/usr/lib/gcc-cross"] {
            for system in subdirectories(Path::new(root)) {
                if !system.file_name().map_or(false, |name| name.to_string_lossy().starts_with(arch)) {
                    continue;
                }
                for version in subdirectories(&system) {
                    if ["crtbeginS.o", "crtendS.o", "libgcc.a"].iter().all(|file| version.join(file).is_file()) {
                        let name = version.file_name().unwrap().to_string_lossy().into_owned();
                        let numbers = name.split('.').map(|part| part.parse().unwrap_or(0)).collect();
                        found.push((numbers, version));
                    }
                }
            }
        }
        found.sort();
        let gcc = found.pop().map(|(_, dir)| dir).ok_or_else(|| {
            format!(
                "GCC's files for making programs (crtbeginS.o, crtendS.o, libgcc.a) are not on this machine \
                 (looked in /usr/lib/gcc/{}*/*, /usr/lib64/gcc/{}*/*): the package is gcc",
                arch, arch
            )
        })?;
        let mut libraries = vec![gcc.clone()];
        libraries.extend(places);
        Ok(Linux { emulation, loader, libc, gcc, libraries })
    }

    /// What the linker is told, to make the program `out` of the object
    /// file and the library: what `clang` tells it, and to leave out what
    /// the program does not use (`--gc-sections`) and what is for a
    /// debugger (`--strip-debug`).
    fn arguments(&self, object: &Path, library: &Path, out: &Path) -> Vec<String> {
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let mut arguments: Vec<String> = [
            "-z", "relro", "--hash-style=gnu", "--eh-frame-hdr", "-m", self.emulation, "-pie",
            "--gc-sections", "--strip-debug", "-dynamic-linker", self.loader, "-o",
        ]
        .iter()
        .map(|argument| argument.to_string())
        .collect();
        arguments.push(text(out.to_path_buf()));
        arguments.push(text(self.libc.join("Scrt1.o")));
        arguments.push(text(self.libc.join("crti.o")));
        arguments.push(text(self.gcc.join("crtbeginS.o")));
        for dir in &self.libraries {
            arguments.push(format!("-L{}", dir.display()));
        }
        arguments.push(text(object.to_path_buf()));
        arguments.push(text(library.to_path_buf()));
        let libraries = [
            "-lpthread", "-ldl", "-lm", "-lgcc", "--as-needed", "-lgcc_s", "--no-as-needed", "-lc", "-lgcc",
            "--as-needed", "-lgcc_s", "--no-as-needed",
        ];
        arguments.extend(libraries.iter().map(|argument| argument.to_string()));
        arguments.push(text(self.gcc.join("crtendS.o")));
        arguments.push(text(self.libc.join("crtn.o")));
        arguments
    }
}

fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect(),
        Err(_) => Vec::new(),
    };
    found.sort();
    found
}

/// A directory of the compiler's own, for the files that the linker reads:
/// it is gone when the compiler is done.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, String> {
        let base = std::env::temp_dir();
        let mut said = String::new();
        for n in 0..100 {
            let dir = base.join(format!("parlesc-{}-{}", std::process::id(), n));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Scratch(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    said = format!("{}: {}", dir.display(), e);
                    break;
                }
            }
        }
        Err(format!("no directory for the files of the linker: {}", said))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Makes the program `out` of the LLVM code `code`, which is called `name`.
/// With `report`, says how long each part took, as the compiler does of
/// its passes.
pub fn program(code: &str, level: u8, name: &str, out: &Path, report: bool) -> Result<(), String> {
    let mut last = std::time::Instant::now();
    let mut pass = |name: &str| {
        if report {
            let now = std::time::Instant::now();
            eprintln!("{:<10} {:>9.3} ms", name, (now - last).as_secs_f64() * 1000.0);
            last = now;
        }
    };
    let system = Linux::find(&target())?;
    let scratch = Scratch::new()?;
    let object_file = scratch.0.join("program.o");
    let library = scratch.0.join("libparles.a");
    object(code, level, name, &object_file)?;
    pass("object");
    std::fs::write(&library, LIBRARY).map_err(|e| format!("{}: {}", library.display(), e))?;
    let linked = link(&system.arguments(&object_file, &library, out));
    pass("linker");
    linked
}
