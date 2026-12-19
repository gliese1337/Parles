//! Programs as LLVM code (`parlesc --llvm`, `src/llvm.rs`).
//!
//! The code that the compiler written in Parles writes with `--llvm` is, to
//! the byte, what this compiler writes, for the test programs and
//! fragments and for programs about what the code is made of; and, in a
//! release build only, for the compiler in Parles itself.
//!
//! Where there is a `clang` to compile the code with (LLVM 18 or later;
//! the environment variable PARLES_CLANG names another one), every test
//! program and fragment is compiled, linked with the library that this
//! crate builds and run, and must print what its `.expected` file says, as
//! it does on the machine: but a program that the machine stops with `VM:`
//! is stopped with `Run-time error:`.  Without a `clang` that test passes
//! and says that it did nothing.  PARLES_LINK is what the linker is given
//! after the library, if the libraries that are named here are not the
//! ones the system wants.

use parles::llvm::llvm;
use parles::parser::Mode;
use parles::vm::{load_program, run_main, Program, Stop};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The compiler in Parles, compiled by the one in Rust.
fn compiler() -> Program {
    let source = std::fs::read_to_string(here().join("../selfhost/parlesc.par")).unwrap();
    let text = parles::compile(&source).expect("the compiler in Parles compiles").serialize();
    load_program(&text).expect("the compiled compiler loads")
}

/// What the compiler in Parles writes with `--llvm`, or its message.
fn selfhosted(compiler: &Program, src: &str, fragment: bool, path: &str) -> Result<String, String> {
    let mut out = Vec::new();
    let mut args = vec!["parlesc.code".to_string(), path.to_string(), "--llvm".to_string()];
    if fragment {
        // (the options are in any order)
        args.insert(2, "--fragment".to_string());
    }
    match run_main(compiler, &args, &mut src.as_bytes(), &mut out) {
        Ok(status) => {
            assert_eq!(status, 0, "the compiler in Parles ends with status 0");
            Ok(String::from_utf8(out).expect("the output is text"))
        }
        Err(Stop::Failed(message)) => Err(message),
        Err(Stop::Fault(message)) => Err(format!("VM: {}", message)),
    }
}

/// What this compiler writes with `--llvm`, or its message.
fn native(src: &str, fragment: bool, path: &str) -> Result<String, String> {
    let mode = if fragment { Mode::Fragment } else { Mode::Program };
    let mut read = |path: &str| std::fs::read_to_string(path).map_err(|e| e.to_string());
    let path = if path == "-" { "" } else { path };
    let compiled = parles::compile_file(src, mode, path, &mut read).map_err(|e| e.to_string())?;
    llvm(&compiled, fragment).map_err(|e| e.to_string())
}

/// The sources in the test directories, and whether each is a fragment.
fn sources() -> Vec<(PathBuf, bool)> {
    let mut sources = Vec::new();
    for (sub, fragment) in [("../tests", true), ("tests/fragments", true), ("tests/programs", false)] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(here().join(sub))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().map_or(false, |e| e == "par"))
            .collect();
        found.sort();
        sources.extend(found.into_iter().map(|path| (path, fragment)));
    }
    assert!(sources.len() >= 27);
    sources
}

