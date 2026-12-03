// Daily request limits per client address, for the intake Worker in `worker.mjs`.
//
// A counter is the R2 object `counts/<UTC date>/<hash>.json`, holding the number of
// requests of each kind that address made that day, such as `{"replay": 3}`. The hash
// is the SHA-256 of the day's salt joined with the address, and the salt is the
// HMAC-SHA-256 of the UTC date under the Worker secret `SALT`. A new salt each day
// means two days' counters for one address cannot be linked, and without the secret
// no counter can be linked to an address at all. The address itself is used only to
// compute the hash: nothing here stores, returns or logs it.

const encoder = new TextEncoder();

/** The UTC date of `now` as `YYYY-MM-DD`. */
export function utcDate(now) {
  return now.toISOString().slice(0, 10);
}

/** Whole seconds from `now` until the next UTC midnight, at least 1. */
export function secondsToMidnight(now) {
  const midnight = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + 1);
  return Math.max(1, Math.ceil((midnight - now.getTime()) / 1000));
}

function hex(buffer) {
  return [...new Uint8Array(buffer)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** The counter's name for `address` on `date`, as 64 hex digits. */
export async function addressHash(address, secret, date) {
  const key = await crypto.subtle.importKey(
    "raw",
    encoder.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const salt = hex(await crypto.subtle.sign("HMAC", key, encoder.encode(date)));
  return hex(await crypto.subtle.digest("SHA-256", encoder.encode(`${salt}:${address}`)));
}

/** How many conditional puts a request tries before it is let through uncounted. */
export const ATTEMPTS = 3;

/**
 * Counts one request of `kind` against `limit` and says whether it is allowed. A
 * request over the limit is not counted. The counter is written with a put that
 * succeeds only if the object is unchanged since it was read (or still absent), so
 * two requests at once cannot both write the same count. After `ATTEMPTS` conflicts
 * the request is allowed, because a lost count costs less than refusing a player.
 * A storage error is thrown to the caller.
 */
export async function admit(bucket, { kind, limit, hash, date }) {
  const key = `counts/${date}/${hash}.json`;
  for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
    const current = await bucket.get(key);
    const counts = current ? await current.json() : {};
    const used = Number.isInteger(counts[kind]) ? counts[kind] : 0;
    if (used >= limit) return false;
    counts[kind] = used + 1;
    const onlyIf = current ? { etagMatches: current.etag } : { etagDoesNotMatch: "*" };
    const written = await bucket.put(key, JSON.stringify(counts), {
      onlyIf,
      httpMetadata: { contentType: "application/json" },
    });
    if (written) return true;
  }
  return true;
}
