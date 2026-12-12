//! The common scene operations used by the text and picture tools.

use std::sync::Arc;

use app_client::driver::{
    Action, Checked, DriverError, Duration, Element, Mode, Moment, Name, Page, Recording, TICK,
    settings_element_with_words, settings_story_font_scale,
};
use app_client::settings::FontScale;
use game_probe::story::{Body, Capture};
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::Frame;
use kit_probe::agent::{Context, locate};
use kit_probe::story::Player;
use kit_scene::hit::bounds;
use kit_ui::element::Element as Widget;
use kit_ui::input::{AssetReady, GlyphKey, Size, Tier, Window};
use vellum_protocol::Seat;
use vellum_protocol::protocol::Side;

use crate::locale::Locale;
use crate::recordings::Listed;
use crate::{pages, recordings, stories};

/// One scene opened in a particular window.
pub enum Scene {
    Recording(Box<Page>),
    Story(Box<StoryScene>),
}

enum Preview {
    Toolkit(Arc<stories::Story>),
    Feature {
        element: Box<Widget>,
        font_scale: f32,
    },
}

impl Preview {
    fn player(
        &self,
        window: Window,
        data: Arc<kit_base::data::Data>,
        locale: Locale,
        font_scale: FontScale,
    ) -> Result<Player, String> {
        let mut player = match self {
            Self::Toolkit(source) => {
                let stories::Story::Toolkit(story) = source.as_ref() else {
                    unreachable!("this preview only holds toolkit stories");
                };
                let mut player = Player::new(story, window, data)?;
                player.set_font_scale(font_scale.factor());
                player
            }
            Self::Feature {
                element,
                font_scale: authored,
            } => Player::from_element_with_font_scale(
                Widget::clone(element),
                window,
                data,
                if font_scale == FontScale::Normal {
                    *authored
                } else {
                    font_scale.factor()
                },
            ),
        };
        if let Some(font) = locale.font() {
            player
                .register_font(font)
                .map_err(|error| error.to_string())?;
        }
        Ok(player)
    }
}

fn feature_preview(page: &mut Page, id: &str) -> Result<Preview, String> {
    page.feature_element(id)
        .map(|element| Preview::Feature {
            element: Box::new(element),
            font_scale: 1.0,
        })
        .ok_or_else(|| format!("feature {id:?} has no standalone view at this moment"))
}

/// A toolkit or feature preview and its context for the interface tools.
pub struct StoryScene {
    name: String,
    source: Preview,
    player: Player,
    context: Context,
    locale: Locale,
    font_scale: FontScale,
    scale: f32,
    tier: Tier,
}

impl Scene {
    /// Opens a scene from its name. The caller can override the window's automatic profile.
    ///
    /// # Errors
    ///
    /// When the scene cannot be opened in the given seat.
    pub fn open(
        name: &str,
        seat: Side,
        size_class: Option<SizeClass>,
        size: Size,
        scale: f32,
    ) -> Result<Self, String> {
        Self::open_in_tier(name, seat, size_class, size, scale, Tier::Baseline)
    }

    /// Opens a scene in the requested visual tier before playing any story actions.
    ///
    /// # Errors
    ///
    /// When the scene cannot be opened in the given seat.
    pub fn open_in_tier(
        name: &str,
        seat: Side,
        size_class: Option<SizeClass>,
        size: Size,
        scale: f32,
        tier: Tier,
    ) -> Result<Self, String> {
        Self::open_in_locale(name, seat, size_class, size, scale, tier, Locale::English)
    }

    /// Opens a scene in the requested visual tier and locale before playing any story actions.
    ///
    /// # Errors
    ///
    /// When the scene cannot be opened in the given seat.
    pub fn open_in_locale(
        name: &str,
        seat: Side,
        size_class: Option<SizeClass>,
        size: Size,
        scale: f32,
        tier: Tier,
        locale: Locale,
    ) -> Result<Self, String> {
        Self::open_with_settings(
            name,
            seat,
            size_class,
            size,
            scale,
            tier,
            locale,
            FontScale::Normal,
        )
    }