/// Programs about what the code is made of.
const PROGRAMS: [&str; 26] = [
    "",
    r#"\main [argv argc -> print "%d" argc; 0]"#,
    // strings: the characters that are written as bytes
    r#"\main [argv argc -> print "a \"quoted\" \\ back\\slash\ttab\nline \0 nul"; print "λ→∀ é 你好 🎉 %d%%" 5; print ""; 0]"#,
    r#"\s "λ outside\n"; \t #["x\"y" "\\"]; \main [argv argc -> print s; print t.at 0; print t.at 1; 0]"#,
    // values made before main: every kind of line
    r#"#type (list 'a) {nil | cons 'a (list 'a)}; #type pt {x : i64 y : str}; \l cons 1 cons 2 nil; \p #struct pt {x : 1 y : "é\"q"}; \m #{"k" #[1 2] "j" #[]}; \c iter #[4 5]; \u #(1 "s"); \f [n -> [+ n]]; \g f 3; \main [argv argc -> print "%d %s %d" (g 1) p.y m.size; 0]"#,
    // a constructor whose name is not plain
    r#"#type t {λ i64 | a\b | c%d}; \v λ 1; \main [argv argc -> #match {λ [n -> n] | a\b [1] | c%d [2]} v]"#,
    // jumps: if, #match with one arm and with many, #else
    r#"#type t {a | b i64 | c | d str}; \f [#match {a [1] | b [n -> n] | #else [x -> 3]}]; \g [#match {d [s -> s] | #else [x -> "?"]}]; \main [argv argc -> print g d "s"; + f a + f b 5 f c]"#,
    r#"#type one {one i64}; \main [argv argc -> #match {one [n -> if < n 2 [0] [if = n 2 [1] [2]]]} one argc]"#,
    // calls that end a quotation and calls that do not
    r#"\count [n acc -> if = n 0 [acc] [count (- n 1) + acc 1]]; \sum [n -> if = n 0 [0] [+ n sum - n 1]]; \main [argv argc -> print "%d %d" (count 100000 0) sum 1000; 0]"#,
    r#"\even [n -> if = n 0 [#t] [odd - n 1]]; \odd [n -> if = n 0 [#f] [even - n 1]]; \main [argv argc -> if even 100001 [1] [0]]"#,
    // closures, captured variables at several depths
    r#"\mk [a -> [b -> [c -> + a + b c]]]; \main [argv argc -> \f mk 1; \g f 2; g 3]"#,
    r#"\twice [f : (A -> A) -> f f]; \main [argv argc -> \k 2; twice [* k] 5]"#,
    // every word of the machine that is a function of the library
    r#"\main [argv argc -> \m #{1 "a"}.put 2 "b"; \c iter m; \rest \v \k next c; \q \r /% 17 5; print "%s %d %d %d %d" v k q r (length "héllo"); print "abc".slice 1 2; print "%c" "abc".char-at 0; if and (m.has 1) or (done rest) not = 1 2 [size #(1 2)] [% 7 2]]"#,
    r#"\main [argv argc -> \src read; print "%d" length src; if > argc 5 [fail "many"] [0]]"#,
    r#"\main [argv argc -> length read-file argv.at 0]"#,
    // rejected: the message is the same and no code is written
    r#"\main [argv argc -> + 1 "a"]"#,
    // (what the type of numbers was called)
    r"\main [argv argc -> \x 1 : num; x]",
    // the integer types: arithmetic on a narrow one has its result looked
    // at, a number converted has itself looked at, and what is of no one
    // type yet is of the machine's
    r#"\double [x -> + x x]; \main [argv argc -> \a 200 : u8; \r \q /% a 7; print "%d %d %d" q r double a; i64 - a (u8 argc)]"#,
    r"\k 100 : i8; \m * k 2; \main [argv argc -> i64 m]",
    r"\main [argv argc -> + (1 : u8) 2 : i16]",
    r"\main [argv argc -> \x 256 : u8; \y -1 : u16; 0]",
    r"\double [x -> + x x]; \main [argv argc -> drop double (1 : u8); double argc]",
    // u64 and the numbers with a fraction: what is written, arithmetic that
    // is rounded to f32, conversions, formats, the bits of a number
    r#"\third / 1.0 3.0; \main [argv argc -> \x 0.1 : f32; print "%.9g %.17g %g %e" (+ x x) third (f64 argc) 1e300; i64 * 2.5 f64 argc]"#,
    r#"\big 18446744073709551615u64; \main [argv argc -> print "%d %x %d" big (f64-bits 1.5) u64 1e19; \n \ok str-f64 "2.5"; i64 n]"#,
    r"\main [argv argc -> + 1 1.5]",
    r"\main [argv argc -> \x 300u8; 1.5u8]",
];

