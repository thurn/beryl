// The intake Worker: a Cloudflare Worker that receives game replays and bug reports
// from players' clients and stores them in the R2 bucket bound as `BUCKET`.
//
// Routes:
// - `PUT /replays/<install id>/<game id>`: a gzipped replay of at most 2 MiB. The
//   install id is 32 lowercase hex digits and the game id matches
//   `[A-Za-z0-9._-]{1,128}`. Stored at `replays/<UTC date>/<install id>/<game id>.json.gz`.
//   Answers 204.
// - `POST /bug-reports`: a zipped bug report of at most 64 MiB. Stored at
//   `bug-reports/<UTC date>/<id>.zip`, where the id is 128 random bits in hex. The
//   headers `X-Vellum-Commit` (40 hex digits), `X-Vellum-Platform` (`macos-arm64`,
//   `windows-x64`, `linux-x64`, `android`, `ios` or `other`) and `X-Vellum-Install` (32 hex digits,
//   optional) become the object's custom metadata `commit`, `platform` and `install`;
//   a header that does not match is left out. Answers 201 with `{"id": "<id>"}`.
//   These names match what the client's uploader (`vellum_telemetry`) sends. A body that
//   is under 22 bytes or does not start with `PK\x03\x04` or `PK\x05\x06` is 400, before
//   the daily limit is counted.
//
// Every request body needs a `Content-Length` (411 without one, 413 over the limit).
// Each client address may make 200 replay requests and 1000 bug-report requests per
// UTC day; over that the answer is 429 with `Retry-After` set to the seconds until
// the next UTC midnight (see `limits.mjs`, which needs the Worker secret `SALT`). The
// address, read from `CF-Connecting-IP`, is used only to name the day's counter by a
// salted hash. It is never stored, put in metadata, returned or logged, and this
// Worker writes no log lines at all.
//
// An unknown path is 404, a wrong method on a known path is 405, and a storage error
// (or a missing `SALT`) is 503 with a short fixed body.
//
// Retention: the deploy tool installs a lifecycle rule on the bucket that deletes
// every object 90 days after it was uploaded, covering `replays/`, `bug-reports/`
// and `counts/`. Nothing in this module deletes objects.
//
// Tests: `node --test tools/worker/intake/test`, which `tools/tests/test_worker_js.py`
// runs. Node 18 or later is needed and nothing is installed.

import { addressHash, admit, secondsToMidnight, utcDate } from "./limits.mjs";

export const REPLAY_MAX = 2 * 1024 * 1024;
export const REPORT_MAX = 64 * 1024 * 1024;
export const REPLAY_LIMIT = 200;
// A tester who files reports as fast as the owner does (up to 300 in one session) must not
// wait a day per 20 reports. At 1000 reports of about 15 MB each, one address can add about
// 15 GB a day to the bucket, which the 90-day lifecycle rule expires.
export const REPORT_LIMIT = 1000;

const INSTALL = /^[0-9a-f]{32}$/;
const GAME = /^[A-Za-z0-9._-]{1,128}$/;
const COMMIT = /^[0-9a-fA-F]{40}$/;
const PLATFORMS = new Set(["macos-arm64", "windows-x64", "linux-x64", "android", "ios", "other"]);

function answer(status, body = null, headers = {}) {
  return new Response(body, { status, headers });
}

const unavailable = () => answer(503, "storage unavailable\n");

/** The declared body length, or a response refusing the request. */
function declaredLength(request, max) {
  const header = request.headers.get("Content-Length");
  if (header === null || !/^\d+$/.test(header)) return answer(411, "Content-Length required\n");
  const length = Number(header);
  if (length > max) return answer(413, "body too large\n");
  return length;
}

