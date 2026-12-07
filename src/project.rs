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
