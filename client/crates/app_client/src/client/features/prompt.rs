//! Mounts prompt views and forwards their typed commands to the session router.

use std::convert::Infallible;

use game_hud::hud::HudIn;
use game_hud::prompts;
use kit_scene::{Effect, Feature};
use kit_ui::element::{Action, Element};
use vellum_protocol::prompt::ShapeBody;

use super::slots::PromptSlotOwner;
use super::{Client, Features, Placement, REGISTRY, Registration, Slots, print_state};

pub(super) type Draw = fn(&Slots, prompts::Inputs<'_>) -> Element;

impl Registration {
    pub(super) const fn prompt<F: PromptSlotOwner>(id: &'static str, placement: Placement) -> Self {
        Self {
            owner: std::any::type_name::<F>,
            owns_float: |_| false,
            id,
            source: F::SOURCE,
            placement: Some(placement),
            state: |slots| print_state(F::prompt_slot(slots).borrow().state()),
            route: route_prompt::<F>,
            view: |_, _| None,
            prompt_view: Some(|slots, inputs| F::prompt_slot(slots).borrow_mut().view(inputs)),
            shortcuts: &[],
            on_key: super::keys::none,
        }
    }
}

fn prompt_placement(body: &ShapeBody) -> Option<Placement> {
    match body {
        ShapeBody::Candidates => Some(Placement::Candidates),
        body => Some(Placement::Shape(body.shape()?)),
    }
}

impl Features {
    fn draw_prompt(
        &self,
        placement: Placement,
        hud: &HudIn<'_>,
        bar: Option<&Element>,
        explaining: bool,
    ) -> Option<Element> {
        let entry = REGISTRY
            .iter()
            .find(|entry| entry.placement == Some(placement))?;
        let inputs = prompts::Inputs { hud: *hud, bar };
        let mut element = (entry.prompt_view?)(&self.slots, inputs);
        if explaining && element.probe_owner.is_none() {
            element.probe_owner = Some((entry.owner)());
        }
        Some(element)
    }

    pub(super) fn named_prompt_view<'a>(
        &'a self,
        placement: Placement,
        mut hud: HudIn<'a>,
    ) -> Option<Element> {
        hud.prompt = self.prompts.current();
        if placement == Placement::PromptBar {
            return self.draw_prompt(placement, &hud, None, false);
        }
        let shown = prompt_placement(&hud.prompt?.body)?;
        (shown == placement)
            .then(|| self.prompt_view(&hud, false))
            .flatten()
    }

    pub(in crate::client) fn prompt_view(
        &self,
        hud: &HudIn<'_>,
        explaining: bool,
    ) -> Option<Element> {
        if !prompts::bar::appears(hud) {
            return None;
        }
        let bar = self.draw_prompt(Placement::PromptBar, hud, None, explaining)?;
        let Some(prompt) = hud.prompt.filter(|_| !hud.browser_hidden) else {
            return Some(bar);
        };
        let placement = prompt_placement(&prompt.body)?;
        self.draw_prompt(placement, hud, Some(&bar), explaining)
    }
}

pub(super) trait Prompt:
    for<'a> Feature<
        Inputs<'a> = prompts::Inputs<'a>,
        Command = prompts::Command,
        Request = Infallible,
    > + 'static
{
}

impl<F> Prompt for F where
    F: for<'a> Feature<
            Inputs<'a> = prompts::Inputs<'a>,
            Command = prompts::Command,
            Request = Infallible,
        > + 'static
{
}

fn route_prompt<F: PromptSlotOwner>(client: &mut Client, action: &Action) -> Option<bool> {
    let message = action.downcast_ref::<F::Message>()?;
    let (mut changed, effects) = F::prompt_slot(&client.features.slots)
        .borrow_mut()
        .update(message);
    for effect in effects {
        match effect {
            Effect::Command(prompts::Command::Click(click)) => {
                // A click on the count a combo shortcut asks for changes the prompt here, with no
                // view from the session to say so.
                changed |= client.features.prompts.counting();
                client.click(click);
            }
            Effect::Command(prompts::Command::Choose(index)) => client.choose(index),
            Effect::Command(prompts::Command::Undo) => client.undo(),
            Effect::Command(prompts::Command::Combo(offer)) => changed |= client.combo(offer),
            Effect::Command(prompts::Command::ToggleBrowser) => {
                if client
                    .features
                    .prompts
                    .toggle_browser(client.views, &client.show)
                {
                    client.cancel_gesture();
                    client.prepare_counts();
                    changed = true;
                }
            }
            Effect::Request(never) => match never {},
            Effect::Message(action) => {
                changed |= client.route_feature(&action).unwrap_or(false);
            }
            Effect::FrameAt(at) => client.features.request_frame(at),
        }
    }
    Some(changed)
}
