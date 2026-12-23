//! NPC personality editing panel — trait sliders, mood display, compatibility.

use crate::personality::{ALL_LEVELS, NpcPersonality};
use bhava::traits::{TraitGroup, TraitKind, TraitLevel};

/// Group metadata for display.
struct TraitGroupInfo {
    group: TraitGroup,
    label: &'static str,
    traits: &'static [TraitKind],
}

const GROUPS: &[TraitGroupInfo] = &[
    TraitGroupInfo {
        group: TraitGroup::Social,
        label: "Social",
        traits: &[
            TraitKind::Warmth,
            TraitKind::Empathy,
            TraitKind::Humor,
            TraitKind::Patience,
        ],
    },
    TraitGroupInfo {
        group: TraitGroup::Cognitive,
        label: "Cognitive",
        traits: &[
            TraitKind::Curiosity,
            TraitKind::Creativity,
            TraitKind::Confidence,
            TraitKind::Skepticism,
        ],
    },
    TraitGroupInfo {
        group: TraitGroup::Behavioral,
        label: "Behavioral",
        traits: &[
            TraitKind::Formality,
            TraitKind::Verbosity,
            TraitKind::Directness,
            TraitKind::RiskTolerance,
        ],
    },
    TraitGroupInfo {
        group: TraitGroup::Professional,
        label: "Professional",
        traits: &[
            TraitKind::Autonomy,
            TraitKind::Pedagogy,
            TraitKind::Precision,
        ],
    },
];

/// Convert TraitLevel to slider index (0-4).
#[must_use]
fn level_to_index(level: TraitLevel) -> usize {
    match level {
        TraitLevel::Lowest => 0,
        TraitLevel::Low => 1,
        TraitLevel::Balanced => 2,
        TraitLevel::High => 3,
        TraitLevel::Highest => 4,
    }
}

/// Convert slider index to TraitLevel.
#[must_use]
fn index_to_level(index: usize) -> TraitLevel {
    ALL_LEVELS[index.min(4)]
}

/// Label for a TraitLevel.
#[must_use]
fn level_label(level: TraitLevel) -> &'static str {
    match level {
        TraitLevel::Lowest => "Lowest",
        TraitLevel::Low => "Low",
        TraitLevel::Balanced => "Balanced",
        TraitLevel::High => "High",
        TraitLevel::Highest => "Highest",
    }
}

/// Color for a TraitLevel.
#[must_use]
fn level_color(level: TraitLevel) -> egui::Color32 {
    match level {
        TraitLevel::Lowest => egui::Color32::from_rgb(180, 60, 60),
        TraitLevel::Low => egui::Color32::from_rgb(200, 140, 80),
        TraitLevel::Balanced => egui::Color32::from_rgb(150, 150, 150),
        TraitLevel::High => egui::Color32::from_rgb(80, 160, 200),
        TraitLevel::Highest => egui::Color32::from_rgb(60, 180, 100),
    }
}

/// Display name for a TraitKind.
#[must_use]
fn trait_label(kind: TraitKind) -> &'static str {
    match kind {
        TraitKind::Formality => "Formality",
        TraitKind::Humor => "Humor",
        TraitKind::Verbosity => "Verbosity",
        TraitKind::Directness => "Directness",
        TraitKind::Warmth => "Warmth",
        TraitKind::Empathy => "Empathy",
        TraitKind::Patience => "Patience",
        TraitKind::Confidence => "Confidence",
        TraitKind::Creativity => "Creativity",
        TraitKind::RiskTolerance => "Risk Tolerance",
        TraitKind::Curiosity => "Curiosity",
        TraitKind::Skepticism => "Skepticism",
        TraitKind::Autonomy => "Autonomy",
        TraitKind::Pedagogy => "Pedagogy",
        TraitKind::Precision => "Precision",
        _ => "Unknown",
    }
}

/// Render the full personality editing panel.
pub fn personality_panel(ui: &mut egui::Ui, npc: &mut NpcPersonality) {
    ui.heading("Personality");
    ui.separator();

    // Summary bar
    let summary = npc.inspector_summary();
    ui.horizontal(|ui| {
        ui.label(format!("Name: {}", summary.name));
        ui.separator();
        ui.label(format!("{} active traits", summary.trait_count));
        ui.separator();
        ui.colored_label(egui::Color32::from_rgb(180, 180, 220), &summary.mood_label);
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        // Trait groups
        for group_info in GROUPS {
            trait_group_section(ui, npc, group_info);
        }

        ui.separator();

        // Mood display
        mood_section(ui, &npc.mood);
    });
}

/// Render a trait group with sliders.
fn trait_group_section(ui: &mut egui::Ui, npc: &mut NpcPersonality, group: &TraitGroupInfo) {
    let avg = npc.group_average(group.group);
    let avg_label = if avg.abs() < 0.1 {
        "neutral".to_string()
    } else {
        format!("{avg:+.1}")
    };

    // The title changes with the average; the id must not, or a slider drag
    // would lose its widget halfway.
    egui::CollapsingHeader::new(format!("{} ({})", group.label, avg_label))
        .id_salt(group.label)
        .default_open(true)
        .show(ui, |ui| {
            for &kind in group.traits {
                trait_slider(ui, npc, kind);
            }
        });
}

