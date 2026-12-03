//! The Graphics tab: the quality level, the frame limit, the window, the text's size, motion,
//! the colourblind marks and the frame rate monitor.

use super::super::{Inputs, State};
use super::{choice, choices, compact, small, switch};
use crate::settings::{FontScale, FpsLimit, Graphics, ReduceMotion, RenderScale, Setting};
use crate::settings::{WindowMode, WindowSize};
use kit_ui::element::Element;

/// The tab's rows, in the order of the settings list. A phone's app always fills its screen at
/// the display's rate, so a phone shows no frame limit, window mode or resolution.
pub(super) fn rows(state: &State, input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let mut rows = quality(state, settings.graphics);
    if !compact(input) {
        let label = "FPS Limit";
        rows.push(choices(
            label,
            FpsLimit::ALL.iter().map(|&limit| {
                let value = match limit {
                    FpsLimit::Display => "Display",
                    FpsLimit::Sixty => "60",
                    FpsLimit::Thirty => "30",
                };
                choice(
                    label,
                    value,
                    limit == settings.fps_limit,
                    Setting::FpsLimit(limit),
                )
            }),
        ));
        let label = "Full Screen";
        rows.push(choices(
            label,
            WindowMode::ALL.iter().map(|&mode| {
                let value = match mode {
                    WindowMode::Fullscreen => "Full screen",
                    WindowMode::Windowed => "Windowed",
                };
                choice(
                    label,
                    value,
                    mode == settings.window_mode,
                    Setting::WindowMode(mode),
                )
            }),
        ));
        rows.push(resolution(input));
    }
    let label = "Font Scale";
    rows.push(choices(
        label,
        FontScale::ALL.iter().map(|&scale| {
            let value = format!("{}%", scale.percent());
            choice(
                label,
                &value,
                scale == settings.font_scale,
                Setting::FontScale(scale),
            )
        }),
    ));
    let label = "Reduce Motion";
    rows.push(choices(
        label,
        ReduceMotion::ALL.iter().map(|&motion| {
            let value = match motion {
                ReduceMotion::System => "System",
                ReduceMotion::On => "On",
                ReduceMotion::Off => "Off",
            };
            let chosen = motion == settings.reduce_motion;
            choice(label, value, chosen, Setting::ReduceMotion(motion))
        }),
    ));
    rows.push(switch(
        "Colourblind indicators",
        settings.colourblind,
        Setting::Colourblind,
    ));
    rows.push(switch(
        "FPS monitor",
        settings.fps_monitor,
        Setting::FpsMonitor,
    ));
    rows
}

/// The quality level: one button for each way the visual tier is chosen, with a note under
/// them when the host's renderer cannot draw Enhanced.
fn quality(state: &State, chosen: Graphics) -> Vec<Element> {
    let label = "Quality Level";
    let available = !state.enhanced_unavailable;
    let options = Graphics::ALL.iter().map(|&graphics| {
        let value = match graphics {
            Graphics::Automatic => "Automatic",
            Graphics::Baseline => "Baseline",
            Graphics::Enhanced => "Enhanced",
        };
        let element = choice(
            label,
            value,
            graphics == chosen,
            Setting::Graphics(graphics),
        );
        if graphics == Graphics::Enhanced {
            element.enabled(available)
        } else {
            element
        }
    });
    let mut rows = vec![choices(label, options)];
    if !available {
        rows.push(small("Enhanced unavailable"));
    }
    rows
}

/// The resolution's values, which depend on the window mode: in full screen, the share of the
/// display's pixels drawn; in a window, the listed sizes and the window's size now when it is
/// none of them. Each is a field of its own, so changing the mode loses neither.
fn resolution(input: &Inputs) -> Element {
    let label = "Resolution";
    let settings = input.settings;
    if settings.window_mode == WindowMode::Fullscreen {
        return choices(
            label,
            RenderScale::ALL.iter().map(|&scale| {
                let value = format!("{}%", scale.percent());
                choice(
                    label,
                    &value,
                    scale == settings.render_scale,
                    Setting::RenderScale(scale),
                )
            }),
        );
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's size in points is a small positive number"
    )]
    let now = {
        let size = input.window.size;
        WindowSize::of(size.width.round() as u32, size.height.round() as u32)
    };
    let mut sizes = WindowSize::PRESETS.to_vec();
    for extra in [settings.window_size, now] {
        if !sizes.contains(&extra) {
            sizes.push(extra);
        }
    }
    choices(
        label,
        sizes.into_iter().map(|size| {
            let (width, height) = size.size();
            let value = format!("{width} x {height}");
            choice(
                label,
                &value,
                size == settings.window_size,
                Setting::WindowSize(size),
            )
        }),
    )
}
