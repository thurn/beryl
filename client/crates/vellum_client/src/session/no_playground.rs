//! A build without `tools` has no card playground: it finds no card and starts no example.

use app_screens::screens::testing::playground::Card;

const NONE: &str = "This build has no playground";

pub fn find(_: &str) -> Option<String> {
    None
}

pub fn examples(_: &str) -> Result<Card, String> {
    Err(NONE.to_owned())
}

pub fn prepared(_: &str, _: &str) -> Result<vellum_session::Prepared, String> {
    Err(NONE.to_owned())
}