/// Render a single trait as a labeled slider.
fn trait_slider(ui: &mut egui::Ui, npc: &mut NpcPersonality, kind: TraitKind) {
    let current = npc.get_trait(kind);
    let mut index = level_to_index(current) as f32;

    ui.horizontal(|ui| {
        ui.label(trait_label(kind));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // The slider comes first, at the right edge: next to a label it would
            // move whenever the level changes, and the pointer change it back.
            ui.add(
                egui::Slider::new(&mut index, 0.0..=4.0)
                    .step_by(1.0)
                    .show_value(false),
            );
            ui.colored_label(level_color(current), level_label(current));
        });
    });

    let new_level = index_to_level(index.round() as usize);
    if new_level != current {
        npc.set_trait(kind, new_level);
        tracing::debug!(?kind, ?new_level, "trait changed");
    }
}

/// Render the mood vector display.
fn mood_section(ui: &mut egui::Ui, mood: &bhava::mood::MoodVector) {
    egui::CollapsingHeader::new("Mood")
        .default_open(true)
        .show(ui, |ui| {
            mood_bar(ui, "Joy", mood.joy, egui::Color32::from_rgb(240, 200, 60));
            mood_bar(
                ui,
                "Arousal",
                mood.arousal,
                egui::Color32::from_rgb(220, 100, 60),
            );
            mood_bar(
                ui,
                "Dominance",
                mood.dominance,
                egui::Color32::from_rgb(100, 80, 200),
            );
            mood_bar(
                ui,
                "Trust",
                mood.trust,
                egui::Color32::from_rgb(60, 180, 120),
            );
            mood_bar(
                ui,
                "Interest",
                mood.interest,
                egui::Color32::from_rgb(80, 160, 220),
            );
            mood_bar(
                ui,
                "Frustration",
                mood.frustration,
                egui::Color32::from_rgb(200, 60, 60),
            );
        });
}

/// Render a horizontal mood bar (-1.0 to 1.0).
fn mood_bar(ui: &mut egui::Ui, label: &str, value: f32, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(format!("{label:>12}"));

        let width = 120.0;
        let height = 12.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let painter = ui.painter_at(rect);

        // Background
        painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(40, 40, 45));

        // Center line
        let center_x = rect.center().x;
        painter.line_segment(
            [
                egui::pos2(center_x, rect.top()),
                egui::pos2(center_x, rect.bottom()),
            ],
            egui::Stroke::new(0.5, egui::Color32::from_rgb(80, 80, 80)),
        );

        // Value bar from center
        let bar_width = value.abs() * (width / 2.0);
        let bar_rect = if value >= 0.0 {
            egui::Rect::from_min_size(
                egui::pos2(center_x, rect.top()),
                egui::vec2(bar_width, height),
            )
        } else {
            egui::Rect::from_min_size(
                egui::pos2(center_x - bar_width, rect.top()),
                egui::vec2(bar_width, height),
            )
        };
        painter.rect_filled(bar_rect, 1.0, color);

        // Value text
        ui.label(format!("{value:+.2}"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personality::ALL_TRAITS;

    #[test]
    fn level_to_index_roundtrip() {
        for (i, &level) in ALL_LEVELS.iter().enumerate() {
            assert_eq!(level_to_index(level), i);
            assert_eq!(index_to_level(i), level);
        }
    }

    #[test]
    fn all_traits_have_labels() {
        for kind in ALL_TRAITS {
            let label = trait_label(kind);
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn all_levels_have_labels() {
        for level in ALL_LEVELS {
            let label = level_label(level);
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn groups_cover_all_traits() {
        let mut covered = std::collections::HashSet::new();
        for group in GROUPS {
            for &kind in group.traits {
                covered.insert(kind);
            }
        }
        assert_eq!(covered.len(), 15);
    }

    #[test]
    fn a_held_slider_keeps_its_level() {
        let ctx = egui::Context::default();
        let mut npc = NpcPersonality::new("NPC");
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut slider = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| ui.set_width(400.0));
                trait_slider(ui, &mut npc, TraitKind::Warmth);
                slider = ui.min_rect();
            });
            output.textures_delta.clear();
            (slider, npc.get_trait(TraitKind::Warmth))
        };
        frame(vec![]);
        let (row, _) = frame(vec![]);
        let y = row.bottom() - 9.0;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        let mut levels = std::collections::HashSet::new();
        for x in (row.left() as i32 + 180..row.right() as i32).step_by(3) {
            let pos = egui::pos2(x as f32, y);
            frame(vec![egui::Event::PointerMoved(pos)]);
            frame(vec![button(pos, true)]);
            frame(vec![]);
            let (_, level) = frame(vec![]);
            for _ in 0..4 {
                assert_eq!(frame(vec![]).1, level, "pointer held at {x}");
            }
            frame(vec![button(pos, false)]);
            levels.insert(level_to_index(level));
        }
        assert_eq!(levels.len(), 5, "every level can be reached: {levels:?}");
    }

    #[test]
    fn index_to_level_clamps() {
        assert_eq!(index_to_level(999), TraitLevel::Highest);
    }

    #[test]
    fn level_colors_distinct() {
        let colors: Vec<_> = ALL_LEVELS.iter().map(|&l| level_color(l)).collect();
        for i in 0..colors.len() {
            for j in (i + 1)..colors.len() {
                assert_ne!(colors[i], colors[j]);
            }
        }
    }
}
