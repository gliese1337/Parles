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
const PROGRAMS: [&str; 16] = [
    "",
    r#"\main [argv argc -> print "%d" argc; 0]"#,
    // strings: the characters that are written as bytes
    r#"\main [argv argc -> print "a \"quoted\" \\ back\\slash\ttab\nline \0 nul"; print "λ→∀ é 你好 🎉 %d%%" 5; print ""; 0]"#,
    r#"\s "λ outside\n"; \t #["x\"y" "\\"]; \main [argv argc -> print s; print t.at 0; print t.at 1; 0]"#,
    // values made before main: every kind of line
    r#"#type (list 'a) {nil | cons 'a (list 'a)}; #type pt {x : num y : str}; \l cons 1 cons 2 nil; \p #struct pt {x : 1 y : "é\"q"}; \m #{"k" #[1 2] "j" #[]}; \c iter #[4 5]; \u #(1 "s"); \f [n -> [+ n]]; \g f 3; \main [argv argc -> print "%d %s %d" (g 1) p.y m.size; 0]"#,
    // a constructor whose name is not plain
    r#"#type t {λ num | a\b | c%d}; \v λ 1; \main [argv argc -> #match {λ [n -> n] | a\b [1] | c%d [2]} v]"#,
    // jumps: if, #match with one arm and with many, #else
    r#"#type t {a | b num | c | d str}; \f [#match {a [1] | b [n -> n] | #else [x -> 3]}]; \g [#match {d [s -> s] | #else [x -> "?"]}]; \main [argv argc -> print g d "s"; + f a + f b 5 f c]"#,
    r#"#type one {one num}; \main [argv argc -> #match {one [n -> if < n 2 [0] [if = n 2 [1] [2]]]} one argc]"#,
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
    assert!(native(PROGRAMS[1], false, "-").unwrap().contains("define internal tailcc void @q0(ptr %penv) {"));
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
        "  store %V { i64 1, i64 1, i64 0 }, ptr %k1",
        "  call void @parles_op_mov(ptr %d0, ptr %k1, ptr null)",
        "  %d1 = getelementptr %V, ptr %r, i64 1",
        "  call void @parles_op_pop(ptr %d1, ptr null, ptr null)",
        "  call void @parles_op_add(ptr %t, ptr %x2, ptr %y2)",
        "  call void @parles_push(ptr %t)",
        "@d0 = private constant { ptr, i64, ptr } { ptr @q0, i64 0, ptr null }",
        "define i32 @main(i32 %argc, ptr %argv) {",
    ];
    for line in wanted {
        assert!(code.lines().any(|l| l == line), "no line {:?} in\n{}", line, code);
    }
    // a fragment is 0 and a program is 1
    assert!(code.contains("{ i64 1, i64 0, i64 "), "{}", code);
    let code = native(r"\main [argv argc -> 0]", false, "-").unwrap();
    assert!(code.contains("{ i64 1, i64 1, i64 "), "{}", code);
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
    let code = native("#type t {a | b num}; b 1", true, "-").unwrap();
    assert!(code.contains(r#"@l0 = private constant { ptr, i64, [5 x i8] } { ptr null, i64 5, [5 x i8] c"d a 0" }"#));
    assert!(code.contains(r#"@l1 = private constant { ptr, i64, [7 x i8] } { ptr @l0, i64 7, [7 x i8] c"d b 1 -" }"#));
    assert!(code.contains("ptr @l1, ptr @parles_call }"));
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
