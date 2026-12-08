//! Project files: the poster canvas and style, saved as readable JSON.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::canvas::PosterCanvas;
use crate::finish::Finish;
use crate::style::Style;

pub const EXTENSION: &str = "artmap";
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub canvas: PosterCanvas,
    pub style: Style,
    #[serde(default)]
    pub finish: Finish,
}

impl Project {
    pub fn new(canvas: PosterCanvas, style: Style, finish: Finish) -> Self {
        Self {
            version: VERSION,
            canvas,
            style,
            finish,
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| format!("Could not save {}: {e}", path.display()))
    }

    /// Whether two projects make the same poster, as far as a person would
    /// notice: the map centre to about 10 cm, the scale to 0.1 %, and
    /// caption lines that fill themselves in from the map not counted.
    pub fn same_poster(&self, other: &Self) -> bool {
        self.normalized() == other.normalized()
    }

    fn normalized(&self) -> Self {
        let mut p = self.clone();
        let c = &mut p.canvas;
        c.center_lat = (c.center_lat * 1e6).round();
        c.center_lon = (c.center_lon * 1e6).round();
        c.meters_per_mm = (c.meters_per_mm.max(1e-9).log2() * 1000.0).round();
        let caption = &mut p.finish.caption;
        for (auto, text) in [
            (caption.auto.title, &mut caption.title),
            (caption.auto.subtitle, &mut caption.subtitle),
            (caption.auto.detail, &mut caption.detail),
        ] {
            if auto {
                text.clear();
            }
        }
        p
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        let project: Project = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not an ArtMapper project: {e}", path.display()))?;
        if project.version > VERSION {
            return Err(format!(
                "{} was saved by a newer ArtMapper (format {}).",
                path.display(),
                project.version
            ));
        }
        Ok(project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::CaptionPlacement;
    use crate::style::Preset;

    #[test]
    fn saves_and_loads_a_project() {
        let mut canvas = PosterCanvas::new(44.98, -93.17);
        canvas.caption = CaptionPlacement::OnMap;
        canvas.rotate_paper();
        let mut finish = Finish::default();
        finish.caption.title = "SAINT PAUL".into();
        let project = Project::new(canvas, Preset::Night.style(), finish);

        let path =
            std::env::temp_dir().join(format!("artmapper-test-{}.artmap", std::process::id()));
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded, project);
    }

    #[test]
    fn only_noticeable_changes_count() {
        let project = Project::new(
            PosterCanvas::new(44.98, -93.17),
            Style::classic(),
            Finish::default(),
        );
        let mut same = project.clone();
        same.canvas.center_lat += 1e-8;
        same.canvas.meters_per_mm *= 1.0001;
        // Filled in from the map, not typed.
        same.finish.caption.title = "MINNEAPOLIS".into();
        assert!(project.same_poster(&same));

        let mut moved = project.clone();
        moved.canvas.center_lat += 0.001;
        assert!(!project.same_poster(&moved));
        let mut typed = project.clone();
        typed.finish.caption.auto.title = false;
        typed.finish.caption.title = "HOME".into();
        assert!(!project.same_poster(&typed));
        let mut styled = project.clone();
        styled.style = Preset::Night.style();
        assert!(!project.same_poster(&styled));
    }

    #[test]
    fn rejects_files_from_newer_versions() {
        let mut project = Project::new(
            PosterCanvas::new(0.0, 0.0),
            Style::classic(),
            Finish::default(),
        );
        project.version = VERSION + 1;
        let path =
            std::env::temp_dir().join(format!("artmapper-newer-{}.artmap", std::process::id()));
        project.save(&path).unwrap();
        let result = Project::load(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_err());
    }
}
