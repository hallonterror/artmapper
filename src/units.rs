//! Metric or imperial units for everything the panel shows. Projects are
//! always stored in millimetres; only what is shown and typed changes.
//!
//! The choice is an app setting kept in `settings.json`, and for the
//! current frame in the egui context, so any control can read it.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use eframe::egui;
use serde::{Deserialize, Serialize};

pub const MM_PER_IN: f64 = 25.4;
const MM_PER_PT: f64 = MM_PER_IN / 72.0;
const M_PER_FT: f64 = 0.3048;
const M_PER_MI: f64 = 1609.344;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

/// A unit to show lengths in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub mm: f64,
    pub suffix: &'static str,
    pub decimals: usize,
}

const CM: Unit = Unit {
    mm: 10.0,
    suffix: "cm",
    decimals: 1,
};
const MM: Unit = Unit {
    mm: 1.0,
    suffix: "mm",
    decimals: 0,
};
const LINE_MM: Unit = Unit {
    mm: 1.0,
    suffix: "mm",
    decimals: 2,
};
const IN: Unit = Unit {
    mm: MM_PER_IN,
    suffix: "in",
    decimals: 2,
};
const PT: Unit = Unit {
    mm: MM_PER_PT,
    suffix: "pt",
    decimals: 2,
};

/// Common poster and paper sizes, portrait (width ≤ height), in millimetres.
const METRIC_PAPER: &[(&str, f64, f64)] = &[
    ("30 × 40 cm", 300.0, 400.0),
    ("40 × 50 cm", 400.0, 500.0),
    ("50 × 70 cm", 500.0, 700.0),
    ("70 × 100 cm", 700.0, 1000.0),
    ("50 × 50 cm", 500.0, 500.0),
    ("A4", 210.0, 297.0),
    ("A3", 297.0, 420.0),
    ("A2", 420.0, 594.0),
    ("A1", 594.0, 841.0),
];

/// Common US frame and paper sizes, in millimetres.
const IMPERIAL_PAPER: &[(&str, f64, f64)] = &[
    ("8 × 10 in", 8.0 * MM_PER_IN, 10.0 * MM_PER_IN),
    ("11 × 14 in", 11.0 * MM_PER_IN, 14.0 * MM_PER_IN),
    ("12 × 16 in", 12.0 * MM_PER_IN, 16.0 * MM_PER_IN),
    ("16 × 20 in", 16.0 * MM_PER_IN, 20.0 * MM_PER_IN),
    ("18 × 24 in", 18.0 * MM_PER_IN, 24.0 * MM_PER_IN),
    ("24 × 36 in", 24.0 * MM_PER_IN, 36.0 * MM_PER_IN),
    ("20 × 20 in", 20.0 * MM_PER_IN, 20.0 * MM_PER_IN),
    ("Letter", 8.5 * MM_PER_IN, 11.0 * MM_PER_IN),
    ("Tabloid", 11.0 * MM_PER_IN, 17.0 * MM_PER_IN),
];

impl Units {
    pub const ALL: [(Self, &'static str); 2] =
        [(Units::Metric, "Metric"), (Units::Imperial, "Imperial")];

    pub fn paper_presets(self) -> &'static [(&'static str, f64, f64)] {
        match self {
            Units::Metric => METRIC_PAPER,
            Units::Imperial => IMPERIAL_PAPER,
        }
    }

    /// Paper sizes and printed text: centimetres or inches.
    pub fn paper(self) -> Unit {
        match self {
            Units::Metric => CM,
            Units::Imperial => IN,
        }
    }

    /// Margins: millimetres or inches.
    pub fn margin(self) -> Unit {
        match self {
            Units::Metric => MM,
            Units::Imperial => IN,
        }
    }

    /// Line widths: millimetres or points.
    pub fn line(self) -> Unit {
        match self {
            Units::Metric => LINE_MM,
            Units::Imperial => PT,
        }
    }

    /// A distance on the ground: metres or kilometres, feet or miles.
    pub fn ground(self, meters: f64) -> String {
        match self {
            Units::Metric if meters < 1000.0 => format!("{} m", round_to(meters, 0)),
            Units::Metric => format!("{} km", round_to(meters / 1000.0, 1)),
            Units::Imperial if meters < M_PER_MI / 2.0 => {
                format!("{} ft", round_to(meters / M_PER_FT, 0))
            }
            Units::Imperial => format!("{} mi", round_to(meters / M_PER_MI, 1)),
        }
    }

