//! The compiler runs the statements of a program that are outside all
//! brackets, and what it writes is what they made: the program's
//! initialised values, the quotations that can still be called, and the
//! call of `main`.
//!
//! `initialise.cases` has a program on each line, after what it should do
//! and a tab: `status N`, or `status N: ` and what it prints, if it is
//! compiled (N being the exit status as the system has it, below 256), or
//! else the compiler's message.  Each of them does all its
//! work before `main`.  What they should do is what they did when the
//! machine ran those statements itself, each time a program started.
//! (`tests/selfhost.rs` gives the same programs to the compiler in Parles.)

use parles::program::{Image, Object, Ref};
use parles::vm::{load_program, run_main, Stop};
use parles::{compile, Error};

fn cases() -> Vec<(String, String)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/initialise.cases");
    let text = std::fs::read_to_string(path).expect("tests/initialise.cases is there");
    let cases: Vec<(String, String)> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (want, src) = line.split_once('\t').expect("what it should do, a tab, the program");
            (want.to_string(), src.to_string())
        })
        .collect();
    assert!(cases.len() >= 60);
    cases
}

/// What a program does, as the cases say it: given two arguments after its
/// own name and that of its input, and an empty input.
fn outcome(src: &str) -> String {
    let compiled = match compile(src) {
        Ok(compiled) => compiled,
        Err(e) => return e.to_string(),
    };
    let program = load_program(&compiled.serialize()).expect("what the compiler writes loads");
    let args: Vec<String> = ["prog", "input", "one", "two"].iter().map(|s| s.to_string()).collect();
    let mut out = Vec::new();
    let ended = run_main(&program, &args, &mut "".as_bytes(), &mut out);
    let printed = String::from_utf8(out).unwrap();
    let printed = printed.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
    // (the status as the system has it: a number below 256)
    match ended.map(|status| status.rem_euclid(256)) {
        Ok(status) if printed.is_empty() => format!("status {}", status),
        Ok(status) => format!("status {}: {}", status, printed),
        Err(Stop::Failed(message)) => format!("{}failed: {}", printed, message),
        Err(Stop::Fault(message)) => format!("{}VM: {}", printed, message),
    }
}

#[test]
fn programs_do_what_they_did() {
    let mut failed = Vec::new();
    for (want, src) in cases() {
        let found = outcome(&src);
        if found != want {
            failed.push(format!("{}\n    wanted {}\n    found  {}", src, want, found));
        }
    }
    assert!(failed.is_empty(), "{} programs failed:\n{}", failed.len(), failed.join("\n"));
}

/// The text of a program.
fn text(src: &str) -> String {
    compile(src).unwrap_or_else(|e| panic!("{}: {}", src, e)).serialize()
}

/// The lines of a program's text before its first quotation, but for the
/// first, which is the number of the quotation to start in.
fn values(src: &str) -> Vec<String> {
    let text = text(src);
    text.lines().skip(1).take_while(|line| !line.starts_with('q')).map(str::to_string).collect()
}

#[test]
fn what_is_written() {
    // the values, the two words that main can reach, and the call of main:
    // square was only called before main, and is gone
    let src = r#"\limit 10; \squares #[1 4 9]; \square [n -> * n n]; \big square limit;
                 \show [i -> print "%d of %d" (squares.at i) big]; \main [argv argc -> show 2; 0]"#;
    let want = "2\n\
                e 1 0 @0 #100 @1\n\
                o v #1 #4 #9\n\
                o c 0 1\n\
                o c 1 1\n\
                q 3 0 0\n\
                r2 = pop\n\
                s = mov [0]1\n\
                s = mov r2\n\
                r0 = mov [0]0\n\
                r1 = pop\n\
                s = at r0 r1\n\
                s = fmt \"JWQgb2YgJWQ=\n\
                r0 = pop\n\
                n = print r0\n\
                q 2 0 0\n\
                n = pop\n\
                n = pop\n\
                s = mov #2\n\
                n = call [0]2\n\
                s = mov #0\n\
                q 1 0 0\n\
                n = args\n\
                n = call @2\n\
                r0 = pop\n\
                n = exit r0";
    assert_eq!(text(src), want);
    // nothing is left of a program without a main, whatever it worked out
    assert_eq!(text(r"\x 5; \f [+ x]; \y f 1"), "0\nq 0 0 0\n");
    assert_eq!(text(""), "0\nq 0 0 0\n");
    // (the constructors are listed all the same)
    assert_eq!(text(r"#type t {a | b num}; \x b 1"), "0\nd a 0\nd b 1 -\nq 0 0 0\n");
    // or of what main cannot reach
    assert_eq!(values(r"\big #[1 2 3]; \n size big; \main [argv argc -> n]"), ["e 1 0 #3", "o c 0 1"]);
    assert_eq!(values(r"\main [argv argc -> 0]"), ["o c 0 0"]);
}

