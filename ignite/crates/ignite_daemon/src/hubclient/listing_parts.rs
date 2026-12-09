//! Listings larger than the hub's request body limit, sent as several parts.
//!
//! The listing of a large check family grew past `MAX_BODY_BYTES`, so the hub answered 413 and
//! no other machine could reuse it. The hub stores each listing as opaque text under a family
//! and hash, so the split happens here: a large listing is stored as parts under the family
//! names `<family>#part0`, `<family>#part1` and so on (same hash), and the listing's own key
//! holds a short head naming the part count. Parts are stored before the head, so a head that
//! a lookup finds always has its parts (unless the hub has pruned them).

use ignite_core::protocol::hub::{ListingKey, MAX_BODY_BYTES, StoredListing};
use ignite_core::traits::Result;

use super::HubClient;

/// The largest text of one part. Well under the body limit, to leave room for JSON escaping of
/// quotes and newlines, which can double a part's size on the wire.
pub(super) const PART_BYTES: usize = (MAX_BODY_BYTES / 4) as usize;

/// Starts the head that stands for a listing stored in parts. A listing is JSON text, which
/// never begins with this.
const HEAD: &str = "ignite-listing-parts ";

fn part_key(key: &ListingKey, index: usize) -> ListingKey {
    ListingKey {
        family: format!("{}#part{index}", key.family),
        hash: key.hash.clone(),
    }
}

/// The number of parts a head names, or `None` for an ordinary listing.
fn parts_in(text: &str) -> Option<usize> {
    text.strip_prefix(HEAD)?.trim().parse().ok()
}

/// Splits `text` into pieces of at most `size` bytes, each ending on a character boundary.
fn split(text: &str, size: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = size.min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (part, tail) = rest.split_at(end);
        parts.push(part);
        rest = tail;
    }
    parts
}

impl HubClient {
    /// Stores `stored`, in parts of at most `size` bytes if it is larger than that.
    pub(crate) fn store_listing_in_parts(&self, stored: &StoredListing, size: usize) -> Result<()> {
        if stored.listing.len() <= size {
            let _: serde_json::Value = self.post("/listings/store", stored)?;
            return Ok(());
        }
        let parts = split(&stored.listing, size);
        for (index, part) in parts.iter().enumerate() {
            let piece = StoredListing {
                key: part_key(&stored.key, index),
                listing: (*part).to_owned(),
            };
            let _: serde_json::Value = self.post("/listings/store", &piece)?;
        }
        let head = StoredListing {
            key: stored.key.clone(),
            listing: format!("{HEAD}{}", parts.len()),
        };
        let _: serde_json::Value = self.post("/listings/store", &head)?;
        Ok(())
    }

    /// Replaces each head in `found` by the text of its parts, or by `None` if a part is
    /// missing.
    pub(super) fn join_listing_parts(
        &self,
        keys: &[ListingKey],
        found: Vec<Option<String>>,
    ) -> Result<Vec<Option<String>>> {
        let mut joined = Vec::with_capacity(found.len());
        for (key, text) in keys.iter().zip(found) {
            let Some(count) = text.as_deref().and_then(parts_in) else {
                joined.push(text);
                continue;
            };
            let wanted: Vec<ListingKey> = (0..count).map(|i| part_key(key, i)).collect();
            let mut whole = Some(String::new());
            // One part per request, so a reply stays under the size the client reads.
            for part in &wanted {
                let reply = self.listings_raw(std::slice::from_ref(part))?;
                match (whole.as_mut(), reply.into_iter().next().flatten()) {
                    (Some(whole), Some(text)) => whole.push_str(&text),
                    _ => whole = None,
                }
            }
            joined.push(whole);
        }
        Ok(joined)
    }
}