    /// What one paper unit (cm or in) is on the ground at this scale.
    pub fn scale_line(self, meters_per_mm: f64) -> String {
        let unit = self.paper();
        format!(
            "1 {} = {}",
            unit.suffix,
            self.ground(meters_per_mm * unit.mm)
        )
    }

    /// The current choice, as set for this frame by [`Units::publish`].
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(id())).unwrap_or_default()
    }

    /// Makes the choice readable by every control this frame.
    pub fn publish(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(id(), self));
    }
}

fn id() -> egui::Id {
    egui::Id::unique("artmapper-units")
}

impl Unit {
    /// `mm` in this unit, with its suffix: "30.1 cm".
    pub fn format(self, mm: f64) -> String {
        format!("{} {}", round_to(mm / self.mm, self.decimals), self.suffix)
    }

    /// A field that edits a length in millimetres, shown in this unit.
    /// `range` and `speed` are in this unit.
    pub fn drag_value<'a>(
        self,
        mm: &'a mut f64,
        range: RangeInclusive<f64>,
        speed: f64,
    ) -> egui::DragValue<'a> {
        egui::DragValue::from_get_set(move |v| {
            if let Some(v) = v {
                *mm = v * self.mm;
            }
            *mm / self.mm
        })
        .range(range)
        .speed(speed)
        .max_decimals(self.decimals)
        .suffix(format!(" {}", self.suffix))
    }
}

/// Rounded to `decimals`, dropping a trailing ".0", with thin spaces between
/// thousands: 41234.6 → "41 235".
fn round_to(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let text = if decimals > 0 {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    };
    let (whole, fraction) = text
        .split_once('.')
        .map_or((&*text, None), |(w, f)| (w, Some(f)));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('\u{2009}');
        }
        grouped.push(ch);
    }
    match fraction {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

/// App settings that outlive a project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub units: Units,
}

impl Settings {
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "ArtMapper")
            .map(|dirs| dirs.config_dir().join("settings.json"))
    }

    /// The saved settings, or the defaults if there are none.
    pub fn load() -> Self {
        Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_show_in_the_chosen_unit() {
        assert_eq!(Units::Metric.paper().format(301.0), "30.1 cm");
        assert_eq!(Units::Metric.paper().format(500.0), "50 cm");
        assert_eq!(Units::Imperial.paper().format(457.2), "18 in");
        assert_eq!(Units::Imperial.paper().format(300.0), "11.81 in");
        assert_eq!(Units::Imperial.line().format(0.3528), "1 pt");
        assert_eq!(Units::Metric.margin().format(20.0), "20 mm");
    }

    #[test]
    fn ground_distances_pick_a_sensible_unit() {
        assert_eq!(Units::Metric.ground(574.0), "574 m");
        assert_eq!(Units::Metric.ground(26_100.0), "26.1 km");
        assert_eq!(Units::Metric.scale_line(57.4), "1 cm = 574 m");
        assert_eq!(Units::Imperial.ground(300.0), "984 ft");
        assert_eq!(Units::Imperial.ground(16_093.44), "10 mi");
        assert_eq!(Units::Imperial.scale_line(57.4), "1 in = 0.9 mi");
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(round_to(41234.6, 0), "41\u{2009}235");
        assert_eq!(round_to(1234.56, 1), "1\u{2009}234.6");
        assert_eq!(round_to(-5.0, 1), "-5");
    }

    #[test]
    fn imperial_presets_are_whole_inches() {
        for &(name, w, h) in Units::Imperial.paper_presets() {
            assert!(w <= h, "{name}");
            let halves = w / MM_PER_IN * 2.0;
            assert!((halves - halves.round()).abs() < 1e-9, "{name}");
        }
    }

    #[test]
    fn settings_load_with_metric_by_default() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.units, Units::Metric);
        let json = serde_json::to_string(&Settings {
            units: Units::Imperial,
        })
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&json).unwrap().units,
            Units::Imperial
        );
    }
}