function randomId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** Counts the request against its daily limit; a response if it is refused. */
async function overLimit(request, env, now, kind, limit) {
  const date = utcDate(now);
  const address = request.headers.get("CF-Connecting-IP") ?? "unknown";
  const hash = await addressHash(address, env.SALT, date);
  if (await admit(env.BUCKET, { kind, limit, hash, date })) return null;
  return answer(429, "daily limit reached\n", {
    "Retry-After": String(secondsToMidnight(now)),
  });
}

async function replay(request, env, now, install, game) {
  if (!INSTALL.test(install) || !GAME.test(game)) return answer(400, "bad replay path\n");
  const length = declaredLength(request, REPLAY_MAX);
  if (length instanceof Response) return length;
  const refused = await overLimit(request, env, now, "replay", REPLAY_LIMIT);
  if (refused) return refused;
  const body = new Uint8Array(await request.arrayBuffer());
  if (body.length > REPLAY_MAX) return answer(413, "body too large\n");
  if (body.length < 2 || body[0] !== 0x1f || body[1] !== 0x8b) {
    return answer(400, "replay is not gzip\n");
  }
  await env.BUCKET.put(`replays/${utcDate(now)}/${install}/${game}.json.gz`, body, {
    httpMetadata: { contentType: "application/gzip" },
  });
  return answer(204);
}

function reportMetadata(headers) {
  const metadata = {};
  const commit = headers.get("X-Vellum-Commit");
  if (commit !== null && COMMIT.test(commit)) metadata.commit = commit.toLowerCase();
  const platform = headers.get("X-Vellum-Platform");
  if (platform !== null && PLATFORMS.has(platform)) metadata.platform = platform;
  const install = headers.get("X-Vellum-Install");
  if (install !== null && /^[0-9a-fA-F]{32}$/.test(install)) {
    metadata.install = install.toLowerCase();
  }
  return metadata;
}

/**
 * Whether `body` can be a zip: at least 22 bytes (an empty archive is one 22-byte
 * end-of-central-directory record) and it starts with a local file header (`PK\x03\x04`)
 * or an end-of-central-directory record (`PK\x05\x06`).
 */
function looksLikeZip(body) {
  if (body.length < 22 || body[0] !== 0x50 || body[1] !== 0x4b) return false;
  return (body[2] === 3 && body[3] === 4) || (body[2] === 5 && body[3] === 6);
}

async function bugReport(request, env, now) {
  const length = declaredLength(request, REPORT_MAX);
  if (length instanceof Response) return length;
  // The body is checked before the daily limit is counted, so a refused body does not use up
  // the sender's limit.
  const body = new Uint8Array(await request.arrayBuffer());
  if (body.length > REPORT_MAX) return answer(413, "body too large\n");
  if (!looksLikeZip(body)) return answer(400, "bug report is not a zip\n");
  const refused = await overLimit(request, env, now, "bug-report", REPORT_LIMIT);
  if (refused) return refused;
  const id = randomId();
  await env.BUCKET.put(`bug-reports/${utcDate(now)}/${id}.zip`, body, {
    httpMetadata: { contentType: "application/zip" },
    customMetadata: reportMetadata(request.headers),
  });
  return answer(201, JSON.stringify({ id }), { "Content-Type": "application/json" });
}

/** Answers one request at the time `now`. Exported so tests can set the clock. */
export async function handle(request, env, now) {
  const path = new URL(request.url).pathname;
  const parts = path.split("/");
  try {
    if (parts.length === 4 && parts[1] === "replays") {
      if (request.method !== "PUT") return answer(405, null, { Allow: "PUT" });
      if (!env.SALT) return unavailable();
      return await replay(request, env, now, parts[2], parts[3]);
    }
    if (path === "/bug-reports") {
      if (request.method !== "POST") return answer(405, null, { Allow: "POST" });
      if (!env.SALT) return unavailable();
      return await bugReport(request, env, now);
    }
    return answer(404, "not found\n");
  } catch {
    return unavailable();
  }
}

export default {
  fetch(request, env) {
    return handle(request, env, new Date());
  },
};
