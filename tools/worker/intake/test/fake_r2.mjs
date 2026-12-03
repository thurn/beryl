// An in-memory stand-in for an R2 bucket binding, with the parts the intake Worker
// uses: `put` (with `onlyIf` on `etagMatches` and `etagDoesNotMatch`), `get`, `head`
// and `list`. Every call yields to the event loop first, so two requests started
// together interleave the way they can on Cloudflare. Setting `failing` makes every
// call throw, to stand for a storage outage.

async function bytesOf(value) {
  if (value === null || value === undefined) return new Uint8Array();
  if (typeof value === "string") return new TextEncoder().encode(value);
  if (value instanceof Uint8Array) return new Uint8Array(value);
  if (value instanceof ArrayBuffer) return new Uint8Array(value.slice(0));
  return new Uint8Array(await new Response(value).arrayBuffer());
}

function described(key, entry) {
  return {
    key,
    etag: entry.etag,
    size: entry.body.length,
    uploaded: entry.uploaded,
    httpMetadata: { ...entry.httpMetadata },
    customMetadata: { ...entry.customMetadata },
  };
}

export class FakeR2 {
  constructor() {
    this.objects = new Map();
    this.failing = false;
    this.version = 0;
  }

  async #enter() {
    await new Promise((resolve) => setImmediate(resolve));
    if (this.failing) throw new Error("fake R2 outage");
  }

  async put(key, value, options = {}) {
    await this.#enter();
    const body = await bytesOf(value);
    const existing = this.objects.get(key);
    const onlyIf = options.onlyIf ?? {};
    if (onlyIf.etagMatches !== undefined && existing?.etag !== onlyIf.etagMatches) return null;
    if (onlyIf.etagDoesNotMatch === "*" && existing) return null;
    if (
      onlyIf.etagDoesNotMatch !== undefined &&
      onlyIf.etagDoesNotMatch !== "*" &&
      existing?.etag === onlyIf.etagDoesNotMatch
    ) {
      return null;
    }
    const entry = {
      body,
      etag: `etag-${++this.version}`,
      uploaded: new Date(),
      httpMetadata: options.httpMetadata ?? {},
      customMetadata: options.customMetadata ?? {},
    };
    this.objects.set(key, entry);
    return described(key, entry);
  }

  async head(key) {
    await this.#enter();
    const entry = this.objects.get(key);
    return entry ? described(key, entry) : null;
  }

  async get(key) {
    await this.#enter();
    const entry = this.objects.get(key);
    if (!entry) return null;
    const body = entry.body;
    return {
      ...described(key, entry),
      body: new Response(body).body,
      arrayBuffer: async () => body.slice().buffer,
      text: async () => new TextDecoder().decode(body),
      json: async () => JSON.parse(new TextDecoder().decode(body)),
    };
  }

  async list({ prefix = "" } = {}) {
    await this.#enter();
    const objects = [...this.objects.keys()]
      .filter((key) => key.startsWith(prefix))
      .sort()
      .map((key) => described(key, this.objects.get(key)));
    return { objects, truncated: false, delimitedPrefixes: [] };
  }
}
