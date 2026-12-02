-- Each listing text once, under its SHA-256. Listings of large families run to megabytes and
-- most machines send the same text under different listing hashes, so a listing row names its
-- text by `digest` instead of holding a copy. Rows stored before this keep their text in
-- `listings.listing` with no digest until upkeep forgets them.
CREATE TABLE listing_texts (
    digest TEXT PRIMARY KEY,
    listing TEXT NOT NULL
);
ALTER TABLE listings ADD COLUMN digest TEXT;
CREATE INDEX listings_by_digest ON listings (digest);
