//! Foreign words: C functions called from a program (`src/foreign.rs`,
//! `src/vm/ffi.rs`, and `foreign` in `src/llvm.rs`).
//!
//! `tests/ffi/ffitest.c` is a small C library with a function of every type
//! that a foreign word can have; `tests/ffi/ffi.par` calls each with what
//! the edges of the types are, and `tests/ffi/ffimain.c` makes the same
//! calls from C.  The test builds the library with the C compiler of the
//! machine (`cc`, or what the environment variable `CC` names) and wants
//! the program to print what the C program prints: on the machine, and,
//! where there is a clang of LLVM 18 or later (see `tests/llvm.rs`), as a
//! binary linked with the shared library, with its archive, and with no
//! shared library at all.  Without a C compiler, and on a system where the
//! machine cannot call C, the tests that need one say so and do nothing.

use parles::llvm::llvm;
use parles::parser::Mode;
use parles::vm::{load_program, run_main, Program, Stop};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("parles-ffi-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ran(command: &mut Command) -> (Option<i32>, String, String) {
    let out = command.stdin(Stdio::null()).output().expect("the command runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The C compiler, if the machine can call C here and there is one.
fn cc() -> Option<String> {
    if !cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        eprintln!("the machine does not call C functions on this system: nothing is tested");
        return None;
    }
    let name = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    match Command::new(&name).arg("--version").output() {
        Ok(out) if out.status.success() => Some(name),
        _ => {
            eprintln!("there is no C compiler ({}): nothing is tested", name);
            None
        }
    }
}

/// The clang to use, if there is one of LLVM 18 or later, and the library
/// that the crate builds.
fn clang() -> Option<(String, PathBuf)> {
    let name = std::env::var("PARLES_CLANG").unwrap_or_else(|_| "clang".to_string());
    let out = Command::new(&name).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let major: u32 = text.split("version ").nth(1)?.split('.').next()?.trim().parse().ok()?;
    let library = Path::new(env!("CARGO_BIN_EXE_parlesc")).parent()?.join("libparles.a");
    (major >= 18 && library.exists()).then_some((name, library))
}

fn must(command: &mut Command) {
    let (status, _, errors) = ran(command);
    assert_eq!(status, Some(0), "{:?}: {}", command, errors);
}

#[test]
fn foreign_words_do_what_c_does() {
    let Some(cc) = cc() else { return };
    let dir = scratch("calls");
    let source = here().join("tests/ffi");
    let lib = dir.join("libffitest.so");
    let archive = dir.join("libffitest.a");
    must(Command::new(&cc).args(["-O2", "-fPIC", "-shared"]).arg(source.join("ffitest.c")).arg("-o").arg(&lib));
    must(Command::new(&cc).args(["-O0", "-fPIC", "-c"]).arg(source.join("ffitest.c")).arg("-o").arg(dir.join("t.o")));
    must(Command::new("ar").arg("rcs").arg(&archive).arg(dir.join("t.o")));
    must(Command::new(&cc).arg(source.join("ffimain.c")).arg(&archive).arg("-o").arg(dir.join("cmain")));
    let (status, wanted, _) = ran(&mut Command::new(dir.join("cmain")));
    assert_eq!(status, Some(3));
    assert!(wanted.lines().count() > 20, "{}", wanted);

    // on the machine
    let program = dir.join("ffi.code");
    let (status, code, errors) = ran(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg(source.join("ffi.par")));
    assert_eq!(status, Some(0), "{}", errors);
    std::fs::write(&program, &code).unwrap();
    let (status, printed, errors) =
        ran(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&program).env("PARLES_LIBRARY_PATH", &dir));
    assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "on the machine");
    // (and it says so if the library is not there)
    let (status, _, errors) =
        ran(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&program).env_remove("PARLES_LIBRARY_PATH"));
    assert_eq!(status, Some(1));
    assert!(errors.starts_with("VM: the library ffitest was not found"), "{}", errors);

    // as programs of the system
    let Some((clang, library)) = clang() else {
        eprintln!("no clang of LLVM 18 or later: the compiled programs are not tested");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let ll = dir.join("ffi.ll");
    let (status, code, errors) =
        ran(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg("--llvm").arg(source.join("ffi.par")));
    assert_eq!(status, Some(0), "{}", errors);
    assert!(code.starts_with("; library ffitest\n"), "the code says what the program is linked with");
    std::fs::write(&ll, &code).unwrap();
    let system = ["-lpthread", "-ldl", "-lm"];
    for level in ["-O0", "-O2"] {
        // with the shared library
        let shared = dir.join("shared");
        must(Command::new(&clang)
            .args([level, "-Wno-override-module"])
            .arg(&ll)
            .arg(&library)
            .arg("-o")
            .arg(&shared)
            .arg("-L")
            .arg(&dir)
            .arg("-lffitest")
            .args(system));
        let (status, printed, errors) = ran(Command::new(&shared).env("LD_LIBRARY_PATH", &dir));
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "shared, {}", level);
        // with its archive
        let fixed = dir.join("archive");
        must(Command::new(&clang)
            .args([level, "-Wno-override-module"])
            .arg(&ll)
            .arg(&library)
            .arg(&archive)
            .arg("-o")
            .arg(&fixed)
            .args(system));
        let (status, printed, errors) = ran(&mut Command::new(&fixed));
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "archive, {}", level);
    }
    // with no shared library at all, where the C library has an archive
    let whole = dir.join("static");
    let (status, _, _) = ran(Command::new(&clang)
        .args(["-O1", "-static", "-Wno-override-module"])
        .arg(&ll)
        .arg(&library)
        .arg(&archive)
        .arg("-o")
        .arg(&whole)
        .args(system));
    if status == Some(0) {
        let (status, printed, errors) = ran(&mut Command::new(&whole));
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "static");
    } else {
        eprintln!("no program without shared libraries can be made here: that is not tested");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a program does on the machine: what it prints, what is said, its
/// status.
fn on_machine(src: &str) -> (Option<i32>, String, String) {
    let dir = scratch("one");
    let code = parles::compile(src).expect("the program compiles").serialize();
    let program = dir.join("p.code");
    std::fs::write(&program, code).unwrap();
    let out = ran(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&program).env_remove("PARLES_LIBRARY_PATH"));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[test]
fn the_c_library_is_there_without_asking() {
    if cc().is_none() {
        return;
    }
    let src = r#"
        #foreign pow : (A f64 f64 -> A f64);
        #foreign strlen : (A str -> A u64);
        #foreign getenv : (A str -> A str);
        #foreign puts : (A str -> A i32);
        #foreign printf : (A f64 i32 ... str -> A i32);
        #foreign c-open "open" : (A i32 str -> A i32);
        \main [argv argc ->
            print "%g %d %s" (pow 2.0 10.0) (strlen "héllo") getenv "PARLES_FFI_TEST";
            drop puts "C in between";
            \n printf "%%d and %%.3f\n" 42 2.5;
            print "%d" n;
            \fd c-open "/no/such/file" 0;
            print "%d %d" fd errno;
            0]"#;
    let dir = scratch("libc");
    let program = dir.join("p.code");
    std::fs::write(&program, parles::compile(src).unwrap().serialize()).unwrap();
    let (status, printed, errors) =
        ran(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&program).env("PARLES_FFI_TEST", "set"));
    let wanted = "1024 6 set\nC in between\n42 and 2.500\n13\n-1 2\n";
    assert_eq!((status, printed.as_str(), errors.as_str()), (Some(0), wanted, ""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_stops_a_call() {
    if cc().is_none() {
        return;
    }
    for (src, said) in [
        (r#"#foreign nosuch_fn : (A -> A i32); \main [argv argc -> i64 nosuch_fn]"#, "VM: the C function nosuch_fn is not in the program's libraries\n"),
        (
            r#"#library "nosuchlib"; #foreign abs : (A i32 -> A i32); \main [argv argc -> i64 abs -3]"#,
            "VM: the library nosuchlib was not found: there is no libnosuchlib.so and no libnosuchlib.so.* where libraries are looked for (PARLES_LIBRARY_PATH adds a directory)\n",
        ),
        (
            r#"#library "x.a"; #foreign abs : (A i32 -> A i32); \main [argv argc -> i64 abs -3]"#,
            "VM: the library x.a is an archive, which the machine cannot call into: it needs a shared library (.so)\n",
        ),
        (r#"#foreign getenv : (A str -> A str); \main [argv argc -> length getenv "PARLES_NO_SUCH_VARIABLE"]"#, "VM: a C function gave no string: a null pointer\n"),
        (r#"#foreign strlen : (A str -> A u64); \main [argv argc -> i64 strlen "a%cb" 0]"#, "VM: a string with a 0 character in it cannot be given to a C function\n"),
        (
            r#"#foreign f "abs" : (A i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 i64 -> A i32); \main [argv argc -> i64 f 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23]"#,
            "VM: the machine gives a C function 6 integers and 8 numbers with a fraction in registers and 16 arguments more: abs takes more\n",
        ),
    ] {
        let (status, printed, errors) = on_machine(src);
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(1), "", said), "{}", src);
    }
    // a library that is asked for as an archive: the machine takes the shared one, and says so
    let (status, _, errors) =
        on_machine(r#"#library static "m"; #foreign cbrt : (A f64 -> A f64); \main [argv argc -> i64 cbrt 27.0]"#);
    assert_eq!(status, Some(3));
    assert_eq!(errors, "parlesvm: the library m is asked for as an archive; the machine uses the shared library\n");
}

/// What stops a function of the program that C calls, and how many there
/// can be: on the machine, and compiled where there is a clang.
#[test]
fn functions_that_c_calls() {
    let Some(cc) = cc() else { return };
    let dir = scratch("called");
    let source = here().join("tests/ffi");
    must(Command::new(&cc).args(["-O2", "-fPIC", "-shared"]).arg(source.join("ffitest.c")).arg("-o").arg(dir.join("libffitest.so")));
    let head = "#library \"ffitest\";
        #foreign t_apply : (A i32 i32 (A i32 i32 -> A i32) -> A i32);
        #foreign t_hold : (A kept (A i32 i32 -> A i32) -> A);
        #foreign lend \"t_hold\" : (A (A i32 i32 -> A i32) -> A);
        #foreign t_held : (A i32 i32 -> A i32);
        #foreign puts : (A str -> A i32);\n";
    let late = "a C function called a function of the program that it was given for one call only, after that call (the type of the foreign word says kept before a function that C keeps)";
    let cases: Vec<(&str, &str, String, i32)> = vec![
        // the program is stopped inside a function that C called
        (r#"\main [argv argc -> print "before"; \r t_apply [a b -> fail "the function says no"] 1 2; print "after"; 0]"#, "before\n", "the function says no".to_string(), 1),
        (r#"\main [argv argc -> \r t_apply [a b -> / a - b b] 1 2; print "after"; 0]"#, "", "* division by zero".to_string(), 1),
        // C calls a function that it was given for one call, after the call
        (r#"\main [argv argc -> lend [a b -> + a b]; print "%d" t_held 1 2; 0]"#, "", format!("* {}", late), 1),
        // a function that C keeps; the same one kept twice; a hundred thousand of them
        (r#"\add [a b -> + a b]; \main [argv argc -> t_hold [add]; t_hold [add]; print "%d" t_held 1 2; 0]"#, "3\n", String::new(), 0),
        (r#"\keep [i n -> if < i n [t_hold [a b -> + i + a b]; keep (+ i 1) n] []]; \main [argv argc -> keep 0 100000; print "%d" t_held 1 2; 0]"#, "100002\n", String::new(), 0),
        // three hundred thousand given for one call each
        (r#"\go [i n acc -> if < i n [go (+ i 1) n + acc i64 t_apply [a b -> + (i32 i) + a b] 1 2] [acc]]; \main [argv argc -> print "%d" go 0 300000 0; 0]"#, "90001500000\n", String::new(), 0),
        // a function that C calls calls C, which calls a function
        (r#"\main [argv argc -> \r t_apply [a b -> drop puts "inside"; drop t_apply [c d -> * c d] a b; + a b] 3 4; print "%d" r; 0]"#, "inside\n14\n", String::new(), 0),
    ];
    let clang = clang();
    for (n, (src, printed, said, status)) in cases.iter().enumerate() {
        let text = format!("{}{}", head, src);
        let program = dir.join(format!("p{}.code", n));
        std::fs::write(&program, parles::compile(&text).expect("the program compiles").serialize()).unwrap();
        let (code, out, errors) = ran(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&program).env("PARLES_LIBRARY_PATH", &dir));
        // (what the machine itself says begins with `VM:`, and what a compiled program says with `Run-time error:`)
        let wanted = |own: &str| match said.strip_prefix("* ") {
            Some(message) => format!("{}: {}\n", own, message),
            None if said.is_empty() => String::new(),
            None => format!("{}\n", said),
        };
        assert_eq!((code, out.as_str(), errors), (Some(*status), *printed, wanted("VM")), "on the machine: {}", src);
        if let Some((clang, library)) = &clang {
            let compiled = parles::compile(&text).unwrap();
            let ll = dir.join("p.ll");
            std::fs::write(&ll, llvm(&compiled, false).unwrap()).unwrap();
            let made = dir.join("p");
            must(Command::new(clang)
                .args(["-O1", "-Wno-override-module"])
                .arg(&ll)
                .arg(library)
                .arg(dir.join("libffitest.so"))
                .arg("-o")
                .arg(&made)
                .args(["-lpthread", "-ldl", "-lm"]));
            let (code, out, errors) = ran(Command::new(&made).env("LD_LIBRARY_PATH", &dir));
            assert_eq!((code, out.as_str(), errors), (Some(*status), *printed, wanted("Run-time error")), "compiled: {}", src);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The compiler in Parles, compiled by the one in Rust.
fn compiler() -> Program {
    let source = std::fs::read_to_string(here().join("../selfhost/parlesc.par")).unwrap();
    let text = parles::compile(&source).expect("the compiler in Parles compiles").serialize();
    load_program(&text).expect("the compiled compiler loads")
}

fn selfhosted(compiler: &Program, src: &str, llvm: bool) -> Result<String, String> {
    let mut out = Vec::new();
    let mut args = vec!["parlesc.code".to_string(), "-".to_string()];
    if llvm {
        args.push("--llvm".to_string());
    }
    match run_main(compiler, &args, &mut src.as_bytes(), &mut out) {
        Ok(_) => Ok(String::from_utf8(out).expect("the output is text")),
        Err(Stop::Failed(message)) => Err(message),
        Err(Stop::Fault(message)) => Err(format!("VM: {}", message)),
    }
}

fn rust(src: &str, as_llvm: bool) -> Result<String, String> {
    let compiled = parles::compile_file(src, Mode::Program, "", &mut |_| Err("no files".to_string()))
        .map_err(|e| e.to_string())?;
    if as_llvm {
        llvm(&compiled, false).map_err(|e| e.to_string())
    } else {
        Ok(format!("{}\n", compiled.serialize()))
    }
}

const CALLED: &str = "Syntax error: #foreign f: a function that C calls is written as a function type on one stack, of numbers, pointers, bool and (taken only) str, with at most one result: (A i32 i32 -> A i32)";
const FITS: &str = "(the types are i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool str, and pointers)";

/// What is said of a program that is refused, and programs that are not.
fn cases() -> Vec<(&'static str, Option<String>)> {
    let no = |message: &str| Some(message.to_string());
    vec![
        ("#foreign", no("Syntax error: #foreign: expected the name of a word, saw 'EOF'")),
        ("#foreign 5 : (A -> A)", no("Syntax error: #foreign: expected the name of a word, saw '5'")),
        ("#foreign #x : (A -> A)", no("Syntax error: #foreign: expected the name of a word, saw '#x'")),
        ("#foreign f (A -> A)", no("Syntax error: #foreign f: expected ':' and the type of the word in brackets, saw '('")),
        ("#foreign f : i32", no("Syntax error: #foreign f: expected ':' and the type of the word in brackets, saw 'i32'")),
        ("#foreign f \"g\"", no("Syntax error: #foreign f: expected ':' and the type of the word in brackets, saw 'EOF'")),
        ("#foreign f : (A i32 -> A", no("Syntax error: #foreign f: the type of the word is not closed")),
        ("#foreign f : (i32 -> i32)", no("Syntax error: #foreign f: the type of a foreign word is a function type on one stack, as (A i32 -> A i32)")),
        ("#foreign f : (A i32)", no("Syntax error: #foreign f: the type of a foreign word is a function type on one stack, as (A i32 -> A i32)")),
        ("#foreign f : (A -> A -> A)", no("Syntax error: #foreign f: the type of a foreign word is a function type on one stack, as (A i32 -> A i32)")),
        ("#foreign f : (A i32 -> B i32)", no("Syntax error: #foreign f: a foreign word leaves the stack that it takes from, and at most one result on it")),
        ("#foreign f : (A -> A i32 i32)", no("Syntax error: #foreign f: a foreign word leaves the stack that it takes from, and at most one result on it")),
        ("#foreign f : (A num -> A)", Some(format!("Syntax error: #foreign f: C has no type num {}", FITS))),
        ("#foreign f : (A -> A 'a)", Some(format!("Syntax error: #foreign f: C has no type 'a {}", FITS))),
        ("#foreign f : (A (vec u8) -> A)", no("Syntax error: #foreign f: a type in brackets is a pointer, as (ptr u8), or a function that C calls, as (A i32 -> A i32), which a foreign word takes and does not give")),
        ("#foreign f : (A [u8] -> A)", no("Syntax error: #foreign f: a type in brackets is a pointer, as (ptr u8), or a function that C calls, as (A i32 -> A i32), which a foreign word takes and does not give")),
        ("#foreign f : (A ptr -> A)", Some(format!("Syntax error: #foreign f: C has no type ptr {}", FITS))),
        ("#foreign f : (A (ptr) -> A); \\main [argv argc -> 0]", no("Type error: The type ptr takes 1 argument, and is given 0")),
        ("#foreign f : (A (ptr u8) -> A); \\main [argv argc -> f (null : (ptr i32)); 0]", no("Type error: Cannot unify i32 with u8")),
        ("#foreign f : (A -> A (ptr u8) (ptr u8))", no("Syntax error: #foreign f: a foreign word leaves the stack that it takes from, and at most one result on it")),
        ("#foreign f : (A ... i32 ... -> A)", no("Syntax error: #foreign f: ... is written once, among what the word takes")),
        ("#foreign f : (A . i32 -> A)", no("Syntax error: #foreign f: ... is written once, among what the word takes")),
        ("#foreign f : (A i32 -> A .)", no("Syntax error: #foreign f: ... is written once, among what the word takes")),
        ("#foreign f : (A str f32 ... i32 -> A)", no("Syntax error: #foreign f: where C names no parameter it takes no f32 (the types there are i32 i64 u32 u64 f64 str, and pointers)")),
        ("#foreign f \"a-b\" : (A -> A)", no("Syntax error: #foreign f: a-b is not the name of a C function")),
        ("#foreign f \"9a\" : (A -> A)", no("Syntax error: #foreign f: 9a is not the name of a C function")),
        ("#library 5", no("Syntax error: #library: expected the name of a library in quotes, saw '5'")),
        ("#library static", no("Syntax error: #library: expected the name of a library in quotes, saw 'EOF'")),
        ("#library \"a b\"", no("Syntax error: #library: \"a b\" is not the name of a library")),
        ("\\main [argv argc -> #foreign]", no("Syntax error: #foreign: expected the name of a word, saw ']'")),
        ("\\foreign [#library]", no("Syntax error: #library: expected the name of a library in quotes, saw ']'")),
        // a C function cannot be called before main is
        (
            "#foreign abs : (A i32 -> A i32); \\x abs -3; \\main [argv argc -> i64 x]",
            no("Initialisation error: only main, and what it calls, can call C functions"),
        ),
        // the type of a foreign word is the type of a word
        ("#foreign abs : (A i32 -> A i32); \\main [argv argc -> i64 abs \"a\"]", no("Type error: Cannot unify str with i32")),
        (
            "#foreign abs : (A i32 -> A i32); \\main [argv argc -> i64 abs 3000000000]",
            no("Type error: The number 3000000000 is not an i32: -2147483648 to 2147483647"),
        ),
        ("#mod m { #foreign hidden \"labs\" : (A i64 -> A i64); }; \\main [argv argc -> m::hidden -4]", no("Type error: Unbound word: m::hidden")),
        // what compiles: the libraries, each once and in order; words in modules; one name for two words
        ("#library static \"z\"; #library \"q/libq.a\"; #library \"m\"; #library \"m\"; \\main [argv argc -> 0]", None),
        ("#mod m { #export #foreign abs : (A i32 -> A i32); #foreign hidden \"labs\" : (A i64 -> A i64); #export \\twice [x -> hidden hidden x]; }; \\main [argv argc -> + (i64 m::abs -3) m::twice -4]", None),
        ("#foreign labs : (A i64 -> A i64); \\labs [s -> \"<%s>\" s]; \\main [argv argc -> print labs \"x\"; labs -4]", None),
        ("#foreign printf : (A ... str -> A i32); #foreign printf : (A i64 ... str -> A i32); #foreign printf : (A f64 str ... str -> A i32); \\main [argv argc -> drop printf \"a\\n\"; drop printf \"%%ld\\n\" 5; drop printf \"%%s %%g\\n\" \"x\" 2.5; 0]", None),
        ("#foreign f : (A bool i8 u8 i16 u16 i32 u32 i64 u64 f32 f64 str -> A bool); #foreign g \"f\" : (A -> A str); #foreign h : (A -> A); \\main [argv argc -> h; print g; if f \"s\" 2.5 1.5 8 7 6 5 4 3 2 1 #t [1] [0]]", None),
        ("\\e errno; \\main [argv argc -> i64 e]", None),
        // functions of the program that C calls
        ("#foreign f : (A -> A (A i32 -> A))", no("Syntax error: #foreign f: a type in brackets is a pointer, as (ptr u8), or a function that C calls, as (A i32 -> A i32), which a foreign word takes and does not give")),
        ("#foreign f : (A kept i32 -> A)", no("Syntax error: #foreign f: kept is written before a function that C keeps, as kept (A i32 -> A)")),
        ("#foreign f : (A kept -> A)", no("Syntax error: #foreign f: kept is written before a function that C keeps, as kept (A i32 -> A)")),
        ("#foreign f : (A (A i32 -> A i32 i32) -> A)", no(CALLED)),
        ("#foreign f : (A (A i32 -> B i32) -> A)", no(CALLED)),
        ("#foreign f : (A (A (A -> A) -> A) -> A)", no(CALLED)),
        ("#foreign f : (A (A -> A str) -> A)", no(CALLED)),
        ("#foreign f : (A (A ... i32 -> A) -> A)", no(CALLED)),
        ("#foreign f : (A kept (i32 -> i32) -> A)", no(CALLED)),
        ("#foreign f : (A (A i32 -> A i32) -> A); \\main [argv argc -> f [x : str -> 1]; 0]", no("Type error: Cannot unify i32 with str")),
        ("#foreign f : (A (A i32 -> A i32) -> A); \\main [argv argc -> f [x y -> x]; 0]", no("Type error: Stack depth mismatch: R 'a would have to contain itself")),
        ("#foreign f : (A (A i32 -> A i32) -> A); \\main [argv argc -> f 5; 0]", no("Type error: Cannot unify i64 with (R i32 -> R i32)")),
        ("#foreign f : (A (A i32 -> A i32) -> A i32); \\x f [+ 1]; \\main [argv argc -> 0]", no("Initialisation error: only main, and what it calls, can call C functions")),
        ("#foreign sort \"qsort\" : (A (A (ptr i32) (ptr i32) -> A i32) u64 u64 (ptr i32) -> A); #foreign signal : (A kept (A i32 -> A) i32 -> A (ptr u8)); #foreign v : (A kept (A (ptr u8) bool str f32 -> A f64) (A -> A) ... i32 -> A); \\cmp [a b -> - a.load b.load]; \\main [argv argc -> \\xs (alloc 2) : (ptr i32); sort xs 2 4 [cmp]; \\k 3; sort xs 2 4 [a b -> * k cmp a b]; drop signal 10 [n -> xs.store n]; v 1 [] [x s b p -> f64 x]; 0]", None),
        // structs of C's
        ("#foreign #struct", no("Syntax error: #foreign #struct: expected the name of the struct, saw 'EOF'")),
        ("#foreign #struct 5 {}", no("Syntax error: #foreign #struct: expected the name of the struct, saw '5'")),
        ("#foreign #struct s [x : i32]", no("Syntax error: #foreign #struct s: expected '{' and the fields, saw '['")),
        ("#foreign #struct s {x i32}", no("Syntax error: #foreign #struct s: expected a field, as name : type, saw 'i32'")),
        ("#foreign #struct s {x : i32", no("Syntax error: #foreign #struct s: expected a field, as name : type, saw 'EOF'")),
        ("#foreign #struct s {x : [i32]}", no("Syntax error: #foreign #struct s: expected a field, as name : type, saw '['")),
        ("#foreign #struct s {x : (ptr u8}", no("Syntax error: #foreign #struct s: expected a field, as name : type, saw '}'")),
        ("#foreign #struct s {x : i32 x : u8}", no("Syntax error: #foreign #struct s: the field x is there twice")),
        ("#foreign #struct s {x : (array u8 -1)}", no("Syntax error: #foreign #struct s: an array is written with the type of its items and how many there are, as (array u8 16)")),
        ("#foreign #struct s {x : (array (array u8 2) 4)}", no("Syntax error: #foreign #struct s: an array is written with the type of its items and how many there are, as (array u8 16)")),
        ("#foreign #struct s {x : (array u8 n)}", no("Syntax error: #foreign #struct s: an array is written with the type of its items and how many there are, as (array u8 16)")),
        ("#foreign #struct s {x : str}; \\main [argv argc -> 0]", no("Type error: Field 1 of the foreign struct s is not a number, a pointer, a foreign struct or an array of those")),
        ("#foreign #struct s {a : u8 x : (array str 4)}; \\main [argv argc -> 0]", no("Type error: Field 2 of the foreign struct s is not a number, a pointer, a foreign struct or an array of those")),
        ("#foreign #struct s {a : u8 x : nosuch}; \\main [argv argc -> 0]", no("Type error: Field 2 of the foreign struct s is not a number, a pointer, a foreign struct or an array of those")),
        ("#foreign #struct s {a : u8 x : s}; \\main [argv argc -> 0]", no("Type error: The foreign struct s has itself inside it: only a pointer to it can be, (ptr s)")),
        ("#foreign #struct s {x : t}; #foreign #struct t {y : (array s 2)}; \\main [argv argc -> 0]", no("Type error: The foreign struct s has itself inside it: only a pointer to it can be, (ptr s)")),
        ("#foreign #struct s {x : (ptr nosuch)}; \\main [argv argc -> 0]", no("Type error: Unknown type: nosuch")),
        ("#foreign #struct s {}; #foreign #struct s {}; \\main [argv argc -> 0]", no("Type error: Type declared twice: s")),
        ("#foreign #struct s {x : i32}; \\main [argv argc -> \\p (alloc 1) : (ptr s); \\q load p; 0]", no("Type error: load: only a number or a pointer is read or written through a pointer")),
        ("#foreign #struct s {x : i32}; \\main [argv argc -> \\q s 5; 0]", no("Type error: Unbound word: s")),
        ("#foreign #struct s {x : i32}; \\main [argv argc -> x 5; 0]", no("Type error: Cannot unify i64 with (ptr s)")),
        ("#mod m { #foreign #struct hid {z : u8}; }; \\main [argv argc -> \\p (alloc 1) : (ptr m::hid); 0]", no("Type error: Unknown type: m::hid")),
        ("#foreign #struct s {x : i32}; #foreign #struct t {x : f64 y : (array s 3) z : u8}; \\main [argv argc -> \\p (alloc 2) : (ptr t); p.x.store 1.5; (p.y.offset 2).x.store 7; p.z.store 9; + (item-size p) + (i64 (p.y.offset 2).x.load) i64 - (address p.z) address p]", None),
        ("#foreign #struct a {v : i8 w : i64}; #foreign #struct b {v : f32}; \\x [v : str -> v]; \\main [argv argc -> \\p (alloc 1) : (ptr a); \\q (alloc 1) : (ptr b); p.v.store 3; q.v.store 1.5; p.w.store 4; + i64 p.v.load p.w.load]", None),
        ("#mod m { #export #foreign #struct s {x : i16 y : (array i16 3)}; #foreign #struct hid {z : u8}; }; #import m; \\main [argv argc -> \\p (alloc 1) : (ptr s); (p.y.offset 2).store 5; \\q (alloc 1) : (ptr m::s); q.m::x.store 2; + (item-size p) i64 (p.y.offset 2).load]", None),
        ("\\q (item-size null : (ptr s)); #foreign #struct s {x : i32 y : (array u8 9)}; #foreign #struct file {}; #foreign fclose : (A (ptr file) -> A i32); \\main [argv argc -> q]", None),
        // pointers, to anything and to pointers, and after the dots
        ("#foreign f : (A (ptr u8) -> A (ptr (ptr i32))); #foreign g : (A (ptr 'a) (ptr (A -> A)) ... i32 -> A (ptr 'a)); \\main [argv argc -> \\p f null; \\q g 1 null p; 0]", None),
        ("#foreign time : (A i64 -> A i64); \\unused [time 0]; \\main [argv argc -> 0]", None),
    ]
}

#[test]
fn what_is_said_of_a_foreign_word() {
    for (src, said) in cases() {
        match (rust(src, false), said) {
            (Err(message), Some(said)) => assert_eq!(message, said, "{}", src),
            (Ok(_), None) => {}
            (got, _) => panic!("{}: {:?}", src, got),
        }
    }
    // the lines of a program: the libraries, the functions that are still called
    let text = rust("#library static \"z\"; #library \"q/libq.a\"; #library \"m\"; #library \"m\"; \\main [argv argc -> 0]", false).unwrap();
    assert!(text.starts_with("1\nl d m\nl f q/libq.a\nl s z\n"), "{}", text);
    let text = rust("#foreign time : (A i64 -> A i64); #foreign pow : (A f64 f64 -> A f64); \\unused [time 0]; \\main [argv argc -> i64 pow 2.0 3.0]", false).unwrap();
    assert!(text.contains("\nf pow - f64 f64 f64\n") && !text.contains("time"), "{}", text);
}

/// What the compilers are told of how a program is linked is at the head of
/// the LLVM code, the same from both; and it is told for that code only.
#[test]
fn how_a_program_is_linked() {
    let compiler = compiler();
    let src = "#library \"z\"; #library \"m\"; #library static \"q\"; \\main [argv argc -> 0]";
    let dir = scratch("linked");
    let file = dir.join("p.par");
    std::fs::write(&file, src).unwrap();
    for (options, head) in [
        (vec![], "; library m\n; library z\n; library static q\n; A Parles"),
        (vec!["-static"], "; library m\n; library z\n; library static q\n; link static\n; A Parles"),
        (vec!["--static-library", "z", "-L", "some where"], "; library m\n; library static q\n; library static z\n; search some where\n; A Parles"),
        (
            vec!["-L", "one", "--static-library", "new", "-static", "-L", "two", "--static-library", "q"],
            "; library m\n; library z\n; library static new\n; library static q\n; search one\n; search two\n; link static\n; A Parles",
        ),
    ] {
        let (status, code, errors) =
            ran(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg("--llvm").args(&options).arg(&file));
        assert_eq!((status, errors.as_str()), (Some(0), ""), "{:?}", options);
        assert!(code.starts_with(head), "{:?}: {}", options, &code[..code.len().min(200)]);
        // the compiler in Parles: the options after the name of the program
        let mut out = Vec::new();
        let mut args = vec!["parlesc.code".to_string(), "-".to_string(), "--llvm".to_string()];
        args.extend(options.iter().map(|option| option.to_string()));
        assert!(matches!(run_main(&compiler, &args, &mut src.as_bytes(), &mut out), Ok(0)), "{:?}", options);
        assert_eq!(String::from_utf8(out).unwrap(), code, "{:?}", options);
    }
    // not for the program that the machine runs, and not without what the option is about
    for options in [vec!["-static"], vec!["-L", "x"], vec!["--static-library", "z"], vec!["--llvm", "-L"], vec!["--llvm", "--static-library", "a b"]] {
        let (status, printed, errors) = ran(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg(&file).args(&options));
        assert_eq!((status, printed.as_str()), (Some(2), ""), "{:?}", options);
        assert!(errors.starts_with("usage: parlesc "), "{:?}", options);
        let mut args = vec!["parlesc.code".to_string(), "-".to_string()];
        args.extend(options.iter().map(|option| option.to_string()));
        let said = run_main(&compiler, &args, &mut src.as_bytes(), &mut Vec::new());
        assert!(matches!(said, Err(Stop::Failed(message)) if message.starts_with("usage: parlesc ")), "{:?}", options);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_compiler_in_parles_writes_the_same() {
    let compiler = compiler();
    let whole = std::fs::read_to_string(here().join("tests/ffi/ffi.par")).unwrap();
    let mut sources: Vec<String> = cases().into_iter().map(|(src, _)| src.to_string()).collect();
    sources.push(whole);
    for src in &sources {
        for as_llvm in [false, true] {
            assert_eq!(selfhosted(&compiler, src, as_llvm), rust(src, as_llvm), "{} (LLVM code: {})", src, as_llvm);
        }
    }
}
