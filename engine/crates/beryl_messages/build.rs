//! Generates the message ids, the argument names and the typed constructors on `Msg` from the
//! English Fluent files, `data/words/en-US/*.ftl`, into `OUT_DIR/messages.rs`. The files are
//! read with a small scanner (`build/scan.rs`) rather than a Fluent parser, so that this crate
//! has no build dependencies to list in the workspace hack.

#[path = "build/generate.rs"]
mod generate;
#[path = "build/scan.rs"]
mod scan;

use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets it"));
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets it"));
    let words = manifest.join("../../../data/words/en-US");
    println!("cargo:rerun-if-changed={}", words.display());
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&words)
        .unwrap_or_else(|error| panic!("list {}: {error}", words.display()))
        .map(|entry| entry.expect("read a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ftl"))
        .collect();
    paths.sort();
    let mut files = Vec::new();
    let mut messages = Vec::new();
    for path in &paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = path
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        messages.extend(scan::scan(&name, &text).unwrap_or_else(|error| panic!("{error}")));
        files.push(name);
    }
    let constructors = scan::constructors(&messages).unwrap_or_else(|error| panic!("{error}"));
    let mut arg_names: Vec<String> = Vec::new();
    for message in &messages {
        let patterns = message
            .value
            .iter()
            .chain(message.attributes.iter().map(|(_, p)| p));
        for name in patterns.flat_map(|pattern| &pattern.vars) {
            if !arg_names.contains(name) {
                arg_names.push(name.clone());
            }
        }
    }
    arg_names.sort();
    let rust =
        generate::rust(&files, &constructors, &arg_names).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(out_dir.join("messages.rs"), rust).expect("write messages.rs");
}
