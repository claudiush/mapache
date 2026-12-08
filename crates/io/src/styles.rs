use std::path::{Path, PathBuf};

pub const CATALOG_URL: &str = "https://josm.openstreetmap.de/styles";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalogEntry {
    pub file: String,
    pub url: String,
    pub fields: Vec<(String, String)>,
}

impl CatalogEntry {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.as_str())
    }
    pub fn get_in(&self, k: &str, lang: &str) -> Option<&str> {
        self.get(&format!("{lang}.{k}")).or_else(|| self.get(k))
    }
    pub fn title(&self, lang: &str) -> &str {
        self.get_in("title", lang).unwrap_or(&self.file)
    }
    pub fn id(&self) -> String {
        crate::url::file_slug(&self.file, &[".zip", ".mapcss"], "style")
    }
}

pub fn parse_catalog(text: &str) -> Vec<CatalogEntry> {
    let mut out: Vec<CatalogEntry> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            let (file, url) = line.split_once(';').unwrap_or((line, ""));
            out.push(CatalogEntry { file: file.trim().into(), url: url.trim().into(), fields: Vec::new() });
        } else if let (Some(e), Some((k, v))) = (out.last_mut(), line.trim().split_once(':')) {
            e.fields.push((k.trim().into(), v.trim().into()));
        }
    }
    out.retain(|e| !e.url.is_empty());
    out
}

pub fn fetch_catalog() -> Result<Vec<CatalogEntry>, String> {
    let text = crate::http::get_text(CATALOG_URL, "download failed")?;
    Ok(parse_catalog(&text))
}

pub fn install(url: &str, dir: &Path) -> Result<PathBuf, String> {
    let bytes = crate::http::get_bytes(url, 64 << 20, "download failed")?;
    install_bytes(&bytes, dir)
}

const MAX_FILE: u64 = 32 << 20;
const MAX_TOTAL: u64 = 256 << 20;
const MAX_FILES: usize = 20_000;

fn install_bytes(bytes: &[u8], dir: &Path) -> Result<PathBuf, String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if bytes.starts_with(b"PK") {
        if let Err(e) = unzip(bytes, dir) {
            let _ = std::fs::remove_dir_all(dir);
            return Err(e);
        }
    } else {
        std::fs::write(dir.join("style.mapcss"), bytes).map_err(|e| e.to_string())?;
    }
    main_file(dir).ok_or_else(|| "no MapCSS file in it".to_string())
}

fn unzip(bytes: &[u8], dir: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if zip.len() > MAX_FILES {
        return Err(format!("the style has too many files ({})", zip.len()));
    }
    let mut total = 0;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = f.enclosed_name() else { continue };
        if f.is_dir() {
            continue;
        }
        let dest = dir.join(&rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
        let n = std::io::copy(&mut std::io::Read::take(f, MAX_FILE + 1), &mut out).map_err(|e| e.to_string())?;
        total += n;
        if n > MAX_FILE || total > MAX_TOTAL {
            return Err(format!("the style unpacks to too much (over {} MB in a file or {} MB in all)", MAX_FILE >> 20, MAX_TOTAL >> 20));
        }
    }
    Ok(())
}

pub fn main_file(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "mapcss") {
                found.push(p);
            }
        }
    }
    found.sort_by_key(|p| (p.components().count(), p.clone()));
    found.into_iter().next().map(|p| p.strip_prefix(dir).map(Path::to_path_buf).unwrap_or(p))
}

pub fn images(dir: &Path, main: &Path) -> Vec<(String, Vec<u8>)> {
    let base = dir.join(main).parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf());
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| ["png", "jpg", "svg"].iter().any(|e| x.eq_ignore_ascii_case(e)))
                && let (Ok(b), Ok(rel)) = (std::fs::read(&p), p.strip_prefix(&base))
                && b.len() < 2 << 20
            {
                out.push((rel.to_string_lossy().replace('\\', "/"), b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_format() {
        let c = parse_catalog("mapnik.mapcss;https://x/mapnik.mapcss\n\ttitle: Mapnik (true)\n\tes.title: Mapnik (verdadero)\n\tauthor: someone\nother.zip;https://y/o.zip\n\ttitle: Other\n");
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].title("es"), c[0].title("en"), c[0].get("author")), ("Mapnik (verdadero)", "Mapnik (true)", Some("someone")));
        assert_eq!(c[1].id(), "other");
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_style_zip_unpacks_within_limits() {
        let dir = std::env::temp_dir().join(format!("mapache-style-{}", std::process::id()));
        let ok = zip_of(&[("s/main.mapcss", b"way { width: 2; }"), ("s/icons/a.svg", b"<svg/>")]);
        assert_eq!(install_bytes(&ok, &dir).unwrap(), Path::new("s/main.mapcss"));
        assert!(dir.join("s/icons/a.svg").exists());
        let big = vec![0u8; MAX_FILE as usize + 1];
        let bomb = zip_of(&[("main.mapcss", b"node {}"), ("huge.png", &big)]);
        assert!(bomb.len() < 1 << 20);
        let e = install_bytes(&bomb, &dir).unwrap_err();
        assert!(e.contains("too much"), "{e}");
        assert!(!dir.exists(), "nothing left half unpacked");
    }
}