#[test]
fn values_that_are_equal_are_one_object() {
    // the vector written twice, and the tuple used twice
    assert_eq!(
        values(r"\v #[1 2]; \a #(v #[1 2]); \b #[a a]; \main [argv argc -> size b]"),
        ["e 1 0 @2", "o v #1 #2", "o t @0 @0", "o v @1 @1", "o c 0 1"]
    );
    // strings are written where they are used
    assert_eq!(
        values(r#"\s "ab"; \t #(s s); \main [argv argc -> length t.#0]"#),
        ["e 1 0 @0", "o t \"YWI= \"YWI=", "o c 0 1"]
    );
    // a value that is in itself forty times over is written forty times, not 2^40
    let mut src = String::from(r"\a0 #[1]; ");
    for i in 1..=40 {
        src.push_str(&format!("\\a{} #[a{} a{}]; ", i, i - 1, i - 1));
    }
    src.push_str(r"\main [argv argc -> size a40]");
    assert_eq!(values(&src).len(), 43);
}

#[test]
fn closures_and_their_environments() {
    // a word that calls itself is a closure in its own environment
    assert_eq!(
        values(r"\count [n -> if < n 1 [0] [+ 1 count - n 1]]; \main [argv argc -> count argc]"),
        ["e 1 0 @0", "o c 2 1", "o c 3 1"]
    );
    // each call of mk left an environment: they are numbered as they were made
    assert_eq!(
        values(r"\mk [n -> [+ n]]; \a mk 1; \b mk 2; \main [argv argc -> call b call a argc]"),
        ["e 1 0 @0 @1", "e 2 0 #1", "e 3 0 #2", "o c 0 2", "o c 0 3", "o c 1 1"]
    );
    // a variable that is not bound yet when main is... cannot be: main is
    // called last.  One that no closure refers to is in no environment.
    assert_eq!(values(r"\x 1; \y 2; \main [argv argc -> x]"), ["e 1 0 #1", "o c 0 1"]);
    // data, maps and cursors
    assert_eq!(
        values(
            r#"#type (opt 'a) {none | some 'a}; \m #{2 "b" 1 "a"}; \o some m; \c iter m; \rest \v \k next c;
               \main [argv argc -> \keep [o rest none]; 0]"#
        ),
        [
            "d none 0",
            "d some 1 -",
            "e 1 0 @1 @2",
            "o m #1 \"YQ== #2 \"Yg==",
            "o d 1 @0",
            "o p 1 @0",
            "o c 1 1"
        ]
    );
}

/// A variable that none of the code which is left refers to is written
/// without its value, and what only it held is not in the program.
#[test]
fn variables_that_nothing_refers_to() {
    // helper is in the environment because unused refers to it; but unused
    // cannot be called any more, so neither can helper
    let src = r"\tmp #[1 2 3]; \helper [* 2]; \n helper size tmp; \unused [x -> helper x];
                \main [argv argc -> n]";
    assert_eq!(values(src), ["e 1 0 - #6", "o c 0 1"]);
    assert_eq!(text(src).lines().filter(|line| line.starts_with('q')).count(), 2);
    // a variable that is referred to only by code which a closure that is
    // left can make
    assert_eq!(
        values(r"\k 5; \j 7; \mk [n -> [m -> + k + n m]]; \other [n -> [m -> + j + n m]];
                 \main [argv argc -> call (mk 1) 2]"),
        ["e 1 0 #5 - @0", "o c 1 1", "o c 2 1"]
    );
    // the environment of a call stays where it is among the links, with
    // the variables that are still referred to: dead, and helper with it,
    // are not
    assert_eq!(
        values(r"\helper [* 3]; \outer [n -> \inner [m -> + n m]; \dead [m -> * n helper m]; [inner 1]];
                 \f outer 10; \main [argv argc -> call f]"),
        ["e 1 0 - @1", "e 2 1 #10 @0", "o c 0 2", "o c 1 2", "o c 2 1"]
    );
    // values in a vector that is referred to are all kept, the closures
    // among them too, whether or not they are called
    assert_eq!(
        values(r"\a 1; \b 2; \fs #[[a] [b]]; \main [argv argc -> call fs.at 0]"),
        ["e 1 0 #1 #2 @2", "o c 1 1", "o c 0 1", "o v @0 @1", "o c 2 1"]
    );
    // what was only worked with before main leaves nothing: neither the
    // loop nor the closures it made
    let src = r"\lim 3; \go [n acc -> if < n 1 [acc] [go - n 1 (call [+ n] acc)]]; \t go lim 0;
                \again [go lim 0]; \main [argv argc -> t]";
    assert_eq!(values(src), ["e 1 0 - - #6", "o c 0 1"]);
    // and the program does what it did
    for (src, status) in [
        (r"\a 10; \p [a]; \q [p]; \r [q]; \s [r]; \t [* 2 a]; \main [argv argc -> s]", 10),
        (r"\mk [a -> [b -> [c -> [d -> + a d]]]]; \f call (call (mk 1) 2) 3; \g call (mk 5) 6;
           \main [argv argc -> call f 10]", 11),
    ] {
        let program = load_program(&text(src)).expect("what the compiler writes loads");
        let args = vec!["prog".to_string()];
        let ended = run_main(&program, &args, &mut "".as_bytes(), &mut Vec::new());
        assert_eq!(ended, Ok(status), "{}", src);
    }
}

/// Whatever would stop a program before main stops the compiler.
#[test]
fn what_stops_the_compiler() {
    let message = |src: &str| compile(src).err().expect("not compiled");
    assert_eq!(message(r#"print "x""#), Error::Init("only main, and what it calls, can print".to_string()));
    assert_eq!(message(r"\x read"), Error::Init("only main, and what it calls, can read".to_string()));
    assert_eq!(message(r"\x / 1 0"), Error::Init("division by zero".to_string()));
    assert_eq!(message(r#"\x fail "%d" 5"#), Error::Failed("5".to_string()));
    assert_eq!(message(r#"\x fail "%d" 5"#).to_string(), "Initialisation failed: 5");
    assert_eq!(message(r"\x / 1 0").to_string(), "Initialisation error: division by zero");
    // a fragment is not run by the compiler
    assert!(parles::compile_fragment(r#"print "x"; / 1 0"#).is_ok());
    // nor is what main does
    assert!(compile(r#"\main [argv argc -> print "x"; / 1 0]"#).is_ok());
}

/// A program whose values are not what a compiler writes is stopped, not
/// run.
#[test]
fn values_that_cannot_be() {
    let run = |values: &str| {
        let text = format!("1\n{}q 0 0 0\nq 1 0 0\nn = args\nn = call @0\nr0 = pop\nn = exit r0\n", values);
        let program = load_program(&text).map_err(|e| e.to_string())?;
        let args = vec!["prog".to_string()];
        run_main(&program, &args, &mut "".as_bytes(), &mut Vec::new()).map_err(|stop| match stop {
            Stop::Failed(message) | Stop::Fault(message) => message,
        })
    };
    // (as it is, main is a quotation that does nothing, and what is left
    // for the exit status is the arguments)
    assert_eq!(run("o c 0 0\n"), Err("expected a number, found #['prog']".to_string()));
    assert_eq!(run("o c 7 0\n"), Err("no quotation 7".to_string()));
    assert_eq!(run("o c 0 3\n"), Err("no environment 3".to_string()));
    assert_eq!(run("o t @1\no c 0 0\n"), Err("no object @1 yet".to_string()));
    assert_eq!(run("e 2 0\ne 1 0\no c 0 0\n"), Err("environment 1 is not in its place".to_string()));
    assert_eq!(run("e 1 4\no c 0 0\n"), Err("no environment 4".to_string()));
    assert_eq!(run("o d 0 #1\n"), Err("no constructor 0".to_string()));
    assert_eq!(run("o m #1\n"), Err("map: a key has no value".to_string()));
    assert_eq!(run("o p 0 #1\n"), Err("a cursor goes through a vector or a map".to_string()));
    assert_eq!(run("o v #1\n"), Err("expected a closure, found #[1]".to_string()));
    assert!(run("o x\n").unwrap_err().contains("invalid object"));
    assert!(run("o c 0\n").unwrap_err().contains("invalid object"));
    assert!(run("o v ?\n").unwrap_err().contains("invalid item"));
    assert!(run("e 1\n").unwrap_err().contains("invalid environment"));
}

/// The values, read back, are the values that were written.
#[test]
fn the_text_is_read_back() {
    let src = r#"#type (opt 'a) {none | some 'a}; \m #{2 "b" 1 "a"}; \o some m; \c iter m; \t #(o c "s" -5);
                 \f [n -> [+ n]]; \g f 3; \main [argv argc -> \keep [t g]; 0]"#;
    let compiled = compile(src).unwrap();
    assert!(!compiled.image.is_empty());
    let program = load_program(&compiled.serialize()).unwrap();
    assert_eq!(program.image, compiled.image);
    assert_eq!(program.quots, compiled.prog);
    // a fragment has none
    assert_eq!(parles::compile_fragment(src).unwrap().image, Image::default());
    // an object refers only to objects before it
    for (number, object) in compiled.image.objects.iter().enumerate() {
        let items: Vec<&Ref> = match object {
            Object::Clos(..) => Vec::new(),
            Object::Data(_, items) | Object::Tuple(items) | Object::Vector(items) | Object::Map(items) => {
                items.iter().collect()
            }
            Object::Cursor(_, over) => vec![over],
        };
        for item in items {
            assert!(!matches!(item, Ref::Obj(n) if *n >= number), "object {}", number);
        }
    }
}