    /// Opens a scene in the requested visual tier, locale and font scale before playing any story
    /// actions.
    ///
    /// # Errors
    ///
    /// When the scene cannot be opened in the given seat.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn open_with_settings(
        name: &str,
        seat: Side,
        size_class: Option<SizeClass>,
        size: Size,
        scale: f32,
        tier: Tier,
        locale: Locale,
        font_scale: FontScale,
    ) -> Result<Self, String> {
        if !stories::is_story(name) {
            return pages::page_with_profile(name, seat, size, scale, size_class, None, locale)
                .map(|page| {
                    Self::Recording(Box::new(page.with_tier(tier).with_font_scale(font_scale)))
                });
        }
        if seat != Side::YOU {
            return Err(format!("story {name:?} has one view; use --seat you"));
        }
        let source = stories::open(name)?;
        let effective_font_scale = if font_scale == FontScale::Normal {
            source
                .font_scale()
                .and_then(crate::font_scale::from_percent)
                .unwrap_or_default()
        } else {
            font_scale
        };
        let profile = source
            .profile()
            .map(pages::inspection_profile)
            .transpose()?;
        let (data, mut window) = pages::scene_window(size, scale, size_class, profile)?;
        if let Some(safe_area) = source.safe_area() {
            window.safe_area = safe_area;
        }
        let selected = data.profiles.for_size(size);
        let checks = selected.checks;
        let size_class = selected.size_class;
        let source = match source.as_ref() {
            stories::Story::Toolkit(_) => Preview::Toolkit(source),
            stories::Story::Game(story) => match &story.body {
                Body::Replay(_) => {
                    let recording = pages::story_recording(&story.body)
                        .expect("table and feature stories have replay inputs");
                    return pages::page_with_messages(
                        name, recording, seat, data, window, None, locale,
                    )
                    .map(|page| {
                        Self::Recording(Box::new(
                            page.with_tier(tier).with_font_scale(effective_font_scale),
                        ))
                    });
                }
                Body::Table(table) => {
                    let mut page = pages::page_with_messages(
                        name,
                        Recording(table.messages()),
                        seat,
                        Arc::clone(&data),
                        window,
                        None,
                        locale,
                    )?
                    .with_tier(tier)
                    .with_font_scale(effective_font_scale);
                    page.story_actions(&table.actions)?;
                    if let Some(id) = table.feature.as_deref() {
                        feature_preview(&mut page, id)?
                    } else {
                        if !table.actions.is_empty() {
                            let at = page.now();
                            page = page.with_story_moment(at);
                        }
                        return Ok(Self::Recording(Box::new(page)));
                    }
                }
                Body::Settings(settings) => Preview::Feature {
                    element: Box::new(settings_element_with_words(
                        settings,
                        window,
                        &data,
                        locale.words(),
                    )),
                    font_scale: if effective_font_scale == FontScale::Normal {
                        settings_story_font_scale(settings).factor()
                    } else {
                        effective_font_scale.factor()
                    },
                },
                Body::Capture { feature, capture } => {
                    let mut page = open_capture(
                        capture,
                        Arc::clone(&data),
                        window,
                        tier,
                        locale,
                        effective_font_scale,
                    )?;
                    if let Some(id) = feature {
                        feature_preview(&mut page, id)?
                    } else {
                        let at = page.now();
                        return Ok(Self::Recording(Box::new(page.with_story_moment(at))));
                    }
                }
            },
        };
        let mut player = source
            .player(window, data, locale, effective_font_scale)
            .map_err(|error| format!("{name}: {error}"))?;
        player.stub_atlas();
        player.set_tier(tier);
        let audit = player.data().audit;
        Ok(Self::Story(Box::new(StoryScene {
            name: name.to_owned(),
            source,
            player,
            context: Context {
                size_class,
                audit,
                checks,
                size,
                safe_area: window.safe_area,
                at: 0,
            },
            locale,
            font_scale: effective_font_scale,
            scale,
            tier,
        })))
    }

    pub(crate) fn enable_explanation(&mut self) {
        if let Self::Recording(page) = self {
            page.enable_explanation();
        }
    }

    pub(crate) fn explain(&self, element: &kit_frame::frame::Resolved) -> serde_json::Value {
        use serde_json::json;

        match self {
            Self::Recording(page) => page.explain(element),
            Self::Story(story) => {
                let node = story.player.node_style(element.id);
                let source = &story.name;
                json!({
                    "place": {
                        "space": "screen",
                        "layout": node.as_ref().and_then(|node| node.parent)
                            .map(game_probe::explain::layout),
                        "anchor": node.as_ref().and_then(|node| node.element.anchor)
                            .map(|anchor| format!("{anchor:?}")),
                    },
                    "look": node.as_ref().map_or_else(Vec::new, |node| {
                        game_probe::explain::styles(node.element, source, source, None)
                    }),
                    "motion": node.map_or_else(Vec::new, |node| node.transitions),
                    "owner": {"feature": source, "directory": source},
                })
            }
        }
    }

    pub fn frame(&mut self) -> &Frame {
        match self {
            Self::Recording(page) => page.frame(),
            Self::Story(story) => story.player.frame(),
        }
    }

    pub fn size(&self) -> Size {
        match self {
            Self::Recording(page) => page.size(),
            Self::Story(story) => story.context.size,
        }
    }

    pub fn scale(&self) -> f32 {
        match self {
            Self::Recording(page) => page.scale(),
            Self::Story(story) => story.scale,
        }
    }

    /// The tuning the scene's client or story player was made with.
    #[must_use]
    pub fn data(&self) -> &std::sync::Arc<kit_base::data::Data> {
        match self {
            Self::Recording(page) => page.data(),
            Self::Story(story) => story.player.data(),
        }
    }

    pub fn now(&self) -> u64 {
        match self {
            Self::Recording(page) => page.now(),
            Self::Story(story) => story.player.now(),
        }
    }

    pub fn step(&mut self, elapsed: Duration) {
        match self {
            Self::Recording(page) => page.step(elapsed),
            Self::Story(story) => story
                .player
                .seek(story.player.now().saturating_add(elapsed.0)),
        }
    }

    pub fn time_of(&mut self, moment: &Moment) -> Result<u64, DriverError> {
        match self {
            Self::Recording(page) => match (page.story_moment(), moment) {
                (
                    Some(time),
                    Moment::Named {
                        name: Name::Start | Name::End,
                        offset,
                    },
                ) => {
                    if offset.length.0 != 0 {
                        return Err(DriverError(
                            "a captured story has a single moment".to_owned(),
                        ));
                    }
                    Ok(time)
                }
                (Some(time), Moment::At(at)) if time == at.0 => Ok(time),
                (Some(_), _) => Err(DriverError(
                    "a captured story has only its saved instant; use --at start or --at end"
                        .to_owned(),
                )),
                _ => page.time_of(moment),
            },
            Self::Story(story) => match *moment {
                Moment::At(at) => Ok(at.0),
                Moment::Named { name, offset } => {
                    let time = match name {
                        Name::Start => 0,
                        Name::End => story.player.end(),
                        _ => {
                            return Err(DriverError(format!(
                                "a preview story has start, end and times in between; write one of those instead of {name}"
                            )));
                        }
                    };
                    if offset.before {
                        time.checked_sub(offset.length.0).ok_or_else(|| {
                            DriverError(format!("{moment} is before the story starts"))
                        })
                    } else {
                        Ok(time.saturating_add(offset.length.0))
                    }
                }
            },
        }
    }

    pub fn seek(&mut self, moment: &Moment) -> Result<(), DriverError> {
        let time = self.time_of(moment)?;
        match self {
            Self::Recording(page) => page.seek(&Moment::At(Duration(time))),
            Self::Story(story) => {
                story.player.seek(time);
                Ok(())
            }
        }
    }

    pub fn moments(&mut self) -> Vec<(Name, Duration)> {
        match self {
            Self::Recording(page) => page.story_moment().map_or_else(
                || page.moments(),
                |time| vec![(Name::Start, Duration(time)), (Name::End, Duration(time))],
            ),
            Self::Story(story) => vec![
                (Name::Start, Duration(0)),
                (Name::End, Duration(story.player.end())),
            ],
        }
    }

    pub fn check_times(&mut self) -> Vec<u64> {
        match self {
            Self::Recording(page) => page
                .story_moment()
                .map_or_else(|| page.check_times(), |time| vec![time]),
            Self::Story(story) => times(story.player.end(), Mode::AtCheckTimes),
        }
    }

    pub fn check_all(&mut self, mode: Mode) -> Checked {
        self.check_observing(mode, |_| {})
    }

    /// Runs the interface audit and lets an inspector observe each checked frame.
    pub fn check_observing(&mut self, mode: Mode, mut observe: impl FnMut(&Frame)) -> Checked {
        match self {
            Self::Recording(page) => page
                .check_story_observing(&mut observe)
                .unwrap_or_else(|| page.check_observing(mode, observe)),
            Self::Story(story) => story.player.check_observing(
                times(story.player.end(), mode),
                &story.context,
                observe,
            ),
        }
    }

    pub fn set_looking(&mut self, looking: bool) {
        match self {
            Self::Recording(page) => page.set_looking(looking),
            Self::Story(story) => story.player.look(looking),
        }
    }

    pub fn try_find(&mut self, locator: &str) -> Result<Element, DriverError> {
        if let Self::Recording(page) = self {
            return page.try_find(locator);
        }
        let frame = self.frame();
        let index = locate(frame, locator).map_err(|why| DriverError(why.to_string()))?;
        let element = &frame.resolved[index as usize];
        Ok(Element {
            index,
            role: element.role,
            name: frame.name(element.name).to_owned(),
            place: element.place,
            rect: bounds(element),
            interactive: element.interactive,
            state: element.state,
        })
    }

    pub fn try_act(&mut self, action: &Action) -> Result<(), DriverError> {
        match self {
            Self::Recording(page) => page.try_act(action),
            Self::Story(story) => {
                let player = &mut story.player;
                match action {
                    Action::Hover(locator) => player.hover(locator).map_err(DriverError)?,
                    Action::Move(point) => player.point(*point),
                    Action::Step(elapsed) => player.seek(player.now().saturating_add(elapsed.0)),
                    Action::Still => player.seek(player.end()),
                    _ => {
                        return Err(DriverError(
                            "preview stories accept hover, move, step and still actions".to_owned(),
                        ));
                    }
                }
                Ok(())
            }
        }
    }

    /// A recording's released views and animation state. Toolkit scenes have no views.
    pub fn position(&mut self) -> (usize, usize, bool) {
        match self {
            Self::Recording(page) => page.position(),
            Self::Story(story) => (0, 0, story.player.now() < story.player.end()),
        }
    }

    /// When the recording's views were released. Toolkit scenes deliver no views.
    pub fn views_given_at(&self) -> Vec<u64> {
        match self {
            Self::Recording(page) => page.views_given_at(),
            Self::Story(_) => Vec::new(),
        }
    }

    /// When the recording's current view was released.
    pub fn view_given_at(&self) -> Option<u64> {
        match self {
            Self::Recording(page) => page.view_given_at(),
            Self::Story(_) => None,
        }
    }

    /// The script font a real glyph worker needs to draw this scene.
    #[must_use]
    pub fn replay_font(&self) -> Option<Arc<Vec<u8>>> {
        match self {
            Self::Recording(page) => page.replay_font(),
            Self::Story(scene) => scene.locale.font(),
        }
    }

    /// Reopens the atlas for real glyph and icon pages instead of the check driver's cells.
    #[must_use]
    pub fn with_host_atlas(self) -> Self {
        match self {
            Self::Recording(page) => Self::Recording(Box::new(page.with_host_atlas())),
            Self::Story(mut scene) => {
                // Recreate the layer so it requests even glyphs the stub atlas already supplied.
                scene.player = scene
                    .source
                    .player(
                        Window {
                            size_class: None,
                            size: scene.context.size,
                            scale: scene.scale,
                            safe_area: scene.context.safe_area,
                        },
                        scene.player.data().clone(),
                        scene.locale,
                        scene.font_scale,
                    )
                    .expect("this story has already opened with the same tuning");
                scene.player.set_tier(scene.tier);
                Self::Story(scene)
            }
        }
    }

    /// Supplies the visual tier to either kind of scene before drawing.
    #[must_use]
    pub fn with_tier(self, tier: Tier) -> Self {
        match self {
            Self::Recording(page) => Self::Recording(Box::new(page.with_tier(tier))),
            Self::Story(mut scene) => {
                scene.tier = tier;
                scene.player.set_tier(tier);
                Self::Story(scene)
            }
        }
    }

    pub fn wanted_glyphs(&mut self) -> Vec<GlyphKey> {
        match self {
            Self::Recording(page) => page.wanted_glyphs(),
            Self::Story(story) => story.player.wanted_glyphs(),
        }
    }

    /// The tuning a toolkit story is played with. A recording's tuning belongs to its client.
    #[must_use]
    pub fn story_data(&self) -> Option<&std::sync::Arc<kit_base::data::Data>> {
        match self {
            Self::Recording(_) => None,
            Self::Story(story) => Some(story.player.data()),
        }
    }

    pub fn give_glyphs(&mut self, ready: AssetReady) {
        match self {
            Self::Recording(page) => page.give_glyphs(ready),
            Self::Story(story) => story.player.give(ready),
        }
    }
}

