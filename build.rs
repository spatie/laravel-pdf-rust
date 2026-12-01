//! Discover guide examples recursively so they run alongside README doctests.

use std::{
    env,
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
};

fn markdown_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            markdown_files(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=docs");
    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("missing manifest directory")?);
    let mut files = Vec::new();
    markdown_files(&root.join("docs"), &mut files)?;
    files.sort();

    let mut source = String::new();
    for (index, path) in files.iter().enumerate() {
        writeln!(
            source,
            "#[doc = include_str!({:?})] mod guide_{index} {{}}",
            path.to_str().ok_or("non-UTF-8 guide path")?
        )?;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing output directory")?);
    fs::write(output.join("doc_examples.rs"), source)?;
    Ok(())
}
