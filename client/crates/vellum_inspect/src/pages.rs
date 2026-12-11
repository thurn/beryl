//! Recordings by name, played through the test driver (docs/vellum-3d.md, "The test driver"):
//! `Page::fixture` and `Page::spec`, and `check_recording`, which runs every interface check
//! on every tick of a recording. A name is a fixture's, a card spec moment's as
//! `<card>/<moment>`, the name of a stress board or screen story, or the path of a fixture
//! file ([`crate::fixture_file`]).

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use app_client::driver::{Duration, Page, RECORDINGS, Recording, TICK};
use game_probe::story::{Body, Source};
use kit_base::data::Data;
use kit_base::data::profiles::{ProfileData, Profiles, SizeClass};
use kit_ui::input::{Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size};
use vellum_protocol::Seat;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::Side;

use crate::faults::Listed;
use crate::locale::Locale;
use crate::runner::Test;
use crate::stress::{Board, pointer_moves};
use crate::{recordings, stories};

pub use kit_base::geometry::Window;

fn profiles() -> &'static Profiles {
    &crate::data::checkout_ref()
        .expect("layout profiles")
        .profiles
}

/// The safe insets the recordings use for this size class.
#[must_use]
pub fn safe_area(size_class: SizeClass) -> Insets {
    profiles().for_size_class(size_class).test_safe_area()
}

/// An explicitly selected profile and its isolated inspection data.
#[derive(Debug)]
pub struct InspectionProfile {
    source: (&'static str, &'static str),
    data: OnceLock<Result<Arc<Data>, String>>,
}

impl PartialEq for InspectionProfile {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for InspectionProfile {}

impl InspectionProfile {
    pub(crate) fn data(&self) -> Result<&Arc<Data>, String> {
        self.data
            .get_or_init(|| {
                let incoming = crate::data::checkout_ref()?;
                let mut data = incoming.as_ref().clone();
                let (name, file) = self.source;
                // A shipped profile is selected by name; any other file is an explicit preview.
                data.profiles = if let Some(profiles) = data.profiles.selecting(name) {
                    profiles
                } else {
                    let path = crate::data::directory().join(file);
                    let text = std::fs::read_to_string(&path)
                        .map_err(|error| format!("{}: {error}", path.display()))?;
                    data.profiles.with_preview(file, &text, data.card)?
                };
                if data.profiles.for_size(Size::default()).name != name {
                    return Err(format!("{file}: expected profile name {name}"));
                }
                Ok(Arc::new(data))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    #[must_use]
    pub(crate) fn file(&self) -> &'static str {
        self.source.1
    }

    pub(crate) fn name(&self) -> &'static str {
        self.source.0
    }

    pub(crate) fn definition(&self) -> &ProfileData {
        self.data()
            .expect("validated inspection profile")
            .profiles
            .for_size(Size::default())
    }
}

pub(crate) static INSPECTION_PROFILES: [InspectionProfile; 1] = [InspectionProfile {
    source: game_table::profiles::landscape::SOURCE,
    data: OnceLock::new(),
}];

pub(crate) fn validate_inspection_profiles() -> Result<(), String> {
    INSPECTION_PROFILES
        .iter()
        .try_for_each(|profile| profile.data().map(|_| ()))
}

pub(crate) fn inspection_profile(name: &str) -> Result<&'static InspectionProfile, String> {
    let profile = INSPECTION_PROFILES
        .iter()
        .find(|profile| profile.name() == name)
        .ok_or_else(|| format!("unknown inspection profile {name:?}"))?;
    profile.data()?;
    Ok(profile)
}

/// The windows among `windows` whose layout profile can seat `seats` players: the profile
/// `chosen` for every window when one is given, or else the profile each window selects
/// from `profiles`. A profile's `seats` says how many players its table layout handles, and
/// the layout fails on a table with more, so the interface checks leave such a recording out
/// of that profile's windows.
#[must_use]
pub fn seating(
    windows: &[Window],
    seats: usize,
    chosen: Option<&ProfileData>,
    profiles: &Profiles,
) -> Vec<Window> {
    windows
        .iter()
        .filter(|window| {
            let profile = chosen.unwrap_or_else(|| profiles.for_size(window.size));
            seats <= usize::from(profile.seats)
        })
        .copied()
        .collect()
}

/// [`seating`] with the checkout's profiles, or `chosen`.
pub(crate) fn seated(
    windows: &[Window],
    seats: usize,
    chosen: Option<&'static InspectionProfile>,
) -> Vec<Window> {
    seating(
        windows,
        seats,
        chosen.map(InspectionProfile::definition),
        profiles(),
    )
}

/// Which windows of the test matrix a run of the interface tests plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Windows {
    /// Run the automatic profiles of this size class.
    Class(SizeClass),
    /// Run fixtures in the explicitly selected profile.
    Profile(&'static InspectionProfile),
    /// All automatic profiles, in the usual test order.
    All,
}

impl Windows {
    /// The windows, in the order tests are named in.
    #[must_use]
    pub fn windows(self) -> Vec<Window> {
        let classes: &[SizeClass] = match &self {
            Self::Class(class) => std::slice::from_ref(class),
            Self::All => &[SizeClass::Regular, SizeClass::Compact],
            Self::Profile(profile) => return profile.definition().test_windows().collect(),
        };
        classes
            .iter()
            .flat_map(|&class| {
                profiles()
                    .iter()
                    .filter(move |profile| profile.size_class == class)
            })
            .flat_map(ProfileData::test_windows)
            .collect()
    }
}

/// The narrowest desktop (`1440x900`) and phone (`375x647`) windows used by the pseudo-locale
/// variants.
#[must_use]
pub fn pseudo_windows() -> Vec<Window> {
    let wanted = [
        (SizeClass::Regular, 1440.0, 900.0),
        (SizeClass::Compact, 375.0, 647.0),
    ];
    wanted
        .into_iter()
        .filter_map(|(class, width, height)| {
            profiles()
                .iter()
                .filter(|profile| profile.size_class == class)
                .flat_map(ProfileData::test_windows)
                .find(|window| {
                    (window.size.width - width).abs() < 0.5
                        && (window.size.height - height).abs() < 0.5
                })
        })
        .collect()
}

/// A page for a recording found by name.
pub trait Recorded: Sized {
    /// The recording `name` (a fixture or a stress board) at its start, as `seat` sees it in
    /// the layout's usual window: 1600 by 900 on the desktop, 393 by 759 on the phone.
    ///
    /// # Panics
    ///
    /// When there is no such recording for `seat`, or it cannot be read; each says why.
    fn fixture(name: &str, seat: Side, size_class: SizeClass) -> Self;

