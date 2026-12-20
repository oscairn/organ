//! Check voicing model files the way the organ reads them (docs/models.md).
//!
//!     cargo run --release --bin voicing-check -- <voicing.json>...
//!
//! Prints each file's id and name, or what is wrong with it; exits non-zero
//! when any file is refused.

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: voicing-check <voicing.json>...");
        std::process::exit(2);
    }
    let mut refused = false;
    for f in &files {
        match oscairn_organ::model::read(std::path::Path::new(f)) {
            Ok(m) => println!("{f}: ok, {} \"{}\"", m.id, m.name),
            Err(e) => {
                eprintln!("refused: {e}");
                refused = true;
            }
        }
    }
    std::process::exit(refused as i32);
}
