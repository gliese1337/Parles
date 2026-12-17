//! Compiles and runs every program in tests/programs, and every fragment in
//! ../tests (the ones that the first implementation, in Python, had) and in
//! tests/fragments (those that use syntax only this implementation has),
//! through the same two-process pipeline as the command line (parlesc |
//! parlesvm, with --fragment for the fragments), and compares what is
//! printed with the .expected file beside the source.  A program that reads
//! gets the .input file beside it, and the lines of the .args file beside it
//! are its arguments after the name of the input.  A program that does not
//! end with status 0 has its status as the last line.
//!
//! The files that the programs import are in tests/programs/lib.
//!
//! Set PARLES_UPDATE=1 to rewrite the .expected files instead.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn pipe(exe: &str, args: &[&OsStr], input: &[u8]) -> (Option<i32>, String, String) {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n"),
    )
}

fn execute(source: &Path, fragment: bool) -> String {
    let mode: Vec<&OsStr> = if fragment { vec![OsStr::new("--fragment")] } else { vec![] };
    // (a program is given by its name, so that the files it imports are
    // found beside it; a fragment is piped in)
    let (status, code, errors) = match fragment {
        true => pipe(env!("CARGO_BIN_EXE_parlesc"), &mode, &fs::read(source).unwrap()),
        false => pipe(env!("CARGO_BIN_EXE_parlesc"), &[source.as_os_str()], b""),
    };
    if status != Some(0) {
        return format!("{}\n", errors.trim());
    }
    // what the program reads is the .input file beside it, if there is one,
    // and its arguments are the lines of the .args file
    let input = source.with_extension("input");
    let given = fs::read_to_string(source.with_extension("args")).unwrap_or_default();
    let mut args = mode;
    if input.exists() || !given.is_empty() {
        // the program itself comes from standard input
        args.push(OsStr::new("-"));
        args.push(if input.exists() { input.as_os_str() } else { OsStr::new("-") });
    }
    args.extend(given.lines().map(OsStr::new));
    let (status, printed, errors) = pipe(env!("CARGO_BIN_EXE_parlesvm"), &args, code.as_bytes());
    match status {
        Some(0) => printed + &errors,
        Some(status) => format!("{}{}[exit status {}]\n", printed, errors, status),
        None => format!("{}{}[killed]\n", printed, errors),
    }
}

#[test]
fn programs() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    // each source, and whether it is a fragment
    let mut sources: Vec<(PathBuf, bool)> = Vec::new();
    let tests = here.join("tests");
    let dirs = [
        (here.join("..").join("tests"), true),
        (tests.join("fragments"), true),
        (tests.join("programs"), false),
    ];
    for (dir, fragment) in dirs {
        let mut found: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("cannot list {}: {}", dir.display(), e))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().map_or(false, |ext| ext == "par"))
            .collect();
        found.sort_by_key(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name.len(), name)
        });
        assert!(!found.is_empty(), "no programs in {}", dir.display());
        sources.extend(found.into_iter().map(|path| (path, fragment)));
    }

    let update = std::env::var_os("PARLES_UPDATE").is_some();
    let mut failed = Vec::new();
    for (source, fragment) in &sources {
        let output = execute(source, *fragment);
        let efile = source.with_extension("expected");
        if update {
            fs::write(&efile, &output).unwrap();
            continue;
        }
        match fs::read_to_string(&efile) {
            Ok(expected) if expected.replace("\r\n", "\n") == output => {}
            Ok(expected) => failed.push(format!(
                "{}\n--- expected\n{}--- got\n{}",
                source.display(),
                expected,
                output
            )),
            Err(_) => failed.push(format!("{}: no .expected file", source.display())),
        }
    }
    assert!(failed.is_empty(), "{} of {} programs failed:\n{}", failed.len(), sources.len(), failed.join("\n"));
}
