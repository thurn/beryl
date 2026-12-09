//! The player's settings: sound levels, stops, the input bindings, the graphics, the language
//! and what the app may send home (docs/vellum-3d.md,
//! "Sound" and "Choosing a tier"). The host saves them and hands them back at startup as
//! `Input::Settings`; a change made on the settings sheet arrives as a settings feature message
//! and is sent back to be saved as `Request::SaveSettings`.

pub use app_screens::settings::{
    FontScale, FpsLimit, Graphics, Locale, Named, Overrides, ReduceMotion, RenderScale, Setting,
    Settings, WindowMode, WindowSize,
};
