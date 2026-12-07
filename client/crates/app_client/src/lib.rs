//! The the client client, its commands and its replay driver.

mod client;
pub mod command;
pub mod driver;
pub mod settings;
pub mod stories;

pub use app_screens::performance::FrameRates;
pub use app_screens::screens::Screen;
pub use client::{
    Client, Config, Failure, FeatureInfo, Focus, Input, UpdateCheck, composed_features,
    registered_features,
};
pub use kit_text::text::FontError;

#[doc(hidden)]
pub mod internal_tests {
    pub use crate::client::feature_tests;
    pub use crate::driver::check_tests;
}
