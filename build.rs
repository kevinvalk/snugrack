use std::collections::BTreeMap;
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
            let code = [".rs", ".ts", ".ttf"].iter().any(|ext| name.ends_with(ext));
            if file.is_dir() || (code && !name.ends_with("_test.rs")) {
                source(&file, hash);
            }
        }
    } else {
        hash.write(path.to_str().unwrap().replace('\\', "/").as_bytes());
        hash.write(&fs::read(path).unwrap());
    }
}

fn main() {
    extract_font();
    let mut hash = DefaultHasher::new();
    for path in ["build.rs", "src", "ui/engine", "ui/files.ts", "Cargo.toml", "Cargo.lock", "package-lock.json"] {
        println!("cargo::rerun-if-changed={path}");
        source(Path::new(path), &mut hash);
    }
    println!("cargo::rustc-env=SNUGRACK_SOURCE={:016x}", hash.finish());
}

// Ship only the capital and digit outlines. The font and its parser stay on the build machine.
fn extract_font() {
    let font = ttf_parser::Face::parse(include_bytes!("src/mount/Sono-Bold.ttf"), 0).unwrap();
    let height = font.capital_height().unwrap();
    let width = font.glyph_hor_advance(font.glyph_index('M').unwrap()).unwrap();
    let mut glyphs = BTreeMap::new();
    for c in ('A'..='Z').chain('0'..='9') {
        let id = font.glyph_index(c).unwrap();
        assert_eq!(font.glyph_hor_advance(id), Some(width), "expected a monospaced font");
        let mut path = Outline::default();
        font.outline_glyph(id, &mut path).unwrap();
        glyphs.insert(c, path.0);
    }
    let out = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("sono.json");
    fs::write(out, serde_json::to_vec(&(width, height, glyphs)).unwrap()).unwrap();
}

#[derive(Default)]
struct Outline(Vec<Vec<[f32; 2]>>);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![[x, y]]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.last_mut().unwrap().push([x, y]);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let path = self.0.last_mut().unwrap();
        let [x0, y0] = *path.last().unwrap();
        for t in [0.25, 0.5, 0.75, 1.0] {
            let u = 1.0 - t;
            let at = |a, b, c| u * u * a + 2.0 * u * t * b + t * t * c;
            path.push([at(x0, x1, x), at(y0, y1, y)]);
        }
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        unreachable!("Sono only has quadratic curves")
    }

    fn close(&mut self) {}
}
