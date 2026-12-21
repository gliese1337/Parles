//! Programs of the system, made without any other program: what `parlesc
//! -o` does, and what the word `native` does in a Parles program.
//!
//! The LLVM code of a program (`llvm.rs`) is not written out for `clang`.
//! LLVM makes the object file of it; LLVM's linker, LLD, links that file
//! with the library of compiled programs (`vm::rt`, which is this crate).
//! Both are here as bytes, which whoever can make programs carries: the
//! *load* (`carry`).  It is two files one after the other,
//!
//! * the library, `libparles.a`, cut down to what a compiled program can
//!   come to and made one object file of (`build.rs`), and
//! * LLVM and LLD as one shared library, whose functions are those of
//!   `native/shim.cpp`,
//!
//! behind three numbers of eight bytes: how long all of it is, and how long
//! each of the two.  `build.rs` makes it when the crate is built with the
//! feature `native`, and `parlesc` is then built with it inside.  The shared
//! library is loaded from memory when the first program is made; the
//! library of compiled programs is written to a directory of the compiler's
//! own, with the object file, for the linker to read, and the directory is
//! gone when the program is made.
//!
//! A program that uses the word `native` is a compiler too, so it is given
//! the load: the bytes are linked into it as they are, under the name
//! `parles_payload`, which the LLVM code of every program has for eight
//! bytes of nothing unless the linker is given something else.  The library
//! finds it there when the program starts (`rt::start`).  So a compiler
//! that is written in Parles and made a program this way makes programs,
//! itself among them, with nothing else on the machine.
//!
//! What has to be on the machine is what a program of the system is always
//! made with: its C library, and the files that begin and end a program
//! (`Scrt1.o`, `crti.o`, `crtn.o` of the C library; `crtbeginS.o`,
//! `crtendS.o`, `libgcc` of GCC).  `Linux::find` says where they are looked
//! for.
//!
//! The object file is the one that `clang -c` makes of the same code, to
//! the byte (`native/shim.cpp`), and the program is linked as `clang`
//! would have it linked, but that what the program does not use of the
//! library is left out of it, as is what a debugger would read.
//!
//! All of this is for Linux so far.  Elsewhere `make` says so.

use std::path::Path;
use std::sync::OnceLock;

static LOAD: OnceLock<&'static [u8]> = OnceLock::new();

/// What is said where there is no load: on the machine, in a program that
/// `clang` made, and by a compiler that was built without the feature.
const NOTHING: &str = "there is nothing here to make programs with: that takes a compiler built with LLVM in it \
                       (`cargo build --features native`), or a program that such a compiler made";

/// Says what there is to make programs with: the load, which is kept as it
/// is given.  The first that is given is the one.
pub fn carry(load: &'static [u8]) {
    let _ = LOAD.set(load);
}

/// Whether there is anything to make programs with.
pub fn carried() -> bool {
    LOAD.get().is_some()
}

/// Whether the LLVM code is of a program that makes programs, which is
/// given the load when it is linked.
pub fn makes_programs(code: &str) -> bool {
    code.contains("call void @parles_op_native(")
}

/// Makes the file `out` of the LLVM code `code`, which is called `name`:
/// the program, or with `linked` false the object file.  `level` is 0 to 3,
/// as the `-O` of clang.  With the environment variable PARLES_TIME, says
/// how long each part took, as the compiler does of its passes.
pub fn make(code: &str, level: u8, name: &str, out: &Path, linked: bool) -> Result<(), String> {
    let Some(load) = LOAD.get() else {
        return Err(NOTHING.to_string());
    };
    imp::make(load, code, level, name, out, linked)
}

/// Makes the shared library `out` of the archive `archive`, with the
/// linker that the compiler carries: so that the machine, which loads
/// shared libraries only, can call what is in an archive.  `search` are
/// directories to look in for the libraries that the archive uses.
pub fn shared(archive: &Path, out: &Path, search: &[String]) -> Result<(), String> {
    let Some(load) = LOAD.get() else {
        return Err(NOTHING.to_string());
    };
    imp::shared(load, archive, out, search)
}

