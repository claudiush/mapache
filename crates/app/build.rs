include!("../../build/version.rs");

fn main() {
    emit_version();
    embed_locales();
    emit_mapillary_token();
}

fn emit_mapillary_token() {
    let var = "MAPACHE_MAPILLARY_TOKEN";
    println!("cargo:rerun-if-env-changed={var}");
    let token: String = std::env::var(var).unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '|').collect();
    println!("cargo:rustc-env=MAPACHE_BUILT_MAPILLARY_TOKEN={token}");
}

fn embed_locales() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    println!("cargo:rerun-if-changed=locales");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "po")).collect()).unwrap_or_default();
    files.sort();
    let mut out = String::from("/// The translations: (language code of the file, its PO text).\nconst LOCALES: &[(&str, &str)] = &[\n");
    for path in files {
        let code = path.file_stem().unwrap().to_string_lossy();
        out.push_str(&format!("    ({code:?}, include_str!({:?})),\n", path.display().to_string()));
    }
    out.push_str("];\n");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs"), out).unwrap();
}
