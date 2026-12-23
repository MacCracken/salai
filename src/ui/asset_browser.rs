//! Asset browser panel — lists the textures, audio files and scenes in a folder.

use std::path::{Path, PathBuf};

/// Recognized asset types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AssetKind {
    Texture,
    Audio,
    Scene,
    Unknown,
}

impl AssetKind {
    /// Classify a file by extension.
    #[must_use]
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "bmp" | "tga" | "webp" | "tiff" => AssetKind::Texture,
            "wav" | "mp3" | "ogg" | "flac" | "aiff" => AssetKind::Audio,
            "toml" => AssetKind::Scene,
            _ => AssetKind::Unknown,
        }
    }

    /// Icon/label for display.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            AssetKind::Texture => "IMG",
            AssetKind::Audio => "SND",
            AssetKind::Scene => "SCN",
            AssetKind::Unknown => "???",
        }
    }

    /// Color for the asset kind badge.
    #[must_use]
    pub fn color(self) -> egui::Color32 {
        match self {
            AssetKind::Texture => egui::Color32::from_rgb(100, 180, 100),
            AssetKind::Audio => egui::Color32::from_rgb(100, 140, 220),
            AssetKind::Scene => egui::Color32::from_rgb(220, 180, 80),
            AssetKind::Unknown => egui::Color32::GRAY,
        }
    }
}

/// A single asset entry in the browser.
#[derive(Debug, Clone)]
pub struct AssetEntry {
    /// File name (without path).
    pub name: String,
    /// Full path.
    pub path: PathBuf,
    /// Asset type.
    pub kind: AssetKind,
    /// File size in bytes.
    pub size: u64,
}

/// State for the asset browser.
#[derive(Default)]
pub struct AssetBrowser {
    /// Root directory being browsed.
    pub root: Option<PathBuf>,
    /// Scanned asset entries.
    pub entries: Vec<AssetEntry>,
    /// Currently selected asset index.
    pub selected: Option<usize>,
    /// Filter by asset kind (None = show all).
    pub filter: Option<AssetKind>,
    /// Why the last scan failed, if it did.
    pub error: Option<String>,
}

impl AssetBrowser {
    /// Scan a directory for assets.
    ///
    /// If it cannot be read, the current listing is kept and
    /// [`error`](Self::error) says why.
    pub fn scan(&mut self, dir: &Path) {
        let read_dir = match std::fs::read_dir(dir) {
            Ok(read_dir) => read_dir,
            Err(e) => {
                tracing::warn!(dir = %dir.display(), error = %e, "cannot scan asset directory");
                self.error = Some(format!("Cannot read {}: {e}", dir.display()));
                return;
            }
        };
        self.root = Some(dir.to_path_buf());
        self.entries.clear();
        self.selected = None;
        self.error = None;

        for entry in read_dir.flatten() {
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let kind = AssetKind::from_extension(ext);
            if kind == AssetKind::Unknown {
                continue;
            }
            // Unlike `entry.metadata()`, this looks at the target of a symlink.
            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            self.entries.push(AssetEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path,
                kind,
                size: metadata.len(),
            });
        }

        self.entries.sort_by(|a, b| a.name.cmp(&b.name));
        tracing::info!(
            dir = %dir.display(),
            count = self.entries.len(),
            "asset directory scanned"
        );
    }

    /// Get filtered entries.
    #[must_use]
    pub fn filtered_entries(&self) -> Vec<&AssetEntry> {
        match self.filter {
            Some(kind) => self.entries.iter().filter(|e| e.kind == kind).collect(),
            None => self.entries.iter().collect(),
        }
    }

    /// Get the currently selected asset.
    #[must_use]
    pub fn selected_asset(&self) -> Option<&AssetEntry> {
        self.selected.and_then(|i| self.entries.get(i))
    }
}

/// Format file size for display.
#[must_use]
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = "KB";
    for larger in ["MB", "GB"] {
        // From here on, one decimal would show as 1024.0 of the smaller unit.
        if size < 1023.95 {
            break;
        }
        size /= 1024.0;
        unit = larger;
    }
    format!("{size:.1} {unit}")
}