/// Fragments, likewise.
const FRAGMENTS: [&str; 8] = [
    "",
    "+ 1 2",
    r#""%d-%s" 1 "two"; "plain \"q\" \\ λ""#,
    r"\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 10",
    r#"#type (list 'a) {nil | cons 'a (list 'a)}; \len [#match {nil [0] | cons [h t -> + 1 len t]}]; len cons "a" nil; cons 1 nil"#,
    r#"\v #[10 20 30]; \m #{"a" 1 "b" 2}; v.at 1; m.get "b"; m.has "c"; size v; iter m; #(1 "s")"#,
    r"[x -> x] [+ 1]",
    "[1",
];

#[test]
fn the_compiler_in_parles_writes_the_same_code() {
    let compiler = compiler();
    for src in PROGRAMS {
        let found = native(src, false, "-");
        assert_eq!(selfhosted(&compiler, src, false, "-"), found, "{}", src);
    }
    assert!(native(PROGRAMS[1], false, "-").unwrap().contains("define internal tailcc void @q0(ptr %penv) noimplicitfloat {"));
    for src in FRAGMENTS {
        let found = native(src, true, "-");
        assert_eq!(selfhosted(&compiler, src, true, "-"), found, "{}", src);
    }
    for (path, fragment) in sources() {
        let src = std::fs::read_to_string(&path).unwrap();
        let name = path.to_string_lossy();
        assert_eq!(
            selfhosted(&compiler, &src, fragment, &name),
            native(&src, fragment, &name),
            "{}",
            name
        );
    }
}

/// The compiler in Parles writes for itself, with `--llvm`, what this
/// compiler writes for it.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn compiles_itself_to_the_same_code() {
    let compiler = compiler();
    let path = here().join("../selfhost/parlesc.par");
    let src = std::fs::read_to_string(&path).unwrap();
    let found = native(&src, false, "-").expect("the compiler in Parles compiles");
    assert!(found.lines().count() > 100_000);
    assert_eq!(selfhosted(&compiler, &src, false, "-").as_deref(), Ok(found.as_str()));
}

// ------------------------------------------------------------------ the code

