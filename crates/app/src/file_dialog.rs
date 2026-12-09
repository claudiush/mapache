use std::path::PathBuf;

pub struct FileDialog(rfd::FileDialog);

impl FileDialog {
    pub fn new() -> Self {
        FileDialog(rfd::FileDialog::new())
    }

    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        FileDialog(self.0.add_filter(name, extensions))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        FileDialog(self.0.set_file_name(name))
    }

    pub fn set_title(self, title: impl Into<String>) -> Self {
        FileDialog(self.0.set_title(title))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        allowed("pick_file").then(|| self.0.pick_file()).flatten()
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        allowed("pick_folder").then(|| self.0.pick_folder()).flatten()
    }

    pub fn save_file(self) -> Option<PathBuf> {
        allowed("save_file").then(|| self.0.save_file()).flatten()
    }
}

fn allowed(what: &str) -> bool {
    if crate::debug::unattended() {
        eprintln!("scripted run: the system's file dialog ({what}) isn't opened, it would hold the app; run the action with a path instead");
        return false;
    }
    true
}
