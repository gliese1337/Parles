//! Compiles and runs every program in ../tests (the programs shared with the
//! Python implementation) and in tests/programs (those that use syntax only
//! this implementation has), through the same two-process pipeline as the
//! command line (parlesc | parlesvm), and compares what it prints with the
//! .expected file beside it.  A program that reads gets the .input file
//! beside it.
//!
//! Set PARLES_UPDATE=1 to rewrite the .expected files instead.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn pipe(exe: &str, args: &[&Path], input: &[u8]) -> (bool, String, String) {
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
        out.status.success(),
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n"),
    )
}

fn execute(source: &Path) -> String {
    let (ok, code, errors) = pipe(env!("CARGO_BIN_EXE_parlesc"), &[], &fs::read(source).unwrap());
    if !ok {
        return format!("{}\n", errors.trim());
    }
    // what the program reads is the .input file beside it, if there is one
    let input = source.with_extension("input");
    let args: Vec<&Path> = if input.exists() { vec![Path::new("-"), &input] } else { vec![] };
    let (_, printed, errors) = pipe(env!("CARGO_BIN_EXE_parlesvm"), &args, code.as_bytes());
    printed + &errors
}

#[test]
fn programs() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources: Vec<PathBuf> = Vec::new();
    for dir in [here.join("..").join("tests"), here.join("tests").join("programs")] {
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
        sources.extend(found);
    }

    let update = std::env::var_os("PARLES_UPDATE").is_some();
    let mut failed = Vec::new();
    for source in &sources {
        let output = execute(source);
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
