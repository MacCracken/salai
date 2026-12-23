//! Animation timeline editor — keyframe editing, playback control, track display.
//!
//! Consumes soorat's `AnimationClip`, `AnimationChannel`, and `Keyframe` types.

use serde::{Deserialize, Serialize};

/// Animation editor state.
pub struct AnimationEditor {
    /// Currently loaded clip (editor's own representation).
    pub clip: Option<AnimClipState>,
    /// Playhead position in seconds.
    pub playhead: f32,
    /// Whether the animation is playing.
    pub playing: bool,
    /// Playback speed multiplier.
    pub speed: f32,
    /// Zoom level for the timeline (pixels per second).
    pub zoom: f32,
    /// Scroll offset in the timeline.
    pub scroll: f32,
}

impl Default for AnimationEditor {
    fn default() -> Self {
        Self {
            clip: None,
            playhead: 0.0,
            playing: false,
            speed: 1.0,
            zoom: 100.0,
            scroll: 0.0,
        }
    }
}

/// Editor representation of an animation clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimClipState {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<AnimTrack>,
}

/// A single animation track (one property on one target).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimTrack {
    pub target: String,
    pub property: String,
    pub keyframes: Vec<AnimKeyframe>,
}

/// Easing mode for keyframe interpolation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum EasingMode {
    /// Linear interpolation (no easing).
    #[default]
    Linear,
    /// Quadratic ease-in.
    EaseIn,
    /// Quadratic ease-out.
    EaseOut,
    /// Cubic smoothstep ease-in-out.
    EaseInOut,
    /// Cubic ease-in.
    EaseInCubic,
    /// Cubic ease-out.
    EaseOutCubic,
    /// Quintic smootherstep.
    Smooth,
}

impl EasingMode {
    /// Apply this easing function to a normalized `t` in `[0, 1]`.
    #[must_use]
    #[inline]
    pub fn apply(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::EaseIn => hisab::calc::ease_in(t),
            Self::EaseOut => hisab::calc::ease_out(t),
            Self::EaseInOut => hisab::calc::ease_in_out(t),
            Self::EaseInCubic => hisab::calc::ease_in_cubic(t),
            Self::EaseOutCubic => hisab::calc::ease_out_cubic(t),
            Self::Smooth => hisab::calc::ease_in_out_smooth(t),
        }
    }

    /// All available easing modes for UI display.
    pub const ALL: &[EasingMode] = &[
        Self::Linear,
        Self::EaseIn,
        Self::EaseOut,
        Self::EaseInOut,
        Self::EaseInCubic,
        Self::EaseOutCubic,
        Self::Smooth,
    ];

    /// Human-readable label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::EaseIn => "Ease In",
            Self::EaseOut => "Ease Out",
            Self::EaseInOut => "Ease In/Out",
            Self::EaseInCubic => "Ease In (Cubic)",
            Self::EaseOutCubic => "Ease Out (Cubic)",
            Self::Smooth => "Smooth",
        }
    }
}

/// A keyframe in the editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimKeyframe {
    pub time: f32,
    pub values: Vec<f32>,
    /// Easing mode for interpolation from this keyframe to the next.
    #[serde(default)]
    pub easing: EasingMode,
}

/// Keyframes closer together than this, in seconds, count as simultaneous.
const SAME_TIME: f32 = 1e-4;

/// Property name [`AnimationEditor::load_clip`] gives to rotation tracks.
const ROTATION: &str = "Rotation";

/// Interpolate two rotations (quaternions as x, y, z, w) along the shortest arc,
/// as soorat does during playback.
fn slerp(a: [f32; 4], b: [f32; 4], t: f32) -> Option<Vec<f32>> {
    let [a, b] = [a, b].map(hisab::Quat::from_array);
    // A zero quaternion is not a rotation and has no direction to turn towards.
    let valid = |q: hisab::Quat| q.is_finite() && q.length_squared() > f32::EPSILON;
    (valid(a) && valid(b)).then(|| a.normalize().slerp(b.normalize(), t).to_array().to_vec())
}