/// The LLVM that programs are made with and the system that they are made
/// for (`18.1.8`, `x86_64-pc-linux-gnu`), if there is anything to make them
/// with.
pub fn version() -> Result<(String, String), String> {
    let Some(load) = LOAD.get() else {
        return Err(NOTHING.to_string());
    };
    imp::version(load)
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::path::Path;

    const ELSEWHERE: &str = "no programs are made on this system yet: Linux only";

    pub fn make(_: &[u8], _: &str, _: u8, _: &str, _: &Path, _: bool) -> Result<(), String> {
        Err(ELSEWHERE.to_string())
    }

    pub fn shared(_: &[u8], _: &Path, _: &Path, _: &[String]) -> Result<(), String> {
        Err(ELSEWHERE.to_string())
    }

    pub fn version(_: &[u8]) -> Result<(String, String), String> {
        Err(ELSEWHERE.to_string())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
    use std::io::Write;
    use std::os::unix::io::{AsRawFd, FromRawFd};
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    extern "C" {
        fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    const RTLD_NOW: c_int = 2;

    /// The functions of `native/shim.cpp`.
    struct Llvm {
        object: unsafe extern "C" fn(*const u8, usize, c_int, *const c_char, *const c_char, *mut *mut c_char) -> c_int,
        link: unsafe extern "C" fn(*const *const c_char, usize, *mut *mut c_char) -> c_int,
        target: unsafe extern "C" fn(*mut *mut c_char),
        version: unsafe extern "C" fn(*mut *mut c_char),
        free: unsafe extern "C" fn(*mut c_char),
    }

    static LLVM: OnceLock<Result<Llvm, String>> = OnceLock::new();

    /// The two files of the load: the library of compiled programs, and
    /// LLVM as a shared library.
    fn parts(load: &[u8]) -> Result<(&[u8], &[u8]), String> {
        let number = |at: usize| -> Option<usize> {
            let bytes = load.get(at..at + 8)?;
            usize::try_from(u64::from_le_bytes(bytes.try_into().ok()?)).ok()
        };
        let whole = || -> Option<(&[u8], &[u8])> {
            let (all, library, llvm) = (number(0)?, number(8)?, number(16)?);
            if all != load.len() || library.checked_add(llvm)?.checked_add(24)? != all {
                return None;
            }
            Some((&load[24..24 + library], &load[24 + library..]))
        };
        whole().ok_or_else(|| "what there is here to make programs with is not whole".to_string())
    }

    /// Loads LLVM: from memory, where the system has files that are only
    /// there (`memfd_create`), or else from a file that is written for it
    /// and taken away again.
    fn load_llvm(bytes: &[u8]) -> Result<Llvm, String> {
        let open = |path: &str| -> Result<*mut c_void, String> {
            let name = CString::new(path).map_err(|_| "a name with the character 0 in it".to_string())?;
            let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                let said = unsafe { dlerror() };
                let said =
                    if said.is_null() { String::new() } else { unsafe { CStr::from_ptr(said) }.to_string_lossy().into_owned() };
                // (the name of the file is of no use to anyone)
                let said = said.strip_prefix(path).map(|rest| rest.trim_start_matches(": ").to_string()).unwrap_or(said);
                Err(format!("LLVM cannot be loaded: {}", said))
            } else {
                Ok(handle)
            }
        };
        let fd = unsafe { memfd_create(c"parles-llvm".as_ptr(), 0) };
        let handle = if fd >= 0 {
            let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
            file.write_all(bytes).map_err(|e| format!("LLVM cannot be loaded: {}", e))?;
            // (the file is open for as long as the library is being read)
            open(&format!("/proc/self/fd/{}", file.as_raw_fd()))
        } else {
            Err(String::new())
        };
        let handle = match handle {
            Ok(handle) => handle,
            Err(_) => {
                let scratch = Scratch::new()?;
                let path = scratch.0.join("libparlesllvm.so");
                std::fs::write(&path, bytes).map_err(|e| format!("{}: {}", path.display(), e))?;
                open(&path.to_string_lossy())?
            }
        };
        let find = |name: &CStr| -> Result<*mut c_void, String> {
            let at = unsafe { dlsym(handle, name.as_ptr()) };
            if at.is_null() {
                Err(format!("LLVM cannot be loaded: it has no {}", name.to_string_lossy()))
            } else {
                Ok(at)
            }
        };
        unsafe {
            Ok(Llvm {
                object: std::mem::transmute::<*mut c_void, _>(find(c"parles_native_object")?),
                link: std::mem::transmute::<*mut c_void, _>(find(c"parles_native_link")?),
                target: std::mem::transmute::<*mut c_void, _>(find(c"parles_native_target")?),
                version: std::mem::transmute::<*mut c_void, _>(find(c"parles_native_version")?),
                free: std::mem::transmute::<*mut c_void, _>(find(c"parles_native_free")?),
            })
        }
    }

    fn llvm(load: &[u8]) -> Result<&'static Llvm, String> {
        let loaded = LLVM.get_or_init(|| load_llvm(parts(load)?.1));
        loaded.as_ref().map_err(|e| e.clone())
    }

    fn c_string(text: &str) -> Result<CString, String> {
        CString::new(text).map_err(|_| format!("{:?}: a name cannot have the character 0 in it", text))
    }

    impl Llvm {
        /// The text that the other side hands over, which is then let go
        /// of.
        unsafe fn taken(&self, text: *mut c_char) -> String {
            if text.is_null() {
                return String::new();
            }
            let owned = CStr::from_ptr(text).to_string_lossy().trim_end().to_string();
            (self.free)(text);
            owned
        }

        /// The system that programs are made for (`x86_64-pc-linux-gnu`).
        fn target(&self) -> String {
            let mut triple = std::ptr::null_mut();
            unsafe {
                (self.target)(&mut triple);
                self.taken(triple)
            }
        }

        fn version(&self) -> String {
            let mut version = std::ptr::null_mut();
            unsafe {
                (self.version)(&mut version);
                self.taken(version)
            }
        }

        /// Writes the object file `path` of the LLVM code `code`, which is
        /// called `name`.
        fn object(&self, code: &str, level: u8, name: &str, path: &Path) -> Result<(), String> {
            let (name, path) = (c_string(name)?, c_string(&path.to_string_lossy())?);
            let mut message = std::ptr::null_mut();
            let failed = unsafe {
                (self.object)(code.as_ptr(), code.len(), level as c_int, name.as_ptr(), path.as_ptr(), &mut message)
            };
            if failed == 0 {
                Ok(())
            } else {
                Err(unsafe { self.taken(message) })
            }
        }

        /// Runs the linker, as `ld.lld` with these arguments.
        fn link(&self, arguments: &[String]) -> Result<(), String> {
            let mut owned = vec![c_string("ld.lld")?];
            for argument in arguments {
                owned.push(c_string(argument)?);
            }
            let pointers: Vec<*const c_char> = owned.iter().map(|argument| argument.as_ptr()).collect();
            let mut message = std::ptr::null_mut();
            let failed = unsafe { (self.link)(pointers.as_ptr(), pointers.len(), &mut message) };
            // (what the linker printed, if it was asked to, or what it said)
            let said = unsafe { self.taken(message) };
            if failed == 0 {
                Ok(())
            } else {
                Err(said)
            }
        }
    }

    pub fn version(load: &[u8]) -> Result<(String, String), String> {
        let llvm = llvm(load)?;
        Ok((llvm.version(), llvm.target()))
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
        /// files and the library: what `clang` tells it, and to leave out what
        /// the program does not use (`--gc-sections`) and what is for a
        /// debugger (`--strip-debug`).
        ///
        /// `wanted` are the libraries that the program names (`; library`
        /// lines at the head of its code): they are looked for where
        /// `PARLES_LIBRARY_PATH` says, and then where the system's are.
        ///
        /// `link.fixed`: a program with no shared library in it at all, the
        /// C library's included, that can still be loaded anywhere
        /// (`-static -pie`): every library is then its archive, and the
        /// C library's and GCC's files for such a program are needed.
        fn arguments(&self, objects: &[PathBuf], library: &Path, out: &Path, link: &Link) -> Result<Vec<String>, String> {
            let text = |path: PathBuf| path.to_string_lossy().into_owned();
            let wanted = &link.libraries;
            let fixed = link.fixed;
            if fixed {
                if !["rcrt1.o", "libc.a"].iter().all(|file| self.libc.join(file).is_file()) {
                    return Err(format!(
                        "the C library's files for a program without shared libraries (rcrt1.o, libc.a) are not in {}: \
                         the package is libc6-dev, or glibc-static",
                        self.libc.display()
                    ));
                }
                if !self.gcc.join("libgcc_eh.a").is_file() {
                    return Err(format!(
                        "GCC's file for a program without shared libraries (libgcc_eh.a) is not in {}: the package is gcc",
                        self.gcc.display()
                    ));
                }
            }
            let mut arguments: Vec<String> = if fixed {
                vec!["-static", "-pie", "--no-dynamic-linker", "-z", "text"]
            } else {
                vec!["-pie", "-dynamic-linker", self.loader]
            }
            .into_iter()
            .chain(["-z", "relro", "--hash-style=gnu", "--eh-frame-hdr", "-m", self.emulation])
            .chain(["--gc-sections", "--strip-debug", "-o"])
            .map(|argument| argument.to_string())
            .collect();
            arguments.push(text(out.to_path_buf()));
            arguments.push(text(self.libc.join(if fixed { "rcrt1.o" } else { "Scrt1.o" })));
            arguments.push(text(self.libc.join("crti.o")));
            arguments.push(text(self.gcc.join("crtbeginS.o")));
            // where libraries are looked for: where the compiler was told
            // (`-L`), where the environment says, where the system's are
            for dir in &link.search {
                arguments.push(format!("-L{}", dir));
            }
            if let Ok(list) = std::env::var("PARLES_LIBRARY_PATH") {
                for dir in list.split(':').filter(|dir| !dir.is_empty()) {
                    arguments.push(format!("-L{}", dir));
                }
            }
            for dir in &self.libraries {
                arguments.push(format!("-L{}", dir.display()));
            }
            for object in objects {
                arguments.push(text(object.clone()));
            }
            arguments.push(text(library.to_path_buf()));
            // (after the code that uses them, and as one group, so that
            // the order they are named in does not matter; a library that
            // must be its archive is looked for as an archive only)
            arguments.push("--start-group".to_string());
            for line in wanted {
                match line.split_once(' ') {
                    Some(("static", name)) if !fixed => {
                        arguments.extend(["-Bstatic".to_string(), format!("-l{}", name), "-Bdynamic".to_string()])
                    }
                    Some(("static", name)) => arguments.push(format!("-l{}", name)),
                    Some(("file", path)) => arguments.push(path.to_string()),
                    _ => arguments.push(format!("-l{}", line)),
                }
            }
            arguments.push("--end-group".to_string());
            let libraries: &[&str] = if fixed {
                &["-lpthread", "-ldl", "-lm", "--start-group", "-lgcc", "-lgcc_eh", "-lc", "--end-group"]
            } else {
                &[
                    "-lpthread", "-ldl", "-lm", "-lgcc", "--as-needed", "-lgcc_s", "--no-as-needed", "-lc", "-lgcc",
                    "--as-needed", "-lgcc_s", "--no-as-needed",
                ]
            };
            arguments.extend(libraries.iter().map(|argument| argument.to_string()));
            arguments.push(text(self.gcc.join("crtendS.o")));
            arguments.push(text(self.libc.join("crtn.o")));
            Ok(arguments)
        }

        /// What the linker is told, to make a shared library of an archive:
        /// everything that is in the archive, with what it calls of its
        /// own bound to itself.
        fn shared(&self, archive: &Path, out: &Path, search: &[String]) -> Vec<String> {
            let mut arguments: Vec<String> =
                ["-shared", "-Bsymbolic", "--error-limit=2", "--hash-style=gnu", "--eh-frame-hdr", "-m", self.emulation, "-o"]
                    .iter()
                    .map(|argument| argument.to_string())
                    .collect();
            arguments.push(out.to_string_lossy().into_owned());
            arguments.push("--whole-archive".to_string());
            arguments.push(archive.to_string_lossy().into_owned());
            arguments.push("--no-whole-archive".to_string());
            for dir in search {
                arguments.push(format!("-L{}", dir));
            }
            for dir in &self.libraries {
                arguments.push(format!("-L{}", dir.display()));
            }
            // (the C library's two halves, if the archive uses them)
            arguments.extend(["--as-needed", "-lm", "-lc"].iter().map(|argument| argument.to_string()));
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

    /// The object file that is the load, for a program that makes
    /// programs: LLVM code that says to put the bytes of the file there,
    /// under the name that the library looks for.
    fn load_object(llvm: &Llvm, bytes: &Path, object: &Path) -> Result<(), String> {
        let path = bytes.to_string_lossy();
        if !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b)) {
            return Err(format!("{}: the directory for the files of the linker has a name that cannot be written down", path));
        }
        let lines = [
            ".section .rodata.parles_payload,\\22a\\22,@progbits".to_string(),
            ".globl parles_payload".to_string(),
            ".p2align 3".to_string(),
            ".type parles_payload,@object".to_string(),
            "parles_payload:".to_string(),
            format!(".incbin \\22{}\\22", path),
            ".size parles_payload, .-parles_payload".to_string(),
        ];
        let code: String = lines.iter().map(|line| format!("module asm \"{}\"\n", line)).collect();
        llvm.object(&code, 0, "load", object)
    }

    /// What the lines at the head of a program's code say of how it is
    /// linked (`llvm.rs` writes them): the libraries that it names, where
    /// libraries are looked for, and whether the program is to have no
    /// shared library in it.
    #[derive(Default)]
    pub struct Link {
        libraries: Vec<String>,
        search: Vec<String>,
        fixed: bool,
    }

    impl Link {
        pub fn of(code: &str) -> Link {
            let mut link = Link::default();
            for line in code.lines() {
                if let Some(library) = line.strip_prefix("; library ") {
                    link.libraries.push(library.to_string());
                } else if let Some(dir) = line.strip_prefix("; search ") {
                    link.search.push(dir.to_string());
                } else if line == "; link static" {
                    link.fixed = true;
                } else {
                    break;
                }
            }
            link
        }
    }

    /// Makes a shared library of an archive (`parlesc --shared-library`),
    /// which the machine can then load.
    pub fn shared(load: &[u8], archive: &Path, out: &Path, search: &[String]) -> Result<(), String> {
        let llvm = llvm(load)?;
        let system = Linux::find(&llvm.target())?;
        if !archive.is_file() {
            return Err(format!("there is no file {}", archive.display()));
        }
        llvm.link(&system.shared(archive, out, search))
    }

    pub fn make(load: &[u8], code: &str, level: u8, name: &str, out: &Path, linked: bool) -> Result<(), String> {
        let report = std::env::var_os("PARLES_TIME").is_some();
        let mut last = std::time::Instant::now();
        let mut pass = |name: &str| {
            if report {
                let now = std::time::Instant::now();
                eprintln!("{:<10} {:>9.3} ms", name, (now - last).as_secs_f64() * 1000.0);
                last = now;
            }
        };
        let llvm = llvm(load)?;
        pass("llvm");
        if !linked {
            let made = llvm.object(code, level, name, out);
            pass("object");
            return made;
        }
        let library_bytes = parts(load)?.0;
        let system = Linux::find(&llvm.target())?;
        let scratch = Scratch::new()?;
        let object_file = scratch.0.join("program.o");
        // (an object file, or the library as `cargo` built it: the linker
        // can tell)
        let library = scratch.0.join("library");
        llvm.object(code, level, name, &object_file)?;
        pass("object");
        std::fs::write(&library, library_bytes).map_err(|e| format!("{}: {}", library.display(), e))?;
        let mut objects = vec![object_file];
        if super::makes_programs(code) {
            // a compiler: what it makes programs with goes with it
            let bytes = scratch.0.join("load");
            std::fs::write(&bytes, load).map_err(|e| format!("{}: {}", bytes.display(), e))?;
            let object = scratch.0.join("load.o");
            load_object(llvm, &bytes, &object)?;
            objects.push(object);
            pass("load");
        }
        let link = Link::of(code);
        if link.fixed && super::makes_programs(code) {
            return Err("a program that makes programs (the word native) cannot be made without shared libraries: it loads \
                        what it makes them with when it runs"
                .to_string());
        }
        let linked = llvm.link(&system.arguments(&objects, &library, out, &link)?);
        pass("linker");
        linked
    }
}
