//! The Graphics tab: the quality level, the frame limit, the window, the text's size, motion,
//! the colourblind marks and the frame rate monitor.

use super::super::{Info, Inputs, State};
use super::{choice, choices, compact, explained, small, switch};
use crate::settings::{FontScale, FpsLimit, Graphics, ReduceMotion, RenderScale, Setting};
use crate::settings::{WindowMode, WindowSize};
use game_table::words::Words;
use kit_ui::element::Element;
use vellum_messages::{Arg, Msg};

/// The tab's rows, in the order of the settings list. A phone's app always fills its screen at
/// the display's rate, so a phone shows no frame limit, window mode or resolution.
pub(super) fn rows(state: &State, input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let words = &input.words;
    let said = |message: Msg| words.format(&message);
    let mut rows = quality(words, state, settings.graphics);
    if !compact(input) {
        let label = &said(Msg::screen_fps_limit());
        rows.push(choices(
            label,
            FpsLimit::ALL.iter().map(|&limit| {
                let value = said(limit_label(limit));
                choice(
                    label,
                    &value,
                    limit == settings.fps_limit,
                    Setting::FpsLimit(limit),
                )
            }),
        ));
        let label = &said(Msg::screen_full_screen());
        rows.push(choices(
            label,
            WindowMode::ALL.iter().map(|&mode| {
                let value = said(match mode {
                    WindowMode::Fullscreen => Msg::screen_window_fullscreen(),
                    WindowMode::Windowed => Msg::screen_window_windowed(),
                });
                choice(
                    label,
                    &value,
                    mode == settings.window_mode,
                    Setting::WindowMode(mode),
                )
            }),
        ));
        rows.push(explained(
            state,
            Info::Resolution,
            &said(Msg::screen_resolution()),
            resolution(input),
        ));
    }
    let label = &said(Msg::screen_font_scale());
    rows.push(choices(
        label,
        FontScale::ALL.iter().map(|&scale| {
            let value = percent(words, scale.percent());
            choice(
                label,
                &value,
                scale == settings.font_scale,
                Setting::FontScale(scale),
            )
        }),
    ));
    let label = &said(Msg::screen_reduce_motion());
    rows.push(explained(
        state,
        Info::ReduceMotion,
        label,
        choices(
            label,
            ReduceMotion::ALL.iter().map(|&motion| {
                let value = said(motion_label(motion));
                let chosen = motion == settings.reduce_motion;
                choice(label, &value, chosen, Setting::ReduceMotion(motion))
            }),
        ),
    ));
    rows.push(explained(
        state,
        Info::Colourblind,
        &said(Msg::screen_colourblind_indicators()),
        switch(
            words,
            &said(Msg::screen_colourblind_indicators()),
            settings.colourblind,
            Setting::Colourblind,
        ),
    ));
    rows.push(switch(
        words,
        &said(Msg::screen_fps_monitor()),
        settings.fps_monitor,
        Setting::FpsMonitor,
    ));
    rows
}

/// The quality level: one button for each way the visual tier is chosen, with a note under
/// them when the host's renderer cannot draw Enhanced.
fn quality(words: &Words, state: &State, chosen: Graphics) -> Vec<Element> {
    let said = |message: Msg| words.format(&message);
    let label = &said(Msg::screen_quality_level());
    let available = !state.enhanced_unavailable;
    let options = Graphics::ALL.iter().map(|&graphics| {
        let value = said(quality_label(graphics));
        let element = choice(
            label,
            &value,
            graphics == chosen,
            Setting::Graphics(graphics),
        );
        if graphics == Graphics::Enhanced {
            element.enabled(available)
        } else {
            element
        }
    });
    let mut rows = vec![explained(
        state,
        Info::Quality,
        label,
        choices(label, options),
    )];
    if !available {
        rows.push(small(&said(Msg::screen_enhanced_unavailable())));
    }
    rows
}

/// The resolution's values, which depend on the window mode: in full screen, the share of the
/// display's pixels drawn; in a window, the listed sizes and the window's size now when it is
/// none of them. Each is a field of its own, so changing the mode loses neither.
fn resolution(input: &Inputs) -> Element {
    let words = &input.words;
    let label = &words.format(&Msg::screen_resolution());
    let settings = input.settings;
    if settings.window_mode == WindowMode::Fullscreen {
        return choices(
            label,
            RenderScale::ALL.iter().map(|&scale| {
                let value = percent(words, scale.percent());
                choice(
                    label,
                    &value,
                    scale == settings.render_scale,
                    Setting::RenderScale(scale),
                )
            }),
        );
    }
    choices(
        label,
        window_sizes(input).into_iter().map(|size| {
            let value = words.format(&size_label(size));
            choice(
                label,
                &value,
                size == settings.window_size,
                Setting::WindowSize(size),
            )
        }),
    )
}

/// A share written as `100%`. The number is passed as text so that it is not given a
/// thousands separator.
pub(super) fn percent(words: &Words, percent: u32) -> String {
    words.format(&Msg::screen_percent(Arg::Text(percent.to_string())))
}

pub(super) fn limit_label(limit: FpsLimit) -> Msg {
    match limit {
        FpsLimit::Display => Msg::screen_fps_display(),
        FpsLimit::Sixty => Msg::screen_fps_sixty(),
        FpsLimit::Thirty => Msg::screen_fps_thirty(),
    }
}

pub(super) fn motion_label(motion: ReduceMotion) -> Msg {
    match motion {
        ReduceMotion::System => Msg::screen_motion_system(),
        ReduceMotion::On => Msg::screen_on(),
        ReduceMotion::Off => Msg::screen_off(),
    }
}

pub(super) fn quality_label(graphics: Graphics) -> Msg {
    match graphics {
        Graphics::Automatic => Msg::screen_quality_automatic(),
        Graphics::Baseline => Msg::screen_quality_baseline(),
        Graphics::Enhanced => Msg::screen_quality_enhanced(),
    }
}

pub(super) fn window_sizes(input: &Inputs) -> Vec<WindowSize> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's size in points is a small positive number"
    )]
    let now = {
        let size = input.window.size;
        WindowSize::of(size.width.round() as u32, size.height.round() as u32)
    };
    let settings = input.settings;
    let mut sizes = WindowSize::PRESETS.to_vec();
    for extra in [settings.window_size, now] {
        if !sizes.contains(&extra) {
            sizes.push(extra);
        }
    }
    sizes
}

pub(super) fn size_label(size: WindowSize) -> Msg {
    let (width, height) = size.size();
    Msg::screen_window_size(Arg::Text(width.to_string()), Arg::Text(height.to_string()))
}
