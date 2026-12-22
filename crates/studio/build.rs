//! Puts the built web page (web/dist) inside the binary, so it runs from anywhere.
use std::{env, fs, path::Path};

fn main() {
    let dist = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../web/dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    let mut code = String::new();
    let index = dist.join("index.html");
    code += &match index.is_file() {
        true => format!("pub static INDEX: Option<&str> = Some(include_str!({index:?}));\n"),
        false => "pub static INDEX: Option<&str> = None;\n".into(),
    };
    code += "pub static ASSETS: &[(&str, &[u8])] = &[\n";
    for file in fs::read_dir(dist.join("assets")).into_iter().flatten().flatten() {
        let name = file.file_name().into_string().expect("asset name");
        code += &format!("    ({name:?}, include_bytes!({:?})),\n", file.path());
    }
    code += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("web.rs"), code).unwrap();
}
