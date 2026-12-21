//! Programs of the system that the compiler makes by itself (`parlesc -o`,
//! `src/native.rs`): the tests of a crate built with the feature `native`
//! (`cargo test --features native`), and none without it.
//!
//! Every test program and fragment is made a program by `parlesc -o` alone
//! and run, and must print what its `.expected` file says, as it does on
//! the machine and when `clang` compiles the code (`tests/llvm.rs`): but a
//! program that the machine stops with `VM:` is stopped with `Run-time
//! error:`.  The compiler leaves no file behind but the one it was asked
//! for.  Where there is a `clang` of the LLVM that is in the compiler
//! (PARLES_CLANG names one), the object file that `parlesc -c` writes is,
//! to the byte, the one that `clang -c` writes of the code.
#![cfg(feature = "native")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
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
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A directory for the files of one test, with a directory in it for the
/// files that the compiler makes for itself.
fn directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("parles-native-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    dir
}

/// The compiler, which is to keep its own files in `dir/tmp`.
fn parlesc(dir: &Path) -> Command {
    let mut parlesc = Command::new(env!("CARGO_BIN_EXE_parlesc"));
    parlesc.env("TMPDIR", dir.join("tmp"));
    parlesc
}

/// What is in a directory.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// Makes a source a program in `dir`, with these options besides, and runs
/// it as `tests/programs.rs` runs the machine: what it prints, with its
/// status if that is not 0.
fn compiled(dir: &Path, source: &Path, fragment: bool, options: &[&str]) -> String {
    let stem = source.file_stem().unwrap().to_string_lossy().into_owned();
    let kind = if fragment { "fragment" } else { "program" };
    let exe = dir.join(format!("{}-{}", kind, stem));
    let mut parlesc = parlesc(dir);
    parlesc.args(options).arg("-o").arg(&exe);
    let (status, printed, errors) = if fragment {
        piped(parlesc.arg("--fragment"), &std::fs::read(source).unwrap())
    } else {
        piped(parlesc.arg(source), b"")
    };
    assert_eq!(printed, "", "the compiler prints nothing");
    // nothing of the compiler's own is left
    assert_eq!(files(&dir.join("tmp")), Vec::<String>::new(), "{}", source.display());
    if status != Some(0) {
        assert!(!exe.exists(), "{}: a program was written", source.display());
        return format!("{}\n", errors.trim());
    }
    assert_eq!(errors, "", "{}", source.display());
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
    let _ = std::fs::remove_file(&exe);
    match status {
        Some(0) => printed + &errors,
        Some(status) => format!("{}{}[exit status {}]\n", printed, errors, status),
        None => format!("{}{}[killed]\n", printed, errors),
    }
}

