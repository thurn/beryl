-- How many bytes the build volume lost across one build of a product on this machine: the free
-- space when the build was admitted less the lowest free space seen while it ran, so transient
-- scratch space counts. Only builds that ran with no other build starting beside them are
-- recorded. The build manager admits a build when the volume has room for its recent largest
-- growth, and keeps a few rows per product.
CREATE TABLE build_growth (
    id INTEGER PRIMARY KEY,
    product TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    cold INTEGER NOT NULL,
    built_commit TEXT,
    measured_at TEXT NOT NULL
);
CREATE INDEX build_growth_by_product ON build_growth (product, id);