    /// The spec moment `moment` of the card whose spec is `card` (its slug), as
    /// [`Recorded::fixture`] plays a fixture.
    ///
    /// # Panics
    ///
    /// As [`Recorded::fixture`].
    fn spec(card: &str, moment: &str, seat: Side, size_class: SizeClass) -> Self;
}

impl Recorded for Page {
    fn fixture(name: &str, seat: Side, size_class: SizeClass) -> Self {
        usual_size(size_class)
            .and_then(|size| page(name, seat, size_class, size))
            .unwrap_or_else(|why| panic!("{why}"))
    }

    fn spec(card: &str, moment: &str, seat: Side, size_class: SizeClass) -> Self {
        Self::fixture(&format!("{card}/{moment}"), seat, size_class)
    }
}

/// The recording `name` at its start, as `seat` sees it in a window of `size`, with the
/// layout's [`safe_area`].
///
/// # Errors
///
/// When there is no such recording for `seat`, or it cannot be read.
pub fn page(name: &str, seat: Side, size_class: SizeClass, size: Size) -> Result<Page, String> {
    page_with_profile(
        name,
        seat,
        size,
        1.0,
        Some(size_class),
        None,
        Locale::English,
    )
}

/// Opens a page for a corpus scan. Its decoded recording is released when the page drops.
///
/// # Errors
///
/// When the recording or its layout cannot be opened.
pub fn uncached_page(
    name: &str,
    seat: Side,
    size_class: SizeClass,
    size: Size,
) -> Result<Page, String> {
    let (data, window) = scene_window(size, 1.0, Some(size_class), None)?;
    let recording = uncached_recording(name, seat)?;
    page_with_messages(name, recording, seat, data, window, None, Locale::English)
}

pub(crate) fn page_with_profile(
    name: &str,
    seat: Side,
    size: Size,
    scale: f32,
    size_class: Option<SizeClass>,
    profile: Option<&InspectionProfile>,
    locale: Locale,
) -> Result<Page, String> {
    let (data, window) = scene_window(size, scale, size_class, profile)?;
    let mut page = page_with_messages(
        name,
        recording(name, seat)?,
        seat,
        data,
        window,
        None,
        locale,
    )?;
    if seat == Side::YOU
        && let Some(locator) = client_end_presses()?.get(name)
    {
        set_end_press(&mut page, locator, locale)?;
    }
    Ok(page)
}

pub(crate) fn set_end_press(page: &mut Page, locator: &str, locale: Locale) -> Result<(), String> {
    let translated = locale.translate_locator(locator);
    if translated != locator && page.set_end_press(&translated).is_ok() {
        return Ok(());
    }
    page.set_end_press(locator)
        .map_err(|error| error.to_string())
}

fn client_end_presses() -> Result<&'static BTreeMap<String, String>, String> {
    #[derive(serde::Deserialize)]
    struct FixtureInputs {
        #[serde(default)]
        client_end_presses: BTreeMap<String, String>,
    }
    static PRESSES: OnceLock<Result<BTreeMap<String, String>, String>> = OnceLock::new();
    PRESSES
        .get_or_init(|| {
            let path = recordings::root().join(recordings::FIXTURE_DEFINITIONS);
            let source = std::fs::read_to_string(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            serde_json::from_str::<FixtureInputs>(&source)
                .map(|inputs| inputs.client_end_presses)
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub(crate) fn scene_window(
    size: Size,
    scale: f32,
    size_class: Option<SizeClass>,
    profile: Option<&InspectionProfile>,
) -> Result<(Arc<Data>, Window), String> {
    let data = if let Some(profile) = profile {
        Arc::clone(profile.data()?)
    } else {
        let data = crate::data::checkout()?;
        let selected = data.profiles.for_size(size);
        // A layout override chooses a size class. Keep the orientation-specific
        // profile when the window already selects that class.
        if let Some(class) = size_class
            && class != selected.size_class
        {
            let requested = data.profiles.for_size_class(class);
            let mut data = data.as_ref().clone();
            data.profiles = data
                .profiles
                .selecting(&requested.name)
                .ok_or_else(|| format!("unknown shipped profile {:?}", requested.name))?;
            Arc::new(data)
        } else {
            data
        }
    };
    let selected = data.profiles.for_size(size);
    let window = Window {
        size,
        scale,
        size_class: Some(selected.size_class),
        safe_area: selected.test_safe_area_for(size, scale),
    };
    Ok((data, window))
}

pub(crate) fn page_with_messages(
    name: &str,
    recording: Recording,
    seat: Side,
    data: Arc<Data>,
    window: Window,
    story_catalog: Option<Arc<[Source]>>,
    locale: Locale,
) -> Result<Page, String> {
    let compact = window.size_class == Some(kit_scene::SizeClass::Compact);
    let drive = Board::parse(name).map(Board::drive).unwrap_or_default();
    let delay = drive
        .rest_before_last
        .map(|frames| {
            let released = recording.views()?.len().saturating_sub(1);
            Ok::<_, String>((released, Duration(frames as u64 * TICK.0)))
        })
        .transpose()?;
    let mut page = Page::in_window_with_words_and_font(
        data,
        recording.into(),
        seat,
        window,
        locale.words(),
        locale.font(),
    )
    .map_err(|error| format!("{name}: {error}"))?
    .named(name);
    match story_catalog {
        Some(sources) => page = page.with_stories(sources),
        None if matches!(
            stories::recording_story(name),
            Some("story/app_screens/gallery" | "story/app_screens/testing")
        ) =>
        {
            page = page.with_stories(crate::gallery_sources()?);
        }
        None => {}
    }
    if drive.pointer_over_hand {
        let moves = pointer_moves(page.frame());
        page.set_pointer_moves(moves);
    }
    // Desktop already shows the proposals. Replay the press on compact profiles so
    // the ordinary interface checks see the open panel alongside the cards and stack.
    if matches!(
        name,
        "screen/table-assists" | "story/game_manual/table-assists"
    ) && compact
    {
        let locator = locale.translate_locator("button \"Show proposals\"");
        let toggle = page.try_find(&locator).map_err(|error| error.to_string())?;
        let rect = toggle.rect;
        let position = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0].into();
        let presses = [PointerPhase::Down, PointerPhase::Up].map(|phase| {
            (
                TICK.0,
                Pointer {
                    id: 0,
                    kind: PointerKind::Mouse,
                    phase,
                    position,
                    button: Button::Primary,
                    wheel: [0.0; 2].into(),
                    modifiers: Modifiers::default(),
                },
            )
        });
        page.set_pointer_moves(presses.to_vec());
    }
    if let Some((released, delay)) = delay {
        // The reply delay applies once every view but the last has been released.
        page.set_reply_delay(released, delay);
    }
    Ok(page)
}

/// The messages of the recording `name` as `seat` is sent them. A stress board is seen from
/// the first seat only.
///
/// # Errors
///
/// When there is no such recording for `seat`, or it could not be recorded.
pub fn recording(name: &str, seat: Side) -> Result<Recording, String> {
    recording_with(name, seat, |name, seat| {
        recordings::find(name, seat).map(|messages| Recording(messages.to_vec()))
    })
}

/// [`recording`] without adding the decoded messages to the process-wide cache, so corpus scans
/// release each recording's memory as soon as the caller drops it.
///
/// # Errors
///
/// When there is no such recording for `seat`, or it could not be recorded.
pub fn uncached_recording(name: &str, seat: Side) -> Result<Recording, String> {
    recording_with(name, seat, recordings::decode)
}

fn recording_with(
    name: &str,
    seat: Side,
    read_packed: impl FnOnce(&str, Seat) -> Result<Recording, String>,
) -> Result<Recording, String> {
    if crate::fixture_file::is_fixture_file(name) {
        return crate::fixture_file::read(name, seat);
    }
    let seat = match seat {
        Side::YOU => Seat::P0,
        Side::OPPONENT => Seat::P1,
        _ => unreachable!("two seats"),
    };
    if let Some(story_name) = stories::recording_story(name) {
        if seat != Seat::P0 {
            return Err(format!(
                "the recording {name:?} has one seat; use --seat you"
            ));
        }
        let story = stories::open(story_name)?;
        if let stories::Story::Game(story) = story.as_ref()
            && let Some(recording) = story_recording(&story.body)
        {
            return Ok(recording);
        }
        return Err(format!("{story_name} must hold a table or feature replay"));
    }
    read_packed(name, seat)
}

/// The driver inputs of a story that plays over time.
pub(crate) fn story_recording(body: &Body) -> Option<Recording> {
    let messages = match body {
        Body::Table(table) => table.messages(),
        Body::Replay(messages) => messages
            .iter()
            .map(|message| {
                // The testing screen lists the current pack. A capture can carry its own list.
                if let FixtureMessage::Event { event, payload } = message
                    && event == RECORDINGS
                    && payload.is_null()
                {
                    return FixtureMessage::Event {
                        event: event.clone(),
                        payload: recordings::listed().unwrap_or_default().into(),
                    };
                }
                message.clone()
            })
            .collect(),
        _ => return None,
    };
    Some(Recording(messages))
}

/// What [`check_recording`] played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    /// How many seat and window pairs it played.
    pub plays: usize,
    /// How many frames it checked, over all of them.
    pub frames: u64,
    /// How many pairs of consecutive frames "lines hold" compared, each sharing an arrow.
    pub line_pairs: u64,
}

/// Plays the recording `name` from each seat it is recorded for, in the usual regular test window
/// and the regular test window with the smallest area (the one where layouts are tightest), from
/// its start to its end on its own clock, and runs every interface
/// check on the frame of every tick, and "lines hold" on each pair of consecutive frames. A
/// fault of a rule that `data/client/test-faults/` lists for that seat and window is
/// allowed; `just client test` holds those to their counts.
///
/// # Panics
///
/// When a check finds a fault of a rule not listed, with the faults, the seat, the window and
/// the clock; or when the recording is recorded for neither seat, or the list cannot be read.
#[must_use]
pub fn check_recording(name: &str) -> Checked {
    let seats: Vec<Side> = [Side::YOU, Side::OPPONENT]
        .into_iter()
        .filter(|&seat| recording(name, seat).is_ok())
        .collect();
    if seats.is_empty() {
        let why = recording(name, Side::YOU).err().unwrap_or_default();
        panic!("{why}");
    }
    let listed = Listed::read().unwrap_or_else(|why| panic!("{why}"));
    let mut checked = Checked {
        plays: 0,
        frames: 0,
        line_pairs: 0,
    };
    for &seat in &seats {
        let profile = profiles().for_size_class(SizeClass::Regular);
        let usual = profile.usual_window();
        let area = |size: Size| size.width * size.height;
        let tightest = profile
            .test_windows()
            .min_by(|a, b| area(a.size).total_cmp(&area(b.size)))
            .unwrap_or(usual);
        let mut windows = vec![usual];
        if tightest.size != usual.size {
            windows.push(tightest);
        }
        for window in windows {
            let test = Test {
                recording: name.to_owned(),
                seat,
                size: window.size,
                scale: window.scale,
                profile: None,
                locale: Locale::English,
                font_scale: app_client::settings::FontScale::Normal,
            };
            let allowed = listed.tests.get(&test.name()).cloned().unwrap_or_default();
            let mut page = test.page().unwrap_or_else(|why| panic!("{why}"));
            // The arrows of the frame before, for "lines hold".
            let mut kept = Vec::new();
            loop {
                let held =
                    page.check_since(&mut kept, |fault| allowed.contains_key(fault.rule.word()));
                checked.frames += 1;
                checked.line_pairs += u64::from(held);
                if page.ended() {
                    break;
                }
                page.step(TICK);
            }
            checked.plays += 1;
        }
    }
    checked
}

/// The default logical size when explicitly inspecting a size class.
pub(crate) fn usual_size(size_class: SizeClass) -> Result<Size, String> {
    Ok(crate::data::checkout_ref()?
        .profiles
        .for_size_class(size_class)
        .usual_window()
        .size)
}
