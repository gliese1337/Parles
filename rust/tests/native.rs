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

/// The compiler in Parles, made a program (as soon as can be: `-O0`),
/// writes of itself what this compiler writes of it: the program for the
/// machine, and the LLVM code.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in a debug build; run with --release")]
fn the_compiler_in_parles_is_made_a_program() {
    let dir = directory("selfhost");
    let source = here().join("../selfhost/parlesc.par");
    let exe = dir.join("parlesc-in-parles");
    let (status, _, errors) = piped(parlesc(&dir).arg("-O0").arg(&source).arg("-o").arg(&exe), b"");
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    for option in [None, Some("--llvm")] {
        let mut own = Command::new(env!("CARGO_BIN_EXE_parlesc"));
        let mut made = Command::new(&exe);
        own.args(option).arg(&source);
        made.arg(&source).args(option);
        let (wanted, found) = (piped(&mut own, b""), piped(&mut made, b""));
        assert_eq!(wanted.0, Some(0));
        assert!(wanted.1.len() > 100_000);
        assert!(wanted == found, "{:?}: the compiler in Parles, as a program, writes something else", option);
    }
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
