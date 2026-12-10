// Tests of the intake Worker (`../worker.mjs`) against an in-memory R2 bucket.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { handle, REPLAY_LIMIT, REPLAY_MAX, REPORT_LIMIT, REPORT_MAX } from "../worker.mjs";
import { ATTEMPTS } from "../limits.mjs";
import { FakeR2 } from "./fake_r2.mjs";

const BASE = "https://intake.example";
const INSTALL = "0123456789abcdef0123456789abcdef";
const COMMIT = "a".repeat(40);
const ADDRESS = "203.0.113.7";
const NOON = new Date("2026-12-02T12:00:00Z");
// A minimal zip: an empty end-of-central-directory record, 22 bytes.
const ZIP = new Uint8Array(22);
ZIP.set([0x50, 0x4b, 5, 6]);
const GZIP = new Uint8Array([0x1f, 0x8b, 8, 0, 1, 2, 3]);

let env;
let logged;
const originals = {};
const LEVELS = ["log", "info", "warn", "error", "debug", "trace"];

beforeEach(() => {
  env = { BUCKET: new FakeR2(), SALT: "test-salt" };
  logged = [];
  for (const level of LEVELS) {
    originals[level] = console[level];
    console[level] = (...args) => logged.push(args.map(String).join(" "));
  }
});

afterEach(() => {
  for (const level of LEVELS) console[level] = originals[level];
});

function putReplay(game = "game-1", { body = GZIP, address = ADDRESS, install = INSTALL } = {}) {
  return new Request(`${BASE}/replays/${install}/${game}`, {
    method: "PUT",
    headers: { "Content-Length": String(body.length), "CF-Connecting-IP": address },
    body,
  });
}

function postReport(headers = {}, body = ZIP) {
  return new Request(`${BASE}/bug-reports`, {
    method: "POST",
    headers: {
      "Content-Length": String(body.length),
      "CF-Connecting-IP": ADDRESS,
      "X-Vellum-Commit": COMMIT,
      "X-Vellum-Platform": "macos-arm64",
      ...headers,
    },
    body,
  });
}

/** A request whose body is a stream that would yield `length` bytes if read. */
function streamed(path, method, length) {
  let sent = 0;
  const body = new ReadableStream({
    pull(controller) {
      if (sent >= length) return controller.close();
      const chunk = new Uint8Array(Math.min(65536, length - sent));
      sent += chunk.length;
      controller.enqueue(chunk);
    },
  });
  return new Request(`${BASE}${path}`, {
    method,
    headers: { "Content-Length": String(length), "CF-Connecting-IP": ADDRESS },
    body,
    duplex: "half",
  });
}

async function keys(prefix = "") {
  return (await env.BUCKET.list({ prefix })).objects.map((o) => o.key);
}

test("an accepted replay lands under its documented key", async () => {
  const response = await handle(putReplay("g.1_x-y"), env, NOON);
  assert.equal(response.status, 204);
  const key = `replays/2026-12-02/${INSTALL}/g.1_x-y.json.gz`;
  assert.deepEqual(await keys("replays/"), [key]);
  const stored = await env.BUCKET.get(key);
  assert.deepEqual(new Uint8Array(await stored.arrayBuffer()), GZIP);
});

test("an accepted bug report lands under its key with its metadata", async () => {
  const response = await handle(postReport({ "X-Vellum-Install": INSTALL }), env, NOON);
  assert.equal(response.status, 201);
  const { id } = await response.json();
  assert.match(id, /^[0-9a-f]{32}$/);
  const stored = await env.BUCKET.head(`bug-reports/2026-12-02/${id}.zip`);
  assert.deepEqual(stored.customMetadata, {
    commit: COMMIT,
    platform: "macos-arm64",
    install: INSTALL,
  });
});

test("a bug report from linux-x64 keeps its platform metadata", async () => {
  const response = await handle(postReport({ "X-Vellum-Platform": "linux-x64" }), env, NOON);
  assert.equal(response.status, 201);
  const { id } = await response.json();
  const stored = await env.BUCKET.head(`bug-reports/2026-12-02/${id}.zip`);
  assert.deepEqual(stored.customMetadata, {
    commit: COMMIT,
    platform: "linux-x64",
  });
});

test("a bug report's malformed headers are dropped, not stored", async () => {
  const response = await handle(
    postReport({ "X-Vellum-Commit": "abc", "X-Vellum-Platform": "linux", "X-Vellum-Install": "zz" }),
    env,
    NOON,
  );
  assert.equal(response.status, 201);
  const { id } = await response.json();
  const stored = await env.BUCKET.head(`bug-reports/2026-12-02/${id}.zip`);
  assert.deepEqual(stored.customMetadata, {});
});

test("an oversized body is 413", async () => {
  const replay = streamed(`/replays/${INSTALL}/g`, "PUT", REPLAY_MAX + 1);
  assert.equal((await handle(replay, env, NOON)).status, 413);
  const report = streamed("/bug-reports", "POST", REPORT_MAX + 1);
  assert.equal((await handle(report, env, NOON)).status, 413);
  assert.deepEqual(await keys(), []);
});

