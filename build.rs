use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;

// Read the working tree so local changes to the generator appear in exports before the next release.
fn source(path: &Path, hash: &mut DefaultHasher) {
    if path.is_dir() {
        let mut files: Vec<_> = fs::read_dir(path).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        for file in files {
            let name = file.file_name().unwrap().to_str().unwrap();
            if file.is_dir() || ((name.ends_with(".rs") || name.ends_with(".ts")) && !name.ends_with("_test.rs")) {
                source(&file, hash);
            }
        }
    } else {
        hash.write(path.to_str().unwrap().replace('\\', "/").as_bytes());
        hash.write(&fs::read(path).unwrap());
    }
}

fn main() {
    let mut hash = DefaultHasher::new();
    for path in ["build.rs", "src", "ui/engine", "ui/files.ts", "Cargo.toml", "Cargo.lock", "package-lock.json"] {
        println!("cargo::rerun-if-changed={path}");
        source(Path::new(path), &mut hash);
    }
    println!("cargo::rustc-env=SNUGRACK_SOURCE={:016x}", hash.finish());
}