fn times(end: u64, mode: Mode) -> Vec<u64> {
    if end == 0 {
        return vec![0];
    }
    match mode {
        Mode::AtCheckTimes => vec![0, end / 2, end],
        Mode::EveryTick => (0..end.div_ceil(TICK.0))
            .map(|tick| tick * TICK.0)
            .chain([end])
            .collect(),
    }
}

/// Whether only toolkit scene names can match a prefix.
fn story_prefix(prefix: &str) -> bool {
    prefix.starts_with(stories::PREFIX)
}

/// Candidate scene names for a prefix, without opening any story or playing a recording.
///
/// # Errors
///
/// When the catalog or the recordings pack cannot be read.
pub fn names(prefix: &str) -> Result<Vec<(String, Seat)>, String> {
    let mut names = if story_prefix(prefix) {
        Vec::new()
    } else {
        recordings::names()?
    };
    if story_prefix(prefix) || stories::PREFIX.starts_with(prefix) {
        names.extend(stories::names()?.map(|name| (name.to_owned(), Seat::P0)));
        names.sort_by(|a, b| (&a.0, a.1.get()).cmp(&(&b.0, b.1.get())));
    }
    Ok(names)
}

/// Scene listings matching a prefix, including the end of any effect story.
///
/// # Errors
///
/// When the catalog or the recordings pack cannot be read.
pub(crate) fn list_limit(prefix: &str, limit: Option<usize>) -> Result<Vec<Listed>, String> {
    let mut listed = if story_prefix(prefix) {
        Vec::new()
    } else {
        recordings::list_limit(prefix, limit)?
    };
    if story_prefix(prefix) || stories::PREFIX.starts_with(prefix) {
        for name in stories::names()?.filter(|name| name.starts_with(prefix)) {
            if stories::is_recording_story(name) {
                listed.push(recordings::listed_made(name));
                continue;
            }
            let parsed = stories::open(name);
            listed.push(Listed {
                name: name.to_owned(),
                seat: Seat::P0,
                length_ms: parsed
                    .as_ref()
                    .ok()
                    .map(|story| story.duration() / 1_000_000),
                views: 0,
                failure: parsed.err(),
            });
        }
        listed.sort_by(|a, b| (&a.name, a.seat.get()).cmp(&(&b.name, b.seat.get())));
    }
    Ok(listed)
}

fn open_capture(
    capture: &Capture,
    data: Arc<kit_base::data::Data>,
    window: Window,
    tier: Tier,
    locale: Locale,
    font_scale: FontScale,
) -> Result<Page, String> {
    let mut page = pages::page_with_messages(
        &capture.source,
        Recording(capture.messages.clone()),
        capture.seat,
        data,
        window,
        capture.story_catalog.clone(),
        locale,
    )?;
    if let Some(locator) = &capture.end_press {
        pages::set_end_press(&mut page, locator, locale)?;
    }
    page = page
        .with_catch_up(capture.catch_up)
        .with_tier(tier)
        .with_font_scale(font_scale);
    let moment = Moment::At(Duration(capture.at));
    page.seek(&moment).map_err(|error| error.to_string())?;
    page.story_actions(&capture.actions)?;
    Ok(page)
}
