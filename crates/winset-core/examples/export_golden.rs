//! Cross-check helper: load a profile (Python-generated), re-export
//! it with the Rust exporter, write the result to a file. The output
//! is then verified by the Python importer in the Phase-1 check.
//!
//! Usage: cargo run -p winset-core --example export_golden -- <in.json> <out.json>

use std::path::Path;
use winset_core::profile::Profile;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (input, output) = match args.get(1..3) {
        Some(pair) => (&pair[0], &pair[1]),
        None => {
            eprintln!("usage: export_golden <in.json> <out.json>");
            std::process::exit(2);
        }
    };
    let text = std::fs::read_to_string(input).expect("read input profile");
    let profile = Profile::from_json_str(&text).expect("rust must verify+parse python profile");
    std::fs::write(Path::new(output), profile.to_json_string()).expect("write output profile");
    println!(
        "rust re-exported {} settings, checksum {}",
        profile.settings.len(),
        profile.checksum()
    );
}