/// What the code says of small programs, line by line.
#[test]
fn the_code_of_a_quotation() {
    let code = native(r"\inc [+ 1]; inc 5", true, "-").unwrap();
    let wanted = [
        "%V = type { i64, i64, i64 }",
        "declare void @parles_op_add(ptr, ptr, ptr)",
        "  %r = alloca [2 x %V]",
        "  store [2 x %V] zeroinitializer, ptr %r",
        "  %env = call ptr @enter(ptr %penv, i64 0, ptr %r)",
        "  store %V { i64 1, i64 1, i64 0 }, ptr %k1",
        // the operations that the code does by itself are functions of the code
        "define internal void @add(ptr %d, ptr %x, ptr %y) noimplicitfloat {",
        "  call void @mov(ptr %d0, ptr %k1, ptr null)",
        "  %d1 = getelementptr %V, ptr %r, i64 1",
        "  call void @pop(ptr %d1, ptr null, ptr null)",
        // and the result of one that leaves the stack alone goes straight onto it
        "  %d2 = call ptr @slot()",
        "  call void @add(ptr %d2, ptr %x2, ptr %y2)",
        "  call void @pushed()",
        "@d0 = private constant { ptr, i64, ptr } { ptr @q0, i64 0, ptr null }",
        "define i32 @main(i32 %argc, ptr %argv) {",
    ];
    for line in wanted {
        assert!(code.lines().any(|l| l == line), "no line {:?} in\n{}", line, code);
    }
    // the form of the code, and then: a fragment is 0 and a program is 1
    assert!(code.contains("{ i64 3, i64 0, i64 "), "{}", code);
    let code = native(r"\main [argv argc -> 0]", false, "-").unwrap();
    assert!(code.contains("{ i64 3, i64 1, i64 "), "{}", code);
    // a variable is found by the code, and what the library does goes by
    // way of a place of the function's
    let code = native(r#"\main [argv argc -> \f [+ argc]; print "%d" f 1; 0]"#, false, "-").unwrap();
    for line in [
        "  %d1 = call ptr @var(ptr %env, i64 0, i64 0)",
        "  call void @pop(ptr %d1, ptr null, ptr null)",
        "  %x0 = call ptr @var(ptr %env, i64 0, i64 0)",
        "  call void @push(ptr %t)",
        "  call void @clear(ptr %t)",
    ] {
        assert!(code.lines().any(|l| l == line), "no line {:?} in\n{}", line, code);
    }
    // a call that ends a quotation leaves for what it calls
    let code = native(PROGRAMS[8], false, "-").unwrap();
    assert!(code.contains("  musttail call tailcc void %f"), "{}", code);
    assert!(code.contains("  call tailcc void %f"), "{}", code);
    // a string is its bytes, and what is not plain is written in hexadecimal
    let code = native(r#""a\"b\\c λ\n""#, true, "-").unwrap();
    assert!(
        code.contains(r#"{ %V zeroinitializer, i64 9, [9 x i8] c"a\22b\5Cc \CE\BB\0A" }"#),
        "{}",
        code
    );
    // the lines of the constructors, each linked to the one before
    let code = native("#type t {a | b i64}; b 1", true, "-").unwrap();
    assert!(code.contains(r#"@l0 = private constant { ptr, i64, [5 x i8] } { ptr null, i64 5, [5 x i8] c"d a 0" }"#));
    assert!(code.contains(r#"@l1 = private constant { ptr, i64, [7 x i8] } { ptr @l0, i64 7, [7 x i8] c"d b 1 -" }"#));
    assert!(code.contains("ptr @l1, ptr @parles_call, ptr @parles_payload }"));
    // what a program makes programs with, if the linker is given nothing else: nothing
    assert!(code.lines().any(|l| l == "@parles_payload = weak constant i64 0"));
}

/// A compiler that was built without LLVM in it (the feature `native`)
/// makes no program by itself, and says so; `tests/native.rs` is about one
/// that was built with it.
#[cfg(not(feature = "native"))]
#[test]
fn a_compiler_without_llvm_makes_no_program() {
    let dir = std::env::temp_dir().join(format!("parles-llvm-none-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("program");
    // (it says so before it reads anything)
    let source = dir.join("program.par");
    std::fs::write(&source, r"\main [argv argc -> 0]").unwrap();
    let mut parlesc = Command::new(env!("CARGO_BIN_EXE_parlesc"));
    let (status, printed, errors) = piped(parlesc.arg("-o").arg(&exe).arg(&source), b"");
    assert_eq!((status, printed.as_str()), (Some(1), ""));
    assert!(errors.starts_with("This parlesc cannot make programs by itself: it was built without LLVM"), "{}", errors);
    assert!(!exe.exists());
    // the options that are for `-o` are for nothing else
    for args in [&["-c"][..], &["-O1"][..], &["--llvm", "-o", "x"][..], &["-o"][..]] {
        let (status, printed, errors) = piped(Command::new(env!("CARGO_BIN_EXE_parlesc")).args(args), b"");
        assert_eq!((status, printed.as_str()), (Some(2), ""), "{:?}", args);
        assert!(errors.starts_with("usage: parlesc "), "{:?}: {}", args, errors);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// --------------------------------------------------------------- with clang

/// The clang to use, if there is one of LLVM 18 or later.
fn clang() -> Option<String> {
    let name = std::env::var("PARLES_CLANG").unwrap_or_else(|_| "clang".to_string());
    let out = Command::new(&name).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let version = text.split("version ").nth(1)?;
    let major: u32 = version.split('.').next()?.trim().parse().ok()?;
    if major >= 18 {
        Some(name)
    } else {
        eprintln!("{} is of LLVM {}: 18 or later is needed", name, major);
        None
    }
}

/// The library that the crate builds, which is beside the binaries.
fn library() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_BIN_EXE_parlesc")).parent()?;
    ["libparles.a", "parles.lib"].iter().map(|name| dir.join(name)).find(|path| path.exists())
}

/// What the linker is given after the library.
fn system_libraries() -> Vec<String> {
    if let Ok(given) = std::env::var("PARLES_LINK") {
        return given.split_whitespace().map(str::to_string).collect();
    }
    let names: &[&str] = if cfg!(windows) {
        &["-lkernel32", "-ladvapi32", "-lntdll", "-luserenv", "-lws2_32", "-ldbghelp", "-lbcrypt"]
    } else if cfg!(target_os = "macos") {
        &["-lSystem", "-lc", "-lm"]
    } else {
        &["-lpthread", "-ldl", "-lm"]
    };
    names.iter().map(|name| name.to_string()).collect()
}

fn piped(command: &mut Command, input: &[u8]) -> (Option<i32>, String, String) {
    use std::io::Write;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
    )
}

/// Compiles a source to a binary in `dir` and runs it as `tests/programs.rs`
/// runs the machine: what it prints, with its status if that is not 0.
fn compiled(clang: &str, library: &Path, dir: &Path, source: &Path, fragment: bool) -> String {
    let mut parlesc = Command::new(env!("CARGO_BIN_EXE_parlesc"));
    parlesc.arg("--llvm");
    let (status, code, errors) = if fragment {
        piped(parlesc.arg("--fragment"), &std::fs::read(source).unwrap())
    } else {
        piped(parlesc.arg(source), b"")
    };
    if status != Some(0) {
        return format!("{}\n", errors.trim());
    }
    let stem = source.file_stem().unwrap().to_string_lossy().into_owned();
    let kind = if fragment { "fragment" } else { "program" };
    let ll = dir.join(format!("{}-{}.ll", kind, stem));
    let exe = dir.join(format!("{}-{}{}", kind, stem, std::env::consts::EXE_SUFFIX));
    std::fs::write(&ll, code).unwrap();
    let made = Command::new(clang)
        .args(["-O1", "-Wno-override-module"])
        .arg(&ll)
        .arg(library)
        .arg("-o")
        .arg(&exe)
        .args(system_libraries())
        .output()
        .expect("clang runs");
    assert!(
        made.status.success(),
        "clang could not compile {}:\n{}",
        ll.display(),
        String::from_utf8_lossy(&made.stderr)
    );
    let input = source.with_extension("input");
    let given = std::fs::read_to_string(source.with_extension("args")).unwrap_or_default();
    let mut run = Command::new(&exe);
    if input.exists() || !given.is_empty() {
        if input.exists() {
            run.arg(&input);
        } else {
            run.arg("-");
        }
    }
    run.args(given.lines());
    let (status, printed, errors) = piped(&mut run, b"");
    let _ = std::fs::remove_file(&ll);
    let _ = std::fs::remove_file(&exe);
    match status {
        Some(0) => printed + &errors,
        Some(status) => format!("{}{}[exit status {}]\n", printed, errors, status),
        None => format!("{}{}[killed]\n", printed, errors),
    }
}

#[test]
fn compiled_programs_do_what_the_machine_does() {
    let (Some(clang), Some(library)) = (clang(), library()) else {
        eprintln!("no clang of LLVM 18 or later, or no library: nothing was compiled");
        return;
    };
    let dir = std::env::temp_dir().join(format!("parles-llvm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failed = Vec::new();
    let sources = sources();
    for (source, fragment) in &sources {
        let output = compiled(&clang, &library, &dir, source, *fragment);
        let expected = std::fs::read_to_string(source.with_extension("expected")).unwrap();
        // (the machine's complaints begin otherwise)
        let expected = expected.replace("\r\n", "\n").replace("VM: ", "Run-time error: ");
        if expected != output {
            failed.push(format!("{}\n--- expected\n{}--- got\n{}", source.display(), expected, output));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{} of {} failed:\n{}", failed.len(), sources.len(), failed.join("\n"));
}

/// What stops a compiled program, and what it says then.
#[test]
fn compiled_programs_stop_as_on_the_machine() {
    let (Some(clang), Some(library)) = (clang(), library()) else {
        eprintln!("no clang of LLVM 18 or later, or no library: nothing was compiled");
        return;
    };
    let dir = std::env::temp_dir().join(format!("parles-llvm-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // each with what it prints, what it says and its status
    let cases = [
        (r#"\main [argv argc -> print "a"; / 1 - argc argc]"#, "a\n", "Run-time error: division by zero\n", 1),
        (r#"\main [argv argc -> print "a"; fail "no"]"#, "a\n", "no\n", 1),
        (r"\main [argv argc -> * 4611686018427387904 + argc 1]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> #[1].at argc]", "", "Run-time error: at: no item 1 in a vector of 1 item\n", 1),
        (r#"\main [argv argc -> #{"a" 2}.get "%d" argc]"#, "", "Run-time error: get: the map has no key '1'\n", 1),
        (r"\main [argv argc -> + 256 argc]", "", "", 1),
        // what the code does by itself, where it cannot: the library says why
        (r"\main [argv argc -> + 9223372036854775807 argc]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> - -9223372036854775807 + argc 1]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> / (- -9223372036854775807 argc) - 0 argc]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> % (- -9223372036854775807 argc) - 0 argc]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> % 5 - argc argc]", "", "Run-time error: division by zero\n", 1),
        // arithmetic that leaves a narrow type, and a number that a type does not have
        (r"\main [argv argc -> \x 255 : u8; i64 + x u8 argc]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> \x -128 : i8; i64 / x (- (i8 argc) 2)]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> i64 u8 + 255 argc]", "", "Run-time error: u8: 256 is not one (0 to 255)\n", 1),
        (r"\main [argv argc -> \q \r /% 5 - argc argc; q]", "", "Run-time error: division by zero\n", 1),
        // u64, and a number with a fraction that an integer type does not have
        (r"\main [argv argc -> i64 + 18446744073709551615 u64 argc]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> i64 - (u64 argc) 4]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> i64 u8 + 255.5 f64 argc]", "", "Run-time error: u8: 256.5 is not one (0 to 255)\n", 1),
        (r"\main [argv argc -> i64 / 0.0 - 1.0 f64 argc]", "", "Run-time error: i64: nan is not one (-9223372036854775808 to 9223372036854775807)\n", 1),
        (
            r"\deep [n -> if = n 0 [0] [+ 1 deep - n 1]]; \main [argv argc -> deep 100000000]",
            "",
            "Run-time error: the stack of calls is full (PARLES_STACK is its size in megabytes)\n",
            1,
        ),
    ];
    for (n, (src, printed, said, status)) in cases.iter().enumerate() {
        let source = dir.join(format!("stop{}.par", n));
        std::fs::write(&source, src).unwrap();
        let output = compiled(&clang, &library, &dir, &source, false);
        let wanted = format!("{}{}[exit status {}]\n", printed, said, status);
        assert_eq!(output, wanted, "{}", src);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the machine does with a program, as `compiled` tells it of the
/// binary.
fn on_the_machine(src: &str) -> String {
    let text = parles::compile(src).expect("the program compiles").serialize();
    let program = load_program(&text).expect("the program loads");
    let mut out = Vec::new();
    let status = run_main(&program, &["program".to_string()], &mut "".as_bytes(), &mut out);
    let printed = String::from_utf8(out).unwrap();
    match status {
        Ok(0) => printed,
        Ok(status) => format!("{}[exit status {}]\n", printed, status),
        Err(Stop::Failed(message)) => format!("{}{}\n[exit status 1]\n", printed, message),
        Err(Stop::Fault(message)) => format!("{}Run-time error: {}\n[exit status 1]\n", printed, message),
    }
}

/// The operations that the code does by itself (the stack, numbers,
/// variables: `INLINE` in `src/llvm.rs`) do what the machine does.
#[test]
fn what_the_code_does_by_itself_is_what_the_machine_does() {
    let (Some(clang), Some(library)) = (clang(), library()) else {
        eprintln!("no clang of LLVM 18 or later, or no library: nothing was compiled");
        return;
    };
    let dir = std::env::temp_dir().join(format!("parles-llvm-inline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // a vector of more items than the stack has room for at first
    let items: Vec<String> = (0..5000).map(|n| n.to_string()).collect();
    let tall = format!(
        r#"\sum [v i acc -> if = i size v [acc] [sum v (+ i 1) + acc v.at i]]; \main [argv argc -> print "%d" sum #[{}] 0 0; 0]"#,
        items.join(" ")
    );
    let programs = [
        // numbers: every operation, with both signs and at the ends
        r#"\yes [c -> if c [1] [0]];
           \row [a b ->
               print "%d %d" b a;
               print "%d" + a b; print "%d" - a b; print "%d" * a b;
               print "%d" / a b; print "%d" % a b;
               \q \r /% a b; print "%d" q; print "%d" r;
               print "%d" yes < a b; print "%d" yes > a b; print "%d" yes = a b;
               print "%d" yes and (> a 0) > b 0; print "%d" yes or (> a 0) > b 0; print "%d" yes not = a 0];
           \main [argv argc ->
               row 7 2; row -7 2; row 7 -2; row -7 -2; row 0 5; row 6 3; row -6 3; row 6 -3; row 1 1;
               row 9223372036854775806 1; row -9223372036854775807 -1; row 3037000499 3037000499;
               row 4611686018427387903 2; row -4611686018427387904 2;
               0]"#,
        // the stack: more values than there is room for at first
        tall.as_str(),
        // registers and variables that hold one value after another, and
        // values that are let go of
        r#"#type (list 'a) {nil | cons 'a (list 'a)};
           \upto [n acc -> if = n 0 [acc] [upto (- n 1) cons n acc]];
           \total [acc -> #match {nil [acc] | cons [h t -> total (+ acc h) t]}];
           \both [a b -> \x a; \y b; \x y; \y a; drop x; drop a; total 0 y];
           \main [argv argc ->
               \l upto 1000 nil; \m #{"a" l}; \s "text"; \c iter #[l l];
               drop l; drop m; drop s; drop c; drop [l]; drop #(l s);
               print "%d" both l upto 10 nil; print "%d" total 0 m.get "a"; print s; 0]"#,
        // variables: of the quotation, of those around it, and the words
        r#"\k 100;
           \mk [a -> [b -> [c -> [d -> [e -> + k + a + (* 10 b) + (* 100 c) + (* 1000 d) * 10000 e]]]]];
           \main [argv argc -> \f mk 1; \g call f 2; \h call g 3; \i call h 4; print "%d" call i 5; print "%d" k; 0]"#,
    ];
    for (n, src) in programs.iter().enumerate() {
        let source = dir.join(format!("inline{}.par", n));
        std::fs::write(&source, src).unwrap();
        let output = compiled(&clang, &library, &dir, &source, false);
        // (it ran, to its end: a `main` that does not fit is not called)
        assert!(!output.is_empty() && !output.contains("rror"), "program {}: {}", n, output);
        assert_eq!(output, on_the_machine(src), "program {}", n);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
