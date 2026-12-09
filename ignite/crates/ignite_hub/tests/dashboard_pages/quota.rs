//! The home page's strip of provider plan usage: one item per provider, with the percentage of its
//! fullest window, in a tone that says how near the provider is to being held.

use ignite_core::fleet::ProviderSample;
use ignite_store::hub;

use super::seeded;

#[test]
fn the_home_page_shows_each_providers_fullest_plan_window() {
    let hub = seeded();
    let sample = |provider: &str, window: &str, percent: f64, resets: &str| {
        hub::provider_usage::record(
            &hub.conn,
            &ProviderSample {
                machine: "m-j".parse().unwrap(),
                provider: provider.to_owned(),
                at: "2026-11-17T11:00:00Z".parse().unwrap(),
                status: "ok".to_owned(),
                label: Some(window.to_owned()),
                percent_used: Some(percent),
                resets_at: Some(resets.to_owned()),
                note: None,
            },
        )
        .unwrap();
    };
    sample("claude", "5-hour", 12.0, "2026-11-17T14:00:00Z");
    sample(
        "claude",
        "Weekly · all models",
        17.0,
        "2026-11-20T00:00:00Z",
    );
    sample(
        "agy-claude",
        "Weekly · all models",
        4.0,
        "2026-11-20T00:00:00Z",
    );
    sample(
        "codex",
        "Weekly · all models",
        100.0,
        "2026-11-18T00:00:00Z",
    );
    // This window reset an hour before the page is drawn, so it no longer counts.
    sample(
        "gemini",
        "Weekly · all models",
        95.0,
        "2026-11-17T11:00:00Z",
    );

    let page = hub.text("/");
    let item = |provider: &str| {
        let start = page
            .find(&format!("data-hovercard=\"quota-{provider}\""))
            .unwrap_or_else(|| panic!("no item for {provider}: {page}"));
        let end = start + page[start..].find("</a>").unwrap();
        page[..end].rsplit_once("<a ").unwrap().1.to_owned()
    };
    let claude = item("claude");
    assert!(claude.contains("c-tone-green"), "{claude}");
    assert!(claude.contains(">17%<"), "{claude}");
    assert!(claude.contains("fill=\"#d97757\""), "{claude}");
    assert!(!claude.contains("c-quota-badge"), "{claude}");
    // Claude reached through Antigravity pairs Claude's mark with a Google badge.
    let agy = item("agy-claude");
    assert!(
        agy.contains("c-quota-badge") && agy.contains("fill=\"#4285f4\""),
        "{agy}"
    );
    assert!(
        !agy.contains(">agy-claude<"),
        "the name is not shown: {agy}"
    );
    let codex = item("codex");
    assert!(codex.contains("c-tone-red"), "{codex}");
    assert!(codex.contains(">100%<"), "{codex}");
    let gemini = item("gemini");
    assert!(gemini.contains(">0%<"), "{gemini}");
    // The hovercard lists every window with its meter.
    let card = page.split("<template id=\"quota-claude\">").nth(1).unwrap();
    let card = card.split("</template>").next().unwrap();
    assert!(
        card.contains("5-hour") && card.contains("Weekly · all models"),
        "{card}"
    );
}