/// Sample a track's values at an arbitrary time using eased interpolation.
///
/// Rotation tracks turn along the shortest arc, all others are interpolated
/// per component. Returns `None` if the track has no keyframes.
#[must_use]
pub fn sample_track(track: &AnimTrack, time: f32) -> Option<Vec<f32>> {
    let keys = &track.keyframes;
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 || time <= keys[0].time || time.is_nan() {
        return Some(keys[0].values.clone());
    }
    if time >= keys[keys.len() - 1].time {
        return Some(keys[keys.len() - 1].values.clone());
    }

    // Find surrounding keyframes
    let idx = keys.partition_point(|k| k.time <= time).saturating_sub(1);
    let a = &keys[idx];
    let b = &keys[idx + 1];
    let span = b.time - a.time;
    if span < f32::EPSILON {
        return Some(a.values.clone());
    }
    let raw_t = (time - a.time) / span;
    let t = a.easing.apply(raw_t);

    if track.property == ROTATION
        && let (Ok(from), Ok(to)) = (a.values[..].try_into(), b.values[..].try_into())
        && let Some(rotation) = slerp(from, to, t)
    {
        return Some(rotation);
    }

    Some(
        a.values
            .iter()
            .zip(b.values.iter())
            .map(|(&va, &vb)| hisab::transforms::lerp_f32(va, vb, t))
            .collect(),
    )
}

impl AnimationEditor {
    /// Load a soorat AnimationClip into the editor.
    pub fn load_clip(&mut self, clip: &soorat::animation::AnimationClip) {
        let tracks = clip
            .channels
            .iter()
            .map(|ch| AnimTrack {
                target: format!("Joint {}", ch.joint_index),
                property: format!("{:?}", ch.property),
                keyframes: ch
                    .keyframes
                    .iter()
                    .map(|kf| AnimKeyframe {
                        time: kf.time,
                        values: kf.value.clone(),
                        easing: EasingMode::default(),
                    })
                    .collect(),
            })
            .collect();

        self.clip = Some(AnimClipState {
            name: clip.name.clone(),
            duration: clip.duration,
            tracks,
        });
        self.playhead = 0.0;
        self.playing = false;
        tracing::info!(name = %clip.name, duration = clip.duration, "animation clip loaded");
    }

    /// Advance the playhead by dt seconds (when playing).
    ///
    /// Loops at both ends, so a negative speed plays the clip backwards.
    pub fn tick(&mut self, dt: f32) {
        if !self.playing {
            return;
        }
        if let Some(clip) = &self.clip
            && clip.duration > 0.0
        {
            if !self.playhead.is_finite() {
                self.playhead = 0.0;
            }
            let next = self.playhead + dt * self.speed;
            if (0.0..=clip.duration).contains(&next) {
                self.playhead = next;
            } else if next.is_finite() {
                self.playhead = next.rem_euclid(clip.duration);
            }
        }
    }

    /// Add a keyframe to a track at the current playhead position.
    ///
    /// Replaces the values of a keyframe that is already there. Values that are
    /// not finite, or do not match the track's other keyframes in number, are
    /// ignored with a warning.
    pub fn add_keyframe(&mut self, track_index: usize, values: Vec<f32>) {
        if let Some(clip) = &mut self.clip
            && let Some(track) = clip.tracks.get_mut(track_index)
        {
            let time = self.playhead;
            let keys = &mut track.keyframes;
            let fits = keys.first().is_none_or(|k| k.values.len() == values.len());
            if !fits || !time.is_finite() || !values.iter().all(|v| v.is_finite()) {
                tracing::warn!(track = track_index, time, ?values, "keyframe rejected");
                return;
            }
            let next = keys.partition_point(|k| k.time <= time + SAME_TIME);
            if let Some(key) = keys[..next].last_mut()
                && key.time >= time - SAME_TIME
            {
                key.values = values;
            } else {
                keys.insert(
                    next,
                    AnimKeyframe {
                        time,
                        values,
                        easing: EasingMode::default(),
                    },
                );
            }
            tracing::debug!(track = track_index, time, "keyframe set");
        }
    }

