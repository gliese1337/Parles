//! Prints the syntax tree of each line of standard input, or the error the parser gives for it.
//!
//! For comparing two versions of the parser: copy this file to `examples/dump.rs` in each of
//! the two source trees, build both (`cargo build --release --example dump`), and compare what
//! they print for the same input:
//!
//! ```text
//! python3 tools/fuzz/gen_soup.py 200000 7 | sort -u > soup.txt
//! old/target/release/examples/dump < soup.txt > old.txt
//! new/target/release/examples/dump < soup.txt > new.txt
//! cmp old.txt new.txt
//! ```
//!
//! (The tree is printed by recursion, so the lines must not nest deeply; gen_soup.py's do not.)

use std::io::BufRead;

fn main() {
    for line in std::io::stdin().lock().lines() {
        match parles::parser::parse(&line.unwrap()) {
            Ok(tree) => println!("{:?}", tree),
            Err(e) => println!("ERR {}", e),
        }
    }
}