#[test]
fn programs_do_what_the_machine_does() {
    let dir = directory("programs");
    let mut failed = Vec::new();
    let sources = sources();
    for (source, fragment) in &sources {
        let expected = std::fs::read_to_string(source.with_extension("expected")).unwrap();
        // (the machine's complaints begin otherwise)
        let expected = expected.replace("\r\n", "\n").replace("VM: ", "Run-time error: ");
        // as fast as the compiler makes it if it is not told, and as soon
        for options in [&[][..], &["-O0"][..]] {
            let output = compiled(&dir, source, *fragment, options);
            if expected != output {
                failed.push(format!("{} {:?}\n--- expected\n{}--- got\n{}", source.display(), options, expected, output));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{} of {} failed:\n{}", failed.len(), sources.len(), failed.join("\n"));
}

/// What stops a program, and what it says then; every `-O`.
#[test]
fn programs_stop_as_on_the_machine() {
    let dir = directory("stop");
    // each with what it prints, what it says and its status
    let cases = [
        (r#"\main [argv argc -> print "a"; / 1 - argc argc]"#, "a\n", "Run-time error: division by zero\n", 1),
        (r#"\main [argv argc -> print "a"; fail "no"]"#, "a\n", "no\n", 1),
        (r"\main [argv argc -> * 4611686018427387904 + argc 1]", "", "Run-time error: integer overflow\n", 1),
        (r"\main [argv argc -> #[1].at argc]", "", "Run-time error: at: no item 1 in a vector of 1 item\n", 1),
        (r"\main [argv argc -> + 256 argc]", "", "", 1),
        (r"\main [argv argc -> + 9223372036854775807 argc]", "", "Run-time error: integer overflow\n", 1),
        (
            r"\deep [n -> if = n 0 [0] [+ 1 deep - n 1]]; \main [argv argc -> deep 100000000]",
            "",
            "Run-time error: the stack of calls is full (PARLES_STACK is its size in megabytes)\n",
            1,
        ),
        // calls that end a quotation take no room, however many
        (r"\count [n acc -> if = n 0 [acc] [count (- n 1) + acc 1]]; \main [argv argc -> % (count 30000000 0) 7]", "", "", 2),
        // rejected: the compiler's message, and no program
        (r#"\main [argv argc -> + 1 "a"]"#, "", "", -1),
    ];
    for (n, (src, printed, said, status)) in cases.iter().enumerate() {
        let source = dir.join(format!("stop{}.par", n));
        std::fs::write(&source, src).unwrap();
        for level in ["-O0", "-O1", "-O2", "-O3"] {
            let output = compiled(&dir, &source, false, &[level]);
            if *status < 0 {
                assert!(output.starts_with("Type error: "), "{}: {}", src, output);
            } else {
                let wanted = format!("{}{}[exit status {}]\n", printed, said, status);
                assert_eq!(output, wanted, "{} {}", level, src);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The options: in any order, around the name of the program; and what is
/// said of those that do not go together, or of a file that cannot be
/// written.
#[test]
fn the_options() {
    let dir = directory("options");
    let source = dir.join("seven.par");
    std::fs::write(&source, r#"\main [argv argc -> print "%d" length argv.at 1; + 6 argc]"#).unwrap();
    let (source, exe) = (source.to_str().unwrap(), dir.join("seven"));
    let exe_name = exe.to_str().unwrap();
    for args in [
        vec!["-o", exe_name, source],
        vec![source, "-o", exe_name],
        vec!["-O2", source, "-o", exe_name],
        vec!["-o", exe_name, "-O0", source],
    ] {
        let (status, printed, errors) = piped(parlesc(&dir).args(&args), b"");
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(0), "", ""), "{:?}", args);
        // a program of its own: run from elsewhere, with nothing around it
        let mut run = Command::new(&exe);
        run.current_dir("/").env_clear().arg("four");
        assert_eq!(piped(&mut run, b""), (Some(8), "4\n".to_string(), String::new()), "{:?}", args);
        std::fs::remove_file(&exe).unwrap();
    }
    // a program from standard input
    let (status, _, errors) = piped(parlesc(&dir).args(["-o", exe_name]), br"\main [argv argc -> 5]");
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    assert_eq!(piped(&mut Command::new(&exe), b"").0, Some(5));
    std::fs::remove_file(&exe).unwrap();
    // the object file, which is not a program
    let object = dir.join("seven.o");
    let (status, _, errors) = piped(parlesc(&dir).args(["-c", "-o", object.to_str().unwrap(), source]), b"");
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    assert_eq!(&std::fs::read(&object).unwrap()[..4], b"\x7fELF");
    std::fs::remove_file(&object).unwrap();
    // what does not go together
    for args in [
        vec!["-c", source],
        vec!["-O1", source],
        vec!["--llvm", "-o", exe_name, source],
        vec![source, "-o"],
        vec!["-o", exe_name, "-o", exe_name, source],
        vec!["-O4", "-o", exe_name, source],
        vec!["--what", source],
        vec!["-o", exe_name, source, source],
    ] {
        let (status, printed, errors) = piped(parlesc(&dir).args(&args), b"");
        assert_eq!((status, printed.as_str()), (Some(2), ""), "{:?}", args);
        assert!(errors.starts_with("usage: parlesc "), "{:?}: {}", args, errors);
        assert!(!exe.exists(), "{:?}", args);
    }
    // a file that cannot be written
    let nowhere = dir.join("none").join("seven");
    for extra in [&[][..], &["-c"][..]] {
        let (status, printed, errors) = piped(parlesc(&dir).args(extra).args(["-o", nowhere.to_str().unwrap(), source]), b"");
        assert_eq!((status, printed.as_str()), (Some(1), ""), "{}", errors);
        assert!(errors.starts_with(&format!("Cannot make {}: ", nowhere.display())), "{}", errors);
        assert_eq!(errors.lines().count(), 1, "{}", errors);
    }
    // and what the compiler says of itself
    let (status, printed, _) = piped(parlesc(&dir).arg("--version"), b"");
    assert_eq!(status, Some(0));
    assert!(printed.starts_with("parlesc ") && printed.contains("(LLVM "), "{}", printed);
    assert_eq!(files(&dir.join("tmp")), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A program that uses the word `native` makes programs: it is given what
/// they are made with, and the program it makes of some code is the one
/// that the compiler makes of it.  On the machine the word has nothing to
/// make programs with, and says so.
#[test]
fn a_program_makes_programs() {
    let dir = directory("maker");
    let source = dir.join("maker.par");
    let src = r#"\main [argv argc ->
        \said native (argv.at 2) (read-file argv.at 1) (argv.at 3) (length argv.at 4) (> argc 5);
        if = said "" [0] [print said; 1]]"#;
    std::fs::write(&source, src).unwrap();
    let maker = dir.join("maker");
    let (status, _, errors) = piped(parlesc(&dir).arg("-o").arg(&maker).arg(&source), b"");
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    // a program of a megabyte is one of tens with what programs are made with
    assert!(std::fs::metadata(&maker).unwrap().len() > 20_000_000);
    let program = here().join("tests/programs/forward.par");
    let name = program.to_str().unwrap();
    let (status, code, _) = piped(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg("--llvm").arg(&program), b"");
    assert_eq!(status, Some(0));
    let code_file = dir.join("forward.ll");
    std::fs::write(&code_file, code).unwrap();
    for (level, flag) in [("", "-O0"), ("xx", "-O2")] {
        // the program
        let (ours, theirs) = (dir.join("ours"), dir.join("theirs"));
        let (status, _, errors) = piped(parlesc(&dir).arg(flag).arg("-o").arg(&ours).arg(&program), b"");
        assert_eq!((status, errors.as_str()), (Some(0), ""));
        let mut make = Command::new(&maker);
        make.env("TMPDIR", dir.join("tmp")).arg(&code_file).arg(&theirs).arg(name).arg(level).arg("linked");
        assert_eq!(piped(&mut make, b""), (Some(0), String::new(), String::new()));
        assert!(std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap(), "the programs differ at {}", flag);
        let expected = std::fs::read_to_string(program.with_extension("expected")).unwrap();
        assert_eq!(piped(&mut Command::new(&theirs), b"").1, expected);
        // the object file
        let (status, _, errors) = piped(parlesc(&dir).arg(flag).arg("-c").arg("-o").arg(&ours).arg(&program), b"");
        assert_eq!((status, errors.as_str()), (Some(0), ""));
        let mut make = Command::new(&maker);
        make.env("TMPDIR", dir.join("tmp")).arg(&code_file).arg(&theirs).arg(name).arg(level);
        assert_eq!(piped(&mut make, b""), (Some(0), String::new(), String::new()));
        assert!(std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap(), "the object files differ at {}", flag);
    }
    assert_eq!(files(&dir.join("tmp")), Vec::<String>::new());
    // what cannot be made: the word says why, and the program goes on
    let mut make = Command::new(&maker);
    make.arg(&code_file).arg(dir.join("none").join("x")).arg(name).arg("").arg("linked");
    let (status, printed, errors) = piped(&mut make, b"");
    assert_eq!((status, errors.as_str()), (Some(1), ""));
    assert!(printed.starts_with("ld.lld: error: cannot open output file "), "{}", printed);
    std::fs::write(dir.join("bad.ll"), "this is not LLVM code\n").unwrap();
    let mut make = Command::new(&maker);
    make.arg(dir.join("bad.ll")).arg(dir.join("x")).arg("bad.ll").arg("").arg("linked");
    let (status, printed, _) = piped(&mut make, b"");
    assert_eq!(status, Some(1));
    assert!(printed.starts_with("the LLVM code: bad.ll:1:1: error: expected top-level entity"), "{}", printed);
    assert!(!dir.join("x").exists());
    // how fast is 0 to 3
    let mut make = Command::new(&maker);
    make.arg(&code_file).arg(dir.join("x")).arg(name).arg("four").arg("linked");
    let (status, _, errors) = piped(&mut make, b"");
    assert_eq!((status, errors.as_str()), (Some(1), "Run-time error: native: 4 is not how fast a program can be made: 0 to 3\n"));
    // on the machine there is nothing to make programs with
    let text = parles::compile(src).expect("the program compiles").serialize();
    let on_machine = parles::vm::load_program(&text).expect("the program loads");
    let args: Vec<String> =
        ["maker", code_file.to_str().unwrap(), dir.join("x").to_str().unwrap(), name, "", "linked"].map(str::to_string).to_vec();
    let mut out = Vec::new();
    let status = parles::vm::run_main(&on_machine, &args, &mut "".as_bytes(), &mut out);
    assert!(matches!(status, Ok(1)));
    assert!(String::from_utf8(out).unwrap().starts_with("there is nothing here to make programs with: "));
    assert!(!dir.join("x").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The compiler in Parles, made a program (as soon as can be: `-O0`), is a
/// compiler that makes programs by itself, as `parlesc` is.  It writes of
/// itself what `parlesc` writes of it, the program for the machine and the
/// LLVM code; the program that it makes of itself is itself, to the byte;
/// and what it makes of every test program and fragment is what `parlesc`
/// makes of it, to the byte, or it says what `parlesc` says.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn the_compiler_in_parles_makes_itself() {
    let dir = directory("selfhost");
    let source = here().join("../selfhost/parlesc.par");
    let first = dir.join("parlesc-in-parles");
    let (status, _, errors) = piped(parlesc(&dir).arg("-O0").arg(&source).arg("-o").arg(&first), b"");
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    let in_parles = || {
        let mut command = Command::new(&first);
        command.env("TMPDIR", dir.join("tmp"));
        command
    };
    for option in [None, Some("--llvm")] {
        let mut own = Command::new(env!("CARGO_BIN_EXE_parlesc"));
        own.args(option).arg(&source);
        let (wanted, found) = (piped(&mut own, b""), piped(in_parles().arg(&source).args(option), b""));
        assert_eq!(wanted.0, Some(0));
        assert!(wanted.1.len() > 100_000);
        assert!(wanted == found, "{:?}: the compiler in Parles, as a program, writes something else", option);
    }
    // itself, and then itself again by that one
    let second = dir.join("second");
    let made = piped(in_parles().arg(&source).arg("-O0").arg("-o").arg(&second), b"");
    assert_eq!(made, (Some(0), String::new(), String::new()));
    assert!(std::fs::read(&first).unwrap() == std::fs::read(&second).unwrap(), "the compiler does not make itself");
    let third = dir.join("third");
    let mut again = Command::new(&second);
    again.env("TMPDIR", dir.join("tmp")).arg(dir.join("none.par")).arg("-o").arg(&third);
    std::fs::write(dir.join("none.par"), r"\main [argv argc -> 41]").unwrap();
    assert_eq!(piped(&mut again, b""), (Some(0), String::new(), String::new()));
    assert_eq!(piped(&mut Command::new(&third), b"").0, Some(41));
    // every test source, both ways
    let (ours, theirs) = (dir.join("ours"), dir.join("theirs"));
    for (path, fragment) in sources() {
        let _ = std::fs::remove_file(&ours);
        let _ = std::fs::remove_file(&theirs);
        let (wanted, found) = if fragment {
            let src = std::fs::read(&path).unwrap();
            (
                piped(parlesc(&dir).args(["--fragment", "-o"]).arg(&ours), &src),
                piped(in_parles().args(["-", "--fragment", "-o"]).arg(&theirs), &src),
            )
        } else {
            (
                piped(parlesc(&dir).arg("-o").arg(&ours).arg(&path), b""),
                piped(in_parles().arg(&path).arg("-o").arg(&theirs), b""),
            )
        };
        assert_eq!(wanted, found, "{}", path.display());
        assert_eq!(ours.exists(), theirs.exists(), "{}", path.display());
        if ours.exists() {
            assert!(std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap(), "{}: the programs differ", path.display());
        }
    }
    // the object file, and a file that cannot be written
    let program = here().join("tests/programs/forward.par");
    let wanted = piped(parlesc(&dir).args(["-O2", "-c", "-o"]).arg(&ours).arg(&program), b"");
    let found = piped(in_parles().arg(&program).args(["-c", "-O2", "-o"]).arg(&theirs), b"");
    assert_eq!((wanted, found.clone()), (found, (Some(0), String::new(), String::new())));
    assert!(std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap());
    let nowhere = dir.join("none").join("x");
    let wanted = piped(parlesc(&dir).arg("-o").arg(&nowhere).arg(&program), b"");
    let found = piped(in_parles().arg(&program).arg("-o").arg(&nowhere), b"");
    assert_eq!(wanted, found);
    assert!(wanted.2.starts_with("Cannot make "), "{}", wanted.2);
    // the options that do not go together: said, with status 1
    for args in [&["-c"][..], &["-O1"][..], &["--llvm", "-o", "x"][..], &["-o"][..], &["-o", "x", "-o", "y"][..], &["--what"][..]] {
        let (status, printed, errors) = piped(in_parles().arg(&program).args(args), b"");
        assert_eq!((status, printed.as_str()), (Some(1), ""), "{:?}", args);
        assert!(errors.starts_with("usage: parlesc "), "{:?}: {}", args, errors);
    }
    assert_eq!(files(&dir.join("tmp")), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The clang of the LLVM that is in the compiler, if there is one.
fn clang() -> Option<String> {
    let name = std::env::var("PARLES_CLANG").unwrap_or_else(|_| "clang".to_string());
    let out = Command::new(&name).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let version = text.split("version ").nth(1)?.split_whitespace().next()?.to_string();
    let own = String::from_utf8_lossy(&Command::new(env!("CARGO_BIN_EXE_parlesc")).arg("--version").output().ok()?.stdout)
        .into_owned();
    if own.contains(&format!("(LLVM {},", version)) {
        Some(name)
    } else {
        eprintln!("{} is of LLVM {}, and the compiler says: {}", name, version, own.trim());
        None
    }
}

/// The object file is the one that `clang -c` writes of the LLVM code, to
/// the byte: the compiler does with the code what clang does.
#[test]
fn the_object_file_is_what_clang_writes() {
    let Some(clang) = clang() else {
        eprintln!("no clang of the compiler's LLVM: nothing was compared");
        return;
    };
    let dir = directory("clang");
    // (the name of the code is in the file: the code is given to clang in a
    // file named as the program is, in a directory of its own)
    let aside = dir.join("code");
    std::fs::create_dir_all(&aside).unwrap();
    let mut compared = 0;
    for (source, fragment) in sources() {
        if fragment {
            continue;
        }
        let name = source.file_name().unwrap().to_str().unwrap().to_string();
        let (status, code, _) = piped(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg("--llvm").arg(&source), b"");
        if status != Some(0) {
            continue;
        }
        std::fs::write(aside.join(&name), code).unwrap();
        for level in ["-O0", "-O1", "-O2"] {
            let ours = dir.join("ours.o");
            let mut own = parlesc(&dir);
            own.current_dir(source.parent().unwrap()).args([level, "-c", "-o"]).arg(&ours).arg(&name);
            let (status, _, errors) = piped(&mut own, b"");
            assert_eq!((status, errors.as_str()), (Some(0), ""), "{}", name);
            let theirs = dir.join("theirs.o");
            let made = Command::new(&clang)
                .current_dir(&aside)
                .args([level, "-Wno-override-module", "-c", "-x", "ir"])
                .arg(&name)
                .arg("-o")
                .arg(&theirs)
                .output()
                .expect("clang runs");
            assert!(made.status.success(), "clang: {}", String::from_utf8_lossy(&made.stderr));
            assert!(std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap(), "{} {}", name, level);
            compared += 1;
        }
    }
    assert!(compared >= 30);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The libraries that a program names (`#library`) are what it is linked
/// with: the shared library, its archive if that is what is asked for, a
/// file.  (The C side is that of `tests/ffi.rs`, built with `cc` or what
/// `CC` names; without a C compiler nothing is tested.)
#[test]
fn the_libraries_of_a_program_are_linked() {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    if !Command::new(&cc).arg("--version").output().is_ok_and(|out| out.status.success()) {
        eprintln!("there is no C compiler ({}): nothing is tested", cc);
        return;
    }
    let dir = directory("libraries");
    let source = here().join("tests/ffi");
    let run = |command: &mut Command| {
        let out = command.output().expect("the command runs");
        assert!(out.status.success(), "{:?}: {}", command, String::from_utf8_lossy(&out.stderr));
    };
    run(Command::new(&cc).args(["-O2", "-fPIC", "-shared"]).arg(source.join("ffitest.c")).arg("-o").arg(dir.join("libffitest.so")));
    run(Command::new(&cc).args(["-O2", "-fPIC", "-c"]).arg(source.join("ffitest.c")).arg("-o").arg(dir.join("t.o")));
    run(Command::new("ar").arg("rcs").arg(dir.join("libffitest.a")).arg(dir.join("t.o")));
    run(Command::new(&cc).arg(source.join("ffimain.c")).arg(dir.join("libffitest.a")).arg("-o").arg(dir.join("cmain")));
    let (status, wanted, _) = piped(&mut Command::new(dir.join("cmain")), b"");
    assert_eq!(status, Some(3));
    let text = std::fs::read_to_string(source.join("ffi.par")).unwrap();
    let asked = "#library \"ffitest\";";
    assert!(text.contains(asked));
    let archive = format!("#library \"{}\";", dir.join("libffitest.a").display());
    for (how, statement, needed) in
        [("shared", asked, true), ("static", "#library static \"ffitest\";", false), ("file", archive.as_str(), false)]
    {
        let program = dir.join(format!("{}.par", how));
        std::fs::write(&program, text.replace(asked, statement)).unwrap();
        let made = dir.join(how);
        let (status, _, errors) =
            piped(parlesc(&dir).arg("-o").arg(&made).arg(&program).env("PARLES_LIBRARY_PATH", &dir), b"");
        assert_eq!((status, errors.as_str()), (Some(0), ""), "{}", how);
        let (status, printed, errors) = piped(Command::new(&made).env("LD_LIBRARY_PATH", &dir), b"");
        assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "{}", how);
        // the shared library is needed when the program runs, and only then
        let (status, _, _) = piped(Command::new(&made).env_remove("LD_LIBRARY_PATH"), b"");
        assert_eq!(status == Some(3), !needed, "{} without the library", how);
    }
    // a library that is nowhere: the linker says so
    let program = dir.join("shared.par");
    let (status, _, errors) = piped(parlesc(&dir).arg("-o").arg(dir.join("none")).arg(&program).env_remove("PARLES_LIBRARY_PATH"), b"");
    assert_eq!(status, Some(1));
    assert!(errors.contains("unable to find library -lffitest"), "{}", errors);

    // What the compiler is told of the linking (the program asks for the
    // library and does not say how): where to look, with `-L`; that the
    // library is to be its archive; that nothing is to be shared.
    let runs = |made: &Path, with: bool| {
        let mut command = Command::new(made);
        if with {
            command.env("LD_LIBRARY_PATH", &dir);
        } else {
            command.env_remove("LD_LIBRARY_PATH");
        }
        let (status, printed, errors) = piped(&mut command, b"");
        (status, printed, errors) == (Some(3), wanted.clone(), String::new())
    };
    let needs = |made: &Path| {
        let out = Command::new("readelf").arg("-d").arg(made).output();
        out.map(|out| String::from_utf8_lossy(&out.stdout).matches("(NEEDED)").count()).ok()
    };
    let make = |name: &str, options: &[&str]| {
        let made = dir.join(name);
        let mut command = parlesc(&dir);
        command.args(options).arg("-o").arg(&made).arg(&program).env_remove("PARLES_LIBRARY_PATH");
        let (status, _, errors) = piped(&mut command, b"");
        (made, status, errors)
    };
    let here = dir.to_string_lossy().into_owned();
    let (made, status, errors) = make("looked", &["-L", &here]);
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    assert!(runs(&made, true) && !runs(&made, false), "-L: the shared library, found where the compiler was told");
    let (made, status, errors) = make("archived", &["--static-library", "ffitest", "-L", &here]);
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    assert!(runs(&made, false), "--static-library: the archive is in the program");
    let most = needs(&made);
    // (nothing shared at all, where the C library has its archive)
    let (made, status, errors) = make("fixed", &["-static", "-L", &here]);
    if status == Some(1) && errors.contains("without shared libraries") && errors.contains("are not in") {
        eprintln!("no program without shared libraries can be made here: that is not tested");
    } else {
        assert_eq!((status, errors.as_str()), (Some(0), ""));
        assert!(runs(&made, false), "-static");
        if let (Some(most), Some(none)) = (most, needs(&made)) {
            assert!(most > 0 && none == 0, "a program made with -static needs no shared library: {} and {}", most, none);
        }
        // the library has to have an archive then
        let only = dir.join("only");
        std::fs::create_dir_all(&only).unwrap();
        std::fs::copy(dir.join("libffitest.so"), only.join("libffitest.so")).unwrap();
        let (_, status, errors) = make("none", &["-static", "-L", &only.to_string_lossy()]);
        assert_eq!(status, Some(1));
        assert!(errors.contains("unable to find library -lffitest"), "{}", errors);
    }
    // a program that makes programs loads what it makes them with
    let maker = dir.join("maker.par");
    std::fs::write(&maker, r#"\main [argv argc -> length native "x" "" "" 0 #t]"#).unwrap();
    let (status, _, errors) = piped(parlesc(&dir).args(["-static", "-o"]).arg(dir.join("maker")).arg(&maker), b"");
    assert_eq!(status, Some(1));
    assert!(errors.contains("cannot be made without shared libraries"), "{}", errors);

    // A shared library made of the archive, for the machine, which loads
    // no archive.
    let from = dir.join("from");
    std::fs::create_dir_all(&from).unwrap();
    let (status, _, errors) = piped(
        parlesc(&dir).arg("--shared-library").arg(dir.join("libffitest.a")).arg("-o").arg(from.join("libffitest.so")),
        b"",
    );
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    let (status, code, errors) = piped(Command::new(env!("CARGO_BIN_EXE_parlesc")).arg(&program), b"");
    assert_eq!(status, Some(0), "{}", errors);
    let on_machine = dir.join("ffi.code");
    std::fs::write(&on_machine, code).unwrap();
    let (status, printed, errors) =
        piped(Command::new(env!("CARGO_BIN_EXE_parlesvm")).arg(&on_machine).env("PARLES_LIBRARY_PATH", &from), b"");
    assert_eq!((status, printed.as_str(), errors.as_str()), (Some(3), wanted.as_str(), ""), "the library made of the archive");
    let (status, _, errors) =
        piped(parlesc(&dir).arg("--shared-library").arg(dir.join("nothing.a")).arg("-o").arg(from.join("x.so")), b"");
    assert_eq!(status, Some(1));
    assert!(errors.contains("there is no file"), "{}", errors);
    let _ = std::fs::remove_dir_all(&dir);
}