    /// Remove a keyframe from a track by index.
    pub fn remove_keyframe(&mut self, track_index: usize, keyframe_index: usize) {
        if let Some(clip) = &mut self.clip
            && let Some(track) = clip.tracks.get_mut(track_index)
            && keyframe_index < track.keyframes.len()
        {
            track.keyframes.remove(keyframe_index);
            tracing::debug!(
                track = track_index,
                keyframe = keyframe_index,
                "keyframe removed"
            );
        }
    }
}

/// Render the animation timeline panel.
pub fn animation_panel(ui: &mut egui::Ui, editor: &mut AnimationEditor) {
    ui.heading("Animation");
    ui.separator();

    // Transport controls
    ui.horizontal(|ui| {
        if ui
            .button(if editor.playing { "Pause" } else { "Play" })
            .clicked()
        {
            editor.playing = !editor.playing;
        }
        if ui.button("Stop").clicked() {
            editor.playing = false;
            editor.playhead = 0.0;
        }
        ui.separator();
        ui.label(format!("{:.2}s", editor.playhead));
        if let Some(clip) = &editor.clip {
            ui.label(format!("/ {:.2}s", clip.duration));
        }
        ui.separator();
        ui.label("Speed:");
        ui.add(
            egui::DragValue::new(&mut editor.speed)
                .speed(0.1)
                .range(-4.0..=4.0),
        );
    });

    let Some(clip) = &editor.clip else {
        ui.label("No animation loaded");
        return;
    };

    // Playhead scrubber
    let mut playhead = editor.playhead;
    ui.add(egui::Slider::new(&mut playhead, 0.0..=clip.duration).text("Time"));
    editor.playhead = playhead;

    ui.separator();

    // Track list with keyframe indicators
    let duration = clip.duration;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for track in &clip.tracks {
            ui.horizontal(|ui| {
                ui.label(format!("{} — {}", track.target, track.property));
                ui.label(format!("({} keys)", track.keyframes.len()));
            });

            // Timeline bar for this track
            let width = ui.available_width();
            let height = 20.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(35, 35, 40));

            // Keyframe diamonds
            for kf in &track.keyframes {
                if duration > 0.0 {
                    let x = rect.left() + (kf.time / duration) * rect.width();
                    let center = egui::pos2(x, rect.center().y);
                    let size = 4.0;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            egui::pos2(center.x, center.y - size),
                            egui::pos2(center.x + size, center.y),
                            egui::pos2(center.x, center.y + size),
                            egui::pos2(center.x - size, center.y),
                        ],
                        egui::Color32::from_rgb(220, 180, 60),
                        egui::Stroke::NONE,
                    ));
                }
            }

            // Playhead line
            if duration > 0.0 {
                let px = rect.left() + (editor.playhead / duration) * rect.width();
                painter.line_segment(
                    [egui::pos2(px, rect.top()), egui::pos2(px, rect.bottom())],
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(100, 200, 255)),
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_default() {
        let e = AnimationEditor::default();
        assert!(e.clip.is_none());
        assert!(!e.playing);
        assert_eq!(e.playhead, 0.0);
        assert_eq!(e.speed, 1.0);
    }

    #[test]
    fn tick_when_not_playing() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 2.0,
                tracks: vec![],
            }),
            ..Default::default()
        };
        e.tick(0.1);
        assert_eq!(e.playhead, 0.0);
    }

    #[test]
    fn tick_advances_playhead() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 2.0,
                tracks: vec![],
            }),
            playing: true,
            ..Default::default()
        };
        e.tick(0.5);
        assert!((e.playhead - 0.5).abs() < 0.01);
    }

    #[test]
    fn tick_loops() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 1.0,
                tracks: vec![],
            }),
            playing: true,
            ..Default::default()
        };
        e.tick(1.25);
        assert!((e.playhead - 0.25).abs() < 1e-6);

        e.speed = -1.0;
        e.tick(0.5);
        assert!((e.playhead - 0.75).abs() < 1e-6, "{}", e.playhead);
    }

    #[test]
    fn tick_ignores_values_that_are_not_finite() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 1.0,
                tracks: vec![],
            }),
            playhead: 0.5,
            playing: true,
            ..Default::default()
        };
        e.tick(f32::NAN);
        e.tick(f32::INFINITY);
        assert_eq!(e.playhead, 0.5);

        e.playhead = f32::NAN;
        e.tick(0.25);
        assert_eq!(e.playhead, 0.25);
    }

    fn track(property: &str, keys: &[(f32, &[f32])]) -> AnimTrack {
        AnimTrack {
            target: "Joint 0".into(),
            property: property.into(),
            keyframes: keys
                .iter()
                .map(|&(time, values)| AnimKeyframe {
                    time,
                    values: values.to_vec(),
                    easing: EasingMode::Linear,
                })
                .collect(),
        }
    }

    #[test]
    fn rotations_turn_along_the_shortest_arc() {
        let length = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let identity: &[f32] = &[0.0, 0.0, 0.0, 1.0];

        // The same rotation with opposite signs: nothing turns.
        let same = track(ROTATION, &[(0.0, identity), (1.0, &[0.0, 0.0, 0.0, -1.0])]);
        let v = sample_track(&same, 0.5).unwrap();
        assert!((v[3].abs() - 1.0).abs() < 1e-5, "{v:?}");

        // Half of a half turn around Y is a quarter turn.
        let half_turn = track(ROTATION, &[(0.0, identity), (1.0, &[0.0, 1.0, 0.0, 0.0])]);
        let v = sample_track(&half_turn, 0.5).unwrap();
        assert!((length(&v) - 1.0).abs() < 1e-5, "{v:?}");
        assert!((v[1].abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);

        // Other properties keep their plain per-component interpolation.
        let color = track("Color", &[(0.0, identity), (1.0, &[0.0, 1.0, 0.0, 0.0])]);
        assert_eq!(sample_track(&color, 0.5).unwrap(), [0.0, 0.5, 0.0, 0.5]);
    }

    #[test]
    fn loaded_rotation_channels_are_recognized() {
        let property = soorat::animation::AnimationProperty::Rotation;
        assert_eq!(format!("{property:?}"), ROTATION);
    }

    #[test]
    fn adding_at_an_existing_key_replaces_its_values() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 2.0,
                tracks: vec![track("T", &[(0.0, &[0.0]), (1.0, &[1.0])])],
            }),
            ..Default::default()
        };
        e.clip.as_mut().unwrap().tracks[0].keyframes[0].easing = EasingMode::Smooth;

        e.add_keyframe(0, vec![7.0]);
        e.add_keyframe(0, vec![1.0, 2.0]); // wrong number of values
        e.add_keyframe(0, vec![f32::NAN]);

        let keys = &e.clip.as_ref().unwrap().tracks[0].keyframes;
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].values, [7.0]);
        assert_eq!(keys[0].easing, EasingMode::Smooth);
    }

    #[test]
    fn add_keyframe() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 2.0,
                tracks: vec![AnimTrack {
                    target: "Joint 0".into(),
                    property: "Translation".into(),
                    keyframes: vec![],
                }],
            }),
            playhead: 0.5,
            ..Default::default()
        };
        e.add_keyframe(0, vec![1.0, 2.0, 3.0]);
        assert_eq!(e.clip.as_ref().unwrap().tracks[0].keyframes.len(), 1);
        assert_eq!(e.clip.as_ref().unwrap().tracks[0].keyframes[0].time, 0.5);
    }

    #[test]
    fn remove_keyframe() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 2.0,
                tracks: vec![AnimTrack {
                    target: "Joint 0".into(),
                    property: "Translation".into(),
                    keyframes: vec![
                        AnimKeyframe {
                            time: 0.0,
                            values: vec![0.0, 0.0, 0.0],
                            easing: EasingMode::default(),
                        },
                        AnimKeyframe {
                            time: 1.0,
                            values: vec![1.0, 1.0, 1.0],
                            easing: EasingMode::default(),
                        },
                    ],
                }],
            }),
            ..Default::default()
        };
        e.remove_keyframe(0, 0);
        assert_eq!(e.clip.as_ref().unwrap().tracks[0].keyframes.len(), 1);
        assert_eq!(e.clip.as_ref().unwrap().tracks[0].keyframes[0].time, 1.0);
    }

    #[test]
    fn add_keyframe_maintains_sort() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 3.0,
                tracks: vec![AnimTrack {
                    target: "J0".into(),
                    property: "T".into(),
                    keyframes: vec![
                        AnimKeyframe {
                            time: 0.0,
                            values: vec![0.0],
                            easing: EasingMode::default(),
                        },
                        AnimKeyframe {
                            time: 2.0,
                            values: vec![2.0],
                            easing: EasingMode::default(),
                        },
                    ],
                }],
            }),
            playhead: 1.0,
            ..Default::default()
        };
        e.add_keyframe(0, vec![1.0]);
        let times: Vec<f32> = e.clip.as_ref().unwrap().tracks[0]
            .keyframes
            .iter()
            .map(|k| k.time)
            .collect();
        assert_eq!(times, vec![0.0, 1.0, 2.0]);
    }

    #[test]
    fn speed_multiplier() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "test".into(),
                duration: 10.0,
                tracks: vec![],
            }),
            playing: true,
            speed: 2.0,
            ..Default::default()
        };
        e.tick(0.5);
        assert!((e.playhead - 1.0).abs() < 0.01);
    }

    #[test]
    fn tick_zero_duration_no_panic() {
        let mut e = AnimationEditor {
            clip: Some(AnimClipState {
                name: "zero".into(),
                duration: 0.0,
                tracks: vec![],
            }),
            playing: true,
            ..Default::default()
        };
        e.tick(1.0);
        assert_eq!(e.playhead, 0.0);
    }

    #[test]
    fn easing_mode_labels() {
        for &mode in EasingMode::ALL {
            assert!(!mode.label().is_empty());
        }
    }

    #[test]
    fn easing_mode_apply_bounds() {
        for &mode in EasingMode::ALL {
            let at_zero = mode.apply(0.0);
            let at_one = mode.apply(1.0);
            assert!((at_zero).abs() < 0.01, "{}: f(0) = {at_zero}", mode.label());
            assert!(
                (at_one - 1.0).abs() < 0.01,
                "{}: f(1) = {at_one}",
                mode.label()
            );
        }
    }

    #[test]
    fn sample_track_linear() {
        let track = AnimTrack {
            target: "t".into(),
            property: "p".into(),
            keyframes: vec![
                AnimKeyframe {
                    time: 0.0,
                    values: vec![0.0],
                    easing: EasingMode::Linear,
                },
                AnimKeyframe {
                    time: 1.0,
                    values: vec![10.0],
                    easing: EasingMode::Linear,
                },
            ],
        };
        let v = sample_track(&track, 0.5).unwrap();
        assert!((v[0] - 5.0).abs() < 0.01);
    }

    #[test]
    fn sample_track_eased() {
        let track = AnimTrack {
            target: "t".into(),
            property: "p".into(),
            keyframes: vec![
                AnimKeyframe {
                    time: 0.0,
                    values: vec![0.0],
                    easing: EasingMode::EaseIn,
                },
                AnimKeyframe {
                    time: 1.0,
                    values: vec![10.0],
                    easing: EasingMode::Linear,
                },
            ],
        };
        // EaseIn at t=0.5 should be < 5.0 (slower start)
        let v = sample_track(&track, 0.5).unwrap();
        assert!(v[0] < 5.0);
        assert!(v[0] > 0.0);
    }

    #[test]
    fn sample_track_empty() {
        let track = AnimTrack {
            target: "t".into(),
            property: "p".into(),
            keyframes: vec![],
        };
        assert!(sample_track(&track, 0.5).is_none());
    }

    #[test]
    fn sample_track_clamp_edges() {
        let track = AnimTrack {
            target: "t".into(),
            property: "p".into(),
            keyframes: vec![
                AnimKeyframe {
                    time: 1.0,
                    values: vec![10.0],
                    easing: EasingMode::Linear,
                },
                AnimKeyframe {
                    time: 2.0,
                    values: vec![20.0],
                    easing: EasingMode::Linear,
                },
            ],
        };
        // Before first keyframe
        assert_eq!(sample_track(&track, 0.0).unwrap(), vec![10.0]);
        // After last keyframe
        assert_eq!(sample_track(&track, 5.0).unwrap(), vec![20.0]);
    }
}