test("a body without Content-Length is 411", async () => {
  const request = new Request(`${BASE}/bug-reports`, { method: "POST" });
  assert.equal((await handle(request, env, NOON)).status, 411);
});

test("a replay that is not gzip is 400", async () => {
  const response = await handle(putReplay("g", { body: new Uint8Array([1, 2, 3]) }), env, NOON);
  assert.equal(response.status, 400);
  assert.deepEqual(await keys("replays/"), []);
});

test("a bug report that is not a zip is 400 and does not use up the limit", async () => {
  const local = new Uint8Array(22);
  local.set([0x50, 0x4b, 3, 4]);
  assert.equal((await handle(postReport({}, local), env, NOON)).status, 201);
  const bad = [
    new Uint8Array(0),
    ZIP.slice(0, 21),
    new Uint8Array(22),
    new Uint8Array(22).fill(0x1f),
    Uint8Array.from(ZIP, (b, i) => (i === 3 ? 7 : b)),
  ];
  for (const body of bad) {
    const response = await handle(postReport({}, body), env, NOON);
    assert.equal(response.status, 400);
    assert.equal(await response.text(), "bug report is not a zip\n");
  }
  assert.equal((await keys("bug-reports/")).length, 1);
  const [counter] = await keys("counts/");
  assert.deepEqual(await (await env.BUCKET.get(counter)).json(), { "bug-report": 1 });
});

test("a bad install id or game id is 400", async () => {
  for (const install of ["0123", INSTALL.toUpperCase(), `${INSTALL}0`]) {
    assert.equal((await handle(putReplay("g", { install }), env, NOON)).status, 400);
  }
  assert.equal((await handle(putReplay("a".repeat(129)), env, NOON)).status, 400);
  assert.equal((await handle(putReplay("a%20b"), env, NOON)).status, 400);
});

test("unknown paths are 404 and wrong methods are 405", async () => {
  assert.equal((await handle(new Request(`${BASE}/`), env, NOON)).status, 404);
  assert.equal((await handle(new Request(`${BASE}/replays/x`), env, NOON)).status, 404);
  const get = new Request(`${BASE}/replays/${INSTALL}/g`);
  assert.equal((await handle(get, env, NOON)).status, 405);
  assert.equal((await handle(new Request(`${BASE}/bug-reports`), env, NOON)).status, 405);
});

test("a storage error is 503 with a fixed body", async () => {
  env.BUCKET.failing = true;
  const response = await handle(putReplay(), env, NOON);
  assert.equal(response.status, 503);
  assert.equal(await response.text(), "storage unavailable\n");
});

test("the 201st replay request of a day is 429 until the next UTC day", async () => {
  for (let i = 0; i < REPLAY_LIMIT; i++) {
    assert.equal((await handle(putReplay(`g${i}`), env, NOON)).status, 204);
  }
  const refused = await handle(putReplay("over"), env, NOON);
  assert.equal(refused.status, 429);
  assert.equal(refused.headers.get("Retry-After"), String(12 * 3600));
  const other = await handle(putReplay("other", { address: "198.51.100.1" }), env, NOON);
  assert.equal(other.status, 204);
  const tomorrow = new Date("2026-12-03T00:00:01Z");
  assert.equal((await handle(putReplay("next"), env, tomorrow)).status, 204);
  assert.equal((await keys("replays/2026-12-03/")).length, 1);
});

test("an address may post more than 20 bug reports a day, up to the report limit", async () => {
  assert.ok(REPORT_LIMIT > 20);
  for (let i = 0; i < 25; i++) {
    assert.equal((await handle(postReport(), env, NOON)).status, 201);
  }
});

test("two concurrent requests on one counter both count", async () => {
  const answers = await Promise.all([
    handle(putReplay("a"), env, NOON),
    handle(putReplay("b"), env, NOON),
  ]);
  assert.deepEqual(answers.map((r) => r.status), [204, 204]);
  const [counter] = await keys("counts/");
  assert.deepEqual(await (await env.BUCKET.get(counter)).json(), { replay: 2 });
});

test("a request is allowed after every conditional put conflicts", async () => {
  const put = env.BUCKET.put.bind(env.BUCKET);
  let conflicts = 0;
  env.BUCKET.put = async (key, value, options) => {
    if (key.startsWith("counts/")) {
      conflicts++;
      return null;
    }
    return put(key, value, options);
  };
  assert.equal((await handle(putReplay(), env, NOON)).status, 204);
  assert.equal(conflicts, ATTEMPTS);
});

test("no object, metadata value or log line holds the address", async () => {
  await handle(putReplay(), env, NOON);
  await handle(postReport({ "X-Vellum-Install": INSTALL }), env, NOON);
  for (let i = 0; i < 21; i++) await handle(postReport(), env, NOON);
  const seen = [];
  for (const key of await keys()) {
    const object = await env.BUCKET.get(key);
    seen.push(key, await object.text(), JSON.stringify(object.customMetadata));
    seen.push(JSON.stringify(object.httpMetadata));
  }
  assert.ok(seen.length > 0);
  for (const text of [...seen, ...logged]) assert.ok(!text.includes(ADDRESS), text);
  assert.deepEqual(logged, []);
});