/// Render the asset browser panel.
///
/// Returns whether the user wants to open another folder: the caller has to ask
/// for it and [`scan`](AssetBrowser::scan) it, as a file dialog blocks the frame.
#[must_use]
pub fn asset_browser_panel(ui: &mut egui::Ui, browser: &mut AssetBrowser) -> bool {
    let mut open_folder = false;
    ui.heading("Assets");
    ui.separator();

    // Folder and filter buttons
    ui.horizontal(|ui| {
        open_folder = ui.button("Open Folder...").clicked();
        if let Some(root) = browser.root.clone()
            && ui.button("Refresh").clicked()
        {
            browser.scan(&root);
        }
        ui.separator();
        if ui
            .selectable_label(browser.filter.is_none(), "All")
            .clicked()
        {
            browser.filter = None;
        }
        for kind in [AssetKind::Texture, AssetKind::Audio, AssetKind::Scene] {
            if ui
                .selectable_label(browser.filter == Some(kind), kind.label())
                .clicked()
            {
                browser.filter = Some(kind);
            }
        }
    });
    ui.separator();

    if let Some(error) = &browser.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if browser.entries.is_empty() {
        ui.label(match &browser.root {
            Some(root) => format!("No assets in {}", root.display()),
            None => "No asset folder open.".to_string(),
        });
        return open_folder;
    }

    // Pre-compute filtered indices to avoid borrow conflict
    let filtered_indices: Vec<usize> = browser
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| browser.filter.is_none() || browser.filter == Some(e.kind))
        .map(|(i, _)| i)
        .collect();

    ui.label(format!("{} assets", filtered_indices.len()));

    // Details of the selected asset. Above the list, because the list takes all
    // remaining height: anything below it would make the panel grow every frame.
    if let Some(asset) = browser.selected_asset() {
        ui.label(format!(
            "{:?}, {}: {}",
            asset.kind,
            format_size(asset.size),
            asset.path.display()
        ));
        ui.separator();
    }

    let row_height = ui.spacing().interact_size.y;
    let list = egui::ScrollArea::vertical()
        .id_salt("assets")
        .auto_shrink(false);
    list.show_rows(ui, row_height, filtered_indices.len(), |ui, rows| {
        for &idx in &filtered_indices[rows] {
            let entry = &browser.entries[idx];
            ui.horizontal(|ui| {
                ui.colored_label(entry.kind.color(), entry.kind.label());
                if ui
                    .selectable_label(browser.selected == Some(idx), &entry.name)
                    .clicked()
                {
                    browser.selected = Some(idx);
                    tracing::debug!(asset = %entry.name, kind = ?entry.kind, "asset selected");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format_size(entry.size))
                            .small()
                            .color(egui::Color32::GRAY),
                    );
                });
            });
        }
    });
    open_folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_kind_from_extension() {
        assert_eq!(AssetKind::from_extension("png"), AssetKind::Texture);
        assert_eq!(AssetKind::from_extension("JPG"), AssetKind::Texture);
        assert_eq!(AssetKind::from_extension("wav"), AssetKind::Audio);
        assert_eq!(AssetKind::from_extension("toml"), AssetKind::Scene);
        assert_eq!(AssetKind::from_extension("xyz"), AssetKind::Unknown);
    }

    #[test]
    fn asset_kind_label() {
        assert_eq!(AssetKind::Texture.label(), "IMG");
        assert_eq!(AssetKind::Audio.label(), "SND");
        assert_eq!(AssetKind::Scene.label(), "SCN");
    }

    #[test]
    fn format_size_bytes() {
        assert_eq!(format_size(100), "100 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1_500_000), "1.4 MB");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1_048_575), "1.0 MB");
        assert_eq!(format_size(5 << 30), "5.0 GB");
        assert_eq!(format_size(5 << 40), "5120.0 GB");
    }

    #[test]
    fn browser_default_empty() {
        let browser = AssetBrowser::default();
        assert!(browser.entries.is_empty());
        assert!(browser.selected.is_none());
        assert!(browser.filter.is_none());
    }

    #[test]
    fn browser_scan_nonexistent() {
        let mut browser = AssetBrowser::default();
        browser.scan(Path::new("/nonexistent/dir"));
        assert!(browser.entries.is_empty());
        assert!(browser.root.is_none());
        assert!(browser.error.unwrap().contains("/nonexistent/dir"));
    }

    #[test]
    fn browser_scan_lists_assets_only() {
        let dir = std::env::temp_dir().join(format!("salai-{}-assets", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        for (name, size) in [("b.wav", 10), ("a.PNG", 2000), ("notes.txt", 5)] {
            std::fs::write(dir.join(name), vec![0; size]).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("a.PNG"), dir.join("link.png")).unwrap();

        let mut browser = AssetBrowser::default();
        browser.scan(&dir);
        let found: Vec<_> = browser
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.kind, e.size))
            .collect();
        let mut expected = vec![
            ("a.PNG", AssetKind::Texture, 2000),
            ("b.wav", AssetKind::Audio, 10),
        ];
        if cfg!(unix) {
            expected.push(("link.png", AssetKind::Texture, 2000)); // the target's size
        }
        assert_eq!(found, expected);

        // A failed scan reports the problem and keeps the listing.
        browser.scan(&dir.join("missing"));
        assert!(browser.error.is_some());
        assert_eq!(browser.root.as_deref(), Some(dir.as_path()));
        assert_eq!(browser.entries.len(), expected.len());

        browser.scan(&dir);
        assert!(browser.error.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn browser_filter() {
        let mut browser = AssetBrowser::default();
        browser.entries.push(AssetEntry {
            name: "tex.png".into(),
            path: PathBuf::from("tex.png"),
            kind: AssetKind::Texture,
            size: 1000,
        });
        browser.entries.push(AssetEntry {
            name: "snd.wav".into(),
            path: PathBuf::from("snd.wav"),
            kind: AssetKind::Audio,
            size: 2000,
        });

        assert_eq!(browser.filtered_entries().len(), 2);

        browser.filter = Some(AssetKind::Texture);
        assert_eq!(browser.filtered_entries().len(), 1);
        assert_eq!(browser.filtered_entries()[0].name, "tex.png");
    }

    #[test]
    fn browser_selected_asset() {
        let mut browser = AssetBrowser::default();
        browser.entries.push(AssetEntry {
            name: "level.toml".into(),
            path: PathBuf::from("level.toml"),
            kind: AssetKind::Scene,
            size: 500,
        });
        assert!(browser.selected_asset().is_none());

        browser.selected = Some(0);
        let asset = browser.selected_asset().unwrap();
        assert_eq!(asset.name, "level.toml");
    }
}
