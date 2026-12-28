pub mod astronomical;
pub mod braille;
pub mod effects;
pub mod mechanical;

use serde::{Deserialize, Serialize};

use crate::incident::EvidenceLabel;
use crate::scenes::braille::{DotBuffer, RenderGlyphMode, RenderedSceneGrid, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    EventHorizon,
    Supernova,
    Andromeda,
    Eclipse,
    Singularity,
    Hourglass,
    Saturn,
    Clockwork,
    Butterfly,
    Nebula,
}

impl ThemeId {
    pub const ALL: [ThemeId; 10] = [
        ThemeId::EventHorizon,
        ThemeId::Supernova,
        ThemeId::Andromeda,
        ThemeId::Eclipse,
        ThemeId::Singularity,
        ThemeId::Hourglass,
        ThemeId::Saturn,
        ThemeId::Clockwork,
        ThemeId::Butterfly,
        ThemeId::Nebula,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeId::EventHorizon => "event-horizon",
            ThemeId::Supernova => "supernova",
            ThemeId::Andromeda => "andromeda",
            ThemeId::Eclipse => "eclipse",
            ThemeId::Singularity => "singularity",
            ThemeId::Hourglass => "hourglass",
            ThemeId::Saturn => "saturn",
            ThemeId::Clockwork => "clockwork",
            ThemeId::Butterfly => "butterfly",
            ThemeId::Nebula => "nebula",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenePalette {
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface_elevated: Rgb,
    pub border: Rgb,
    pub primary: Rgb,
    pub secondary: Rgb,
    pub highlight: Rgb,
    pub verified: Rgb,
    pub failure: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeDefinition {
    pub id: ThemeId,
    pub name: &'static str,
    pub tagline: &'static str,
    pub scrub_hint: &'static str,
    pub verify_hint: &'static str,
    pub palette: ScenePalette,
}

pub fn theme_definition(id: ThemeId) -> ThemeDefinition {
    match id {
        ThemeId::EventHorizon => ThemeDefinition {
            id,
            name: "Event Horizon",
            tagline: "Lavender black hole forms from starlight",
            scrub_hint: "Orbit reverses",
            verify_hint: "Golden ring",
            palette: ScenePalette {
                bg: Rgb::new(0x08, 0x09, 0x0f),
                surface: Rgb::new(0x0d, 0x0f, 0x18),
                surface_elevated: Rgb::new(0x12, 0x15, 0x22),
                border: Rgb::new(0x1e, 0x22, 0x36),
                primary: Rgb::new(0xb4, 0xa1, 0xff),
                secondary: Rgb::new(0x82, 0x64, 0xda),
                highlight: Rgb::new(0xe4, 0xd9, 0xff),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xd8, 0xd9, 0xf2),
                muted: Rgb::new(0x96, 0x9d, 0xbb),
            },
        },
        ThemeId::Supernova => ThemeDefinition {
            id,
            name: "Supernova",
            tagline: "Rose and amber star expels a soft expanding shell",
            scrub_hint: "Dust converges",
            verify_hint: "Bright core settles",
            palette: ScenePalette {
                bg: Rgb::new(0x0c, 0x08, 0x0b),
                surface: Rgb::new(0x14, 0x0e, 0x12),
                surface_elevated: Rgb::new(0x1d, 0x14, 0x19),
                border: Rgb::new(0x2f, 0x20, 0x29),
                primary: Rgb::new(0xf4, 0x8f, 0xb1),
                secondary: Rgb::new(0xe0, 0x92, 0x55),
                highlight: Rgb::new(0xff, 0xe0, 0xc2),
                verified: Rgb::new(0xf2, 0xc9, 0x7d),
                failure: Rgb::new(0xff, 0x6b, 0x81),
                text: Rgb::new(0xf0, 0xe4, 0xe8),
                muted: Rgb::new(0xb5, 0x9b, 0xa6),
            },
        },
        ThemeId::Andromeda => ThemeDefinition {
            id,
            name: "Andromeda",
            tagline: "Four indigo spiral arms turn into view",
            scrub_hint: "Arms unwind",
            verify_hint: "Core glows",
            palette: ScenePalette {
                bg: Rgb::new(0x07, 0x09, 0x12),
                surface: Rgb::new(0x0c, 0x10, 0x1e),
                surface_elevated: Rgb::new(0x12, 0x18, 0x2c),
                border: Rgb::new(0x1e, 0x28, 0x45),
                primary: Rgb::new(0x8c, 0xa2, 0xff),
                secondary: Rgb::new(0x52, 0x65, 0xcc),
                highlight: Rgb::new(0xd9, 0xe2, 0xff),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xdb, 0xe1, 0xf7),
                muted: Rgb::new(0x92, 0x9d, 0xc4),
            },
        },
        ThemeId::Eclipse => ThemeDefinition {
            id,
            name: "Eclipse",
            tagline: "A dark disc crosses a pearl sun",
            scrub_hint: "Shadow retreats",
            verify_hint: "Corona completes",
            palette: ScenePalette {
                bg: Rgb::new(0x08, 0x09, 0x0c),
                surface: Rgb::new(0x10, 0x12, 0x17),
                surface_elevated: Rgb::new(0x16, 0x19, 0x21),
                border: Rgb::new(0x27, 0x2c, 0x38),
                primary: Rgb::new(0xe8, 0xeb, 0xf5),
                secondary: Rgb::new(0x9e, 0xa6, 0xbc),
                highlight: Rgb::new(0xff, 0xff, 0xff),
                verified: Rgb::new(0xeb, 0xd1, 0x98),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xe6, 0xe9, 0xf2),
                muted: Rgb::new(0x9e, 0xa4, 0xb8),
            },
        },
        ThemeId::Singularity => ThemeDefinition {
            id,
            name: "Singularity",
            tagline: "Silver orbital geometry draws on black",
            scrub_hint: "Lines retract",
            verify_hint: "Paths align",
            palette: ScenePalette {
                bg: Rgb::new(0x06, 0x07, 0x0a),
                surface: Rgb::new(0x0d, 0x0e, 0x13),
                surface_elevated: Rgb::new(0x14, 0x16, 0x1d),
                border: Rgb::new(0x24, 0x27, 0x33),
                primary: Rgb::new(0xc4, 0xca, 0xd8),
                secondary: Rgb::new(0x76, 0x7e, 0x94),
                highlight: Rgb::new(0xf0, 0xf3, 0xfa),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xdf, 0xe3, 0xee),
                muted: Rgb::new(0x92, 0x99, 0xad),
            },
        },
        ThemeId::Hourglass => ThemeDefinition {
            id,
            name: "Hourglass",
            tagline: "Honey-coloured sand falls between glass bulbs",
            scrub_hint: "Sand climbs",
            verify_hint: "Final grain lands",
            palette: ScenePalette {
                bg: Rgb::new(0x0b, 0x09, 0x07),
                surface: Rgb::new(0x13, 0x10, 0x0c),
                surface_elevated: Rgb::new(0x1c, 0x17, 0x11),
                border: Rgb::new(0x30, 0x28, 0x1d),
                primary: Rgb::new(0xe8, 0xb8, 0x72),
                secondary: Rgb::new(0xa6, 0x7a, 0x42),
                highlight: Rgb::new(0xff, 0xe6, 0xb8),
                verified: Rgb::new(0xf0, 0xca, 0x7a),
                failure: Rgb::new(0xf2, 0x79, 0x7d),
                text: Rgb::new(0xef, 0xe7, 0xda),
                muted: Rgb::new(0xb3, 0xa4, 0x8d),
            },
        },
        ThemeId::Saturn => ThemeDefinition {
            id,
            name: "Saturn",
            tagline: "Bronze planet emerges behind icy rings",
            scrub_hint: "Rings reverse",
            verify_hint: "Orbit closes",
            palette: ScenePalette {
                bg: Rgb::new(0x09, 0x0a, 0x0d),
                surface: Rgb::new(0x11, 0x12, 0x18),
                surface_elevated: Rgb::new(0x18, 0x1a, 0x22),
                border: Rgb::new(0x2a, 0x2d, 0x38),
                primary: Rgb::new(0xd4, 0xa8, 0x7e),
                secondary: Rgb::new(0x9b, 0xc1, 0xd9),
                highlight: Rgb::new(0xeb, 0xf4, 0xfa),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xe6, 0xe2, 0xdc),
                muted: Rgb::new(0xa3, 0x9e, 0x99),
            },
        },
        ThemeId::Clockwork => ThemeDefinition {
            id,
            name: "Clockwork",
            tagline: "Brass escapement and two meshing gears tick",
            scrub_hint: "Gears reverse",
            verify_hint: "Pointers align",
            palette: ScenePalette {
                bg: Rgb::new(0x09, 0x08, 0x06),
                surface: Rgb::new(0x12, 0x10, 0x0c),
                surface_elevated: Rgb::new(0x1a, 0x17, 0x11),
                border: Rgb::new(0x2d, 0x27, 0x1c),
                primary: Rgb::new(0xd9, 0xae, 0x62),
                secondary: Rgb::new(0x8f, 0x6f, 0x3a),
                highlight: Rgb::new(0xf5, 0xdf, 0xad),
                verified: Rgb::new(0xee, 0xd2, 0x86),
                failure: Rgb::new(0xf2, 0x74, 0x7e),
                text: Rgb::new(0xeb, 0xe4, 0xd5),
                muted: Rgb::new(0xab, 0xa0, 0x8a),
            },
        },
        ThemeId::Butterfly => ThemeDefinition {
            id,
            name: "Butterfly",
            tagline: "Blue fragments assemble into twin wings",
            scrub_hint: "Fragments return",
            verify_hint: "Wings open",
            palette: ScenePalette {
                bg: Rgb::new(0x06, 0x0a, 0x10),
                surface: Rgb::new(0x0b, 0x12, 0x1c),
                surface_elevated: Rgb::new(0x10, 0x1a, 0x28),
                border: Rgb::new(0x1c, 0x2e, 0x45),
                primary: Rgb::new(0x73, 0xbd, 0xf5),
                secondary: Rgb::new(0x3a, 0x79, 0xc2),
                highlight: Rgb::new(0xd6, 0xee, 0xff),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xd9, 0xe9, 0xf7),
                muted: Rgb::new(0x8d, 0xa6, 0xbf),
            },
        },
        ThemeId::Nebula => ThemeDefinition {
            id,
            name: "Nebula",
            tagline: "Teal and violet gas clouds bloom around stars",
            scrub_hint: "Clouds contract",
            verify_hint: "Constellation appears",
            palette: ScenePalette {
                bg: Rgb::new(0x06, 0x0b, 0x0e),
                surface: Rgb::new(0x0b, 0x13, 0x18),
                surface_elevated: Rgb::new(0x10, 0x1c, 0x24),
                border: Rgb::new(0x1c, 0x30, 0x3d),
                primary: Rgb::new(0x66, 0xd1, 0xc8),
                secondary: Rgb::new(0x9d, 0x7c, 0xe8),
                highlight: Rgb::new(0xd9, 0xf7, 0xf4),
                verified: Rgb::new(0xe8, 0xc5, 0x85),
                failure: Rgb::new(0xfa, 0x78, 0x8b),
                text: Rgb::new(0xda, 0xf0, 0xf2),
                muted: Rgb::new(0x8d, 0xae, 0xb5),
            },
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneSessionState {
    Idle,
    Recording,
    Replaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastVerdict {
    None,
    VerifiedPass,
    Fail,
    Inconclusive,
}

/// Read-only projection passed to the renderer. Contains NO secrets, log text, or FS handles.
#[derive(Debug, Clone, Copy)]
pub struct SceneSignals {
    pub session_state: SceneSessionState,
    pub evidence: EvidenceLabel,
    pub scrub_progress: f64,
    pub last_verdict: LastVerdict,
    pub discarded_ratio: f64,
    pub high_contrast: bool,
    pub glyph_mode: RenderGlyphMode,
    pub splash_progress: Option<f64>,
    /// Non-verifying interactive visual pulse (`0.0..=1.0`) from click or Space.
    pub pulse: f64,
}

impl Default for SceneSignals {
    fn default() -> Self {
        Self {
            session_state: SceneSessionState::Idle,
            evidence: EvidenceLabel::Candidate,
            scrub_progress: 0.5,
            last_verdict: LastVerdict::None,
            discarded_ratio: 0.0,
            high_contrast: false,
            glyph_mode: RenderGlyphMode::Braille,
            splash_progress: None,
            pulse: 0.0,
        }
    }
}

/// Pure deterministic scene contract matching AFTERMATH.md §6.
pub trait Scene {
    fn draw(
        &self,
        cols: usize,
        rows: usize,
        time_sec: f64,
        seed: u64,
        signals: &SceneSignals,
    ) -> RenderedSceneGrid;
}

impl Scene for ThemeId {
    fn draw(
        &self,
        cols: usize,
        rows: usize,
        time_sec: f64,
        seed: u64,
        signals: &SceneSignals,
    ) -> RenderedSceneGrid {
        render_scene(*self, cols, rows, time_sec, seed, signals)
    }
}

pub fn render_scene(
    theme_id: ThemeId,
    cols: usize,
    rows: usize,
    time_sec: f64,
    seed: u64,
    signals: &SceneSignals,
) -> RenderedSceneGrid {
    let def = theme_definition(theme_id);
    let palette = if signals.high_contrast {
        ScenePalette {
            bg: Rgb::new(0, 0, 0),
            surface: Rgb::new(7, 8, 13),
            surface_elevated: Rgb::new(17, 19, 30),
            border: Rgb::new(109, 116, 150),
            primary: Rgb::new(255, 255, 255),
            secondary: Rgb::new(200, 206, 232),
            highlight: Rgb::new(255, 255, 255),
            text: Rgb::new(255, 255, 255),
            muted: Rgb::new(200, 206, 232),
            ..def.palette
        }
    } else {
        def.palette
    };

    let mut buf = DotBuffer::new(cols, rows);
    let cx = buf.dot_w as f64 * 0.50;
    let cy = buf.dot_h as f64 * 0.50;
    let min_dim = (buf.dot_w.min(buf.dot_h)) as f64;
    let r_core = min_dim * 0.185;
    let clock = time_sec + (signals.scrub_progress - 0.5) * 8.0 + signals.pulse * 0.9;

    match theme_id {
        ThemeId::EventHorizon => astronomical::draw_event_horizon(
            &mut buf, cx, cy, r_core, clock, seed, signals, &palette,
        ),
        ThemeId::Supernova => {
            astronomical::draw_supernova(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Andromeda => {
            astronomical::draw_andromeda(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Eclipse => {
            astronomical::draw_eclipse(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Singularity => {
            astronomical::draw_singularity(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Hourglass => {
            mechanical::draw_hourglass(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Saturn => {
            mechanical::draw_saturn(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Clockwork => {
            mechanical::draw_clockwork(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Butterfly => {
            mechanical::draw_butterfly(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
        ThemeId::Nebula => {
            mechanical::draw_nebula(&mut buf, cx, cy, r_core, clock, seed, signals, &palette)
        }
    }

    let shade_bg = if signals.high_contrast {
        None
    } else {
        Some(palette.bg)
    };
    buf.flush_with_bg(signals.glyph_mode, palette.primary, shade_bg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_ten_themes_are_deterministic_and_distinct() {
        let sig = SceneSignals::default();
        let mut seen = HashSet::new();
        for id in ThemeId::ALL {
            let a = render_scene(id, 44, 20, 1.25, 331, &sig);
            let b = render_scene(id, 44, 20, 1.25, 331, &sig);
            assert_eq!(
                a.to_plain_rows(),
                b.to_plain_rows(),
                "{} not deterministic",
                id.as_str()
            );
            let joined = a.to_plain_rows().join("\n");
            assert!(joined.trim().len() > 20, "{} frame blank", id.as_str());
            for ch in joined.chars() {
                if ch != '\n' && ch != ' ' {
                    let cp = ch as u32;
                    assert!((0x2800..=0x28ff).contains(&cp), "unexpected glyph U+{cp:X}");
                }
            }
            assert!(
                seen.insert(joined),
                "{} duplicated another scene geometry",
                id.as_str()
            );
        }
    }

    #[test]
    fn ascii_mode_uses_only_ramp_chars() {
        let sig = SceneSignals {
            glyph_mode: RenderGlyphMode::Ascii,
            ..Default::default()
        };
        let grid = render_scene(ThemeId::EventHorizon, 36, 16, 1.0, 331, &sig);
        for row in grid.to_plain_rows() {
            assert!(
                row.chars().all(|c| " .:-=+*#%@".contains(c)),
                "bad ascii row: {row}"
            );
        }
    }

    #[test]
    fn verified_and_failure_overlays_change_frame() {
        let base = render_scene(
            ThemeId::EventHorizon,
            44,
            20,
            1.0,
            331,
            &SceneSignals::default(),
        )
        .to_plain_rows();
        let verified = render_scene(
            ThemeId::EventHorizon,
            44,
            20,
            1.0,
            331,
            &SceneSignals {
                evidence: EvidenceLabel::VerifiedForCheck,
                last_verdict: LastVerdict::VerifiedPass,
                ..Default::default()
            },
        )
        .to_plain_rows();
        let failed = render_scene(
            ThemeId::EventHorizon,
            44,
            20,
            1.0,
            331,
            &SceneSignals {
                last_verdict: LastVerdict::Fail,
                ..Default::default()
            },
        )
        .to_plain_rows();
        assert_ne!(base, verified);
        assert_ne!(base, failed);
        assert_ne!(verified, failed);
    }

    #[test]
    fn all_themes_render_safely_at_documented_dimensions() {
        let sig = SceneSignals::default();
        for (cols, rows) in [(60, 38), (34, 18), (24, 14)] {
            for id in ThemeId::ALL {
                let grid = render_scene(id, cols, rows, 0.5, 331, &sig);
                assert_eq!(grid.cols, cols);
                assert_eq!(grid.rows, rows);
            }
        }
    }
}
