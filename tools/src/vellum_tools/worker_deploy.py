"""`vl worker`: deploys the intake Worker (`tools/worker/intake/worker.mjs`) and its R2 bucket
through Cloudflare's API, with only the standard library.

`deploy` runs these calls in order (`--dry-run` prints them and sends nothing):

1. `GET  /accounts/<id>/r2/buckets/vellum-reports`, then `POST /accounts/<id>/r2/buckets` with
   `{"name": ...}` when the answer is 404.
2. `PUT  /accounts/<id>/r2/buckets/vellum-reports/lifecycle`: two rules, one deleting every
   object 90 days after upload and one deleting the `counts/` prefix (the rate limiter's daily
   counters) after 2 days. The call replaces the bucket's whole rule list, so repeating it is
   harmless.
3. `PUT  /accounts/<id>/workers/scripts/vellum-intake`: a multipart upload whose `metadata` part
   names the module, the compatibility date, an R2 binding `BUCKET` (the name the Worker reads
   as `env.BUCKET`) and the secret binding `SALT`.
4. `GET  /accounts/<id>/workers/subdomain` and `POST /accounts/<id>/workers/scripts/vellum-intake/
   subdomain` with `{"enabled": true}`, then the URL `https://vellum-intake.<subdomain>.workers.dev`
   is printed.

`status` uses GET calls only. The first deploy generates `worker_salt` with
`secrets.token_hex(32)` and appends it to the secrets file, whose mode is left as it was. The salt
and the API token are never printed: the token is sent only in the `Authorization` header.

Credentials. `cloudflare_api_token` is kept on jarvis only. `vl intake reports` reads the bucket
with separate read-only keys, `r2_reports_access_key_id` and `r2_reports_secret_access_key`, so a
machine that reads reports never holds a token that can change the Worker.

The paths and bodies were checked against Cloudflare's API reference. Two are not confirmed by it:
the per-script `workers.dev` switch (the reference page for it was not found, so `POST` with
`{"enabled": true}` is from memory) and the 404 status that `GET` on an absent bucket answers.
"""

from __future__ import annotations

import argparse
import email.encoders
import email.policy
import json
import secrets as random_secrets
import sys
import urllib.error
import urllib.request
from email.mime.base import MIMEBase
from email.mime.multipart import MIMEMultipart
from pathlib import Path
from typing import Any

from . import secrets

API = "https://api.cloudflare.com/client/v4"
BUCKET = "vellum-reports"
SCRIPT = "vellum-intake"
MODULE = "worker.mjs"
# The Worker does not use any API newer than this.
COMPATIBILITY_DATE = "2025-01-01"
DAY = 24 * 60 * 60
WORKER_DIR: Path = Path(__file__).resolve().parents[2] / "worker" / "intake"
WORKER_FILE: Path = WORKER_DIR / MODULE

TOKEN_HELP = """worker: cloudflare_api_token is not set in the secrets file ({source}).
Create an API token in the Cloudflare dashboard: My Profile > API Tokens > Create Token >
Create Custom Token. Give it these permissions, with the account scope set to the account
that holds the bucket:
  Account | Workers Scripts | Edit
  Account | Workers R2 Storage | Edit
Then put it in the secrets file as cloudflare_api_token = "..." and set r2_account_id to the
account's ID (the dashboard's account home, under the account name's menu). Keep the token on
jarvis only."""


class ApiError(Exception):
    """A call failed. The message names the call and Cloudflare's error text, never a header."""

    def __init__(self, message: str, status: int = 0) -> None:
        super().__init__(message)
        self.status = status


def lifecycle_rules() -> list[dict[str, Any]]:
    def rule(name: str, prefix: str, days: int) -> dict[str, Any]:
        return {
            "id": name,
            "enabled": True,
            "conditions": {"prefix": prefix},
            "deleteObjectsTransition": {
                "condition": {"type": "Age", "maxAge": days * DAY}
            },
        }

    return [rule("expire-90-days", "", 90), rule("expire-counts-2-days", "counts/", 2)]


def worker_modules() -> dict[str, bytes]:
    """Every module the Worker is made of: the `.mjs` files beside `MODULE` (the main module
    imports the others, and Cloudflare rejects an upload that lacks one), main module first.
    """
    names = sorted(p.name for p in WORKER_FILE.parent.glob("*.mjs") if p.name != MODULE)
    return {n: (WORKER_FILE.parent / n).read_bytes() for n in [MODULE, *names]}


def multipart_body(
    metadata: dict[str, Any], modules: dict[str, bytes]
) -> tuple[str, bytes]:
    """The upload's content type and body: the `metadata` part, then one part per module, each
    named and filed under its file name."""
    top = MIMEMultipart("form-data", policy=email.policy.HTTP)
    meta = MIMEBase("application", "json", policy=email.policy.HTTP)
    meta.set_payload(json.dumps(metadata).encode("ascii"))
    email.encoders.encode_noop(meta)
    meta.add_header("Content-Disposition", "form-data", name="metadata")
    top.attach(meta)
    for name, script in modules.items():
        module = MIMEBase("application", "javascript+module", policy=email.policy.HTTP)
        module.set_payload(script)
        email.encoders.encode_noop(module)
        module.add_header("Content-Disposition", "form-data", name=name, filename=name)
        top.attach(module)
    raw = top.as_bytes()
    # The generator writes the top-level headers first; the HTTP request carries those itself.
    body = raw.split(b"\r\n\r\n", 1)[1]
    return top.get_content_type() + f'; boundary="{top.get_boundary()}"', body


class Client:
    """Calls Cloudflare's API at `base`. The token is held here and used only for the header."""

    def __init__(self, base: str, token: str, account: str) -> None:
        self.base: str = base.rstrip("/")
        self._token: str = token
        self.account: str = account

    def call(
        self,
        method: str,
        path: str,
        body: bytes | None = None,
        content_type: str = "application/json",
        ok_status: tuple[int, ...] = (),
    ) -> Any:
        """The response's `result`. A status in `ok_status` returns None instead of raising."""
        request = urllib.request.Request(
            f"{self.base}/accounts/{self.account}{path}",
            data=body,
            method=method,
            headers={
                "Authorization": f"Bearer {self._token}",
                "Content-Type": content_type,
                "Accept": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                payload = response.read()
        except urllib.error.HTTPError as e:
            if e.code in ok_status:
                return None
            raise ApiError(f"{method} {path}: {describe(e.read())}", e.code) from None
        except urllib.error.URLError as e:
            raise ApiError(f"{method} {path}: {e.reason}") from None
        try:
            data = json.loads(payload)
        except ValueError:
            raise ApiError(f"{method} {path}: the answer is not JSON") from None
        if not isinstance(data, dict) or not data.get("success", False):
            raise ApiError(f"{method} {path}: {describe(payload)}")
        return data.get("result")

    def json_call(self, method: str, path: str, body: Any = None, **kw: Any) -> Any:
        data = None if body is None else json.dumps(body).encode()
        return self.call(method, path, data, **kw)


def describe(payload: bytes) -> str:
    """Cloudflare's error messages from a response body, or a fixed text."""
    try:
        errors = json.loads(payload).get("errors", [])
        text = "; ".join(f"{e.get('code')}: {e.get('message')}" for e in errors)
    except (ValueError, AttributeError, TypeError):
        text = ""
    return text or "the call failed"


def plan(account: str) -> list[str]:
    """The calls a deploy makes, in order, as `METHOD path` lines."""
    a = f"/accounts/{account}"
    return [
        f"GET  {a}/r2/buckets/{BUCKET}",
        f"POST {a}/r2/buckets   (only when the bucket is absent)",
        f"PUT  {a}/r2/buckets/{BUCKET}/lifecycle",
        f"PUT  {a}/workers/scripts/{SCRIPT}   (multipart: metadata, every .mjs module)",
        f"GET  {a}/workers/subdomain",
        f"POST {a}/workers/scripts/{SCRIPT}/subdomain",
    ]


def salt(have: secrets.Secrets, path: Path) -> str:
    """The Worker's salt: the stored one, or a new one appended to the secrets file."""
    if have.has("worker_salt"):
        return str(have.get("worker_salt"))
    value = random_secrets.token_hex(32)
    # Appending keeps the file's mode. A file with no final newline gets one first.
    text = path.read_text(encoding="utf-8") if path.exists() else ""
    prefix = "" if not text or text.endswith("\n") else "\n"
    with path.open("a", encoding="utf-8") as f:
        f.write(f'{prefix}worker_salt = "{value}"\n')
    return value


def load_secrets() -> tuple[secrets.Secrets, Path] | None:
    try:
        return secrets.load(), secrets.default_path()
    except secrets.SecretsError as e:
        print(f"worker: {e}", file=sys.stderr)
        return None


def deploy_cmd(args: argparse.Namespace) -> int:
    if args.dry_run:
        loaded = load_secrets()
        account = "<r2_account_id>"
        if loaded is not None and loaded[0].has("r2_account_id"):
            account = str(loaded[0].get("r2_account_id"))
        print("worker deploy (dry run, nothing is sent):")
        for line in plan(account):
            print(f"  {line}")
        return 0
    loaded = load_secrets()
    if loaded is None:
        return 1
    have, path = loaded
    if not have.has("cloudflare_api_token"):
        print(TOKEN_HELP.format(source=have.source), file=sys.stderr)
        return 1
    if not have.has("r2_account_id"):
        print("worker: r2_account_id is not set in the secrets file", file=sys.stderr)
        return 1
    client = Client(
        args.api, str(have.get("cloudflare_api_token")), str(have.get("r2_account_id"))
    )
    try:
        return deploy(client, salt(have, path))
    except ApiError as e:
        print(f"worker: {e}", file=sys.stderr)
        return 1


def deploy(client: Client, salt_value: str) -> int:
    if client.json_call("GET", f"/r2/buckets/{BUCKET}", ok_status=(404,)) is None:
        client.json_call("POST", "/r2/buckets", {"name": BUCKET})
        print(f"created bucket {BUCKET}")
    else:
        print(f"bucket {BUCKET} exists")
    client.json_call(
        "PUT", f"/r2/buckets/{BUCKET}/lifecycle", {"rules": lifecycle_rules()}
    )
    print("lifecycle rules set: 90 days, and 2 days under counts/")
    metadata = {
        "main_module": MODULE,
        "compatibility_date": COMPATIBILITY_DATE,
        "bindings": [
            {"type": "r2_bucket", "name": "BUCKET", "bucket_name": BUCKET},
            {"type": "secret_text", "name": "SALT", "text": salt_value},
        ],
    }
    content_type, body = multipart_body(metadata, worker_modules())
    client.call("PUT", f"/workers/scripts/{SCRIPT}", body, content_type=content_type)
    print(f"uploaded script {SCRIPT}")
    client.json_call("POST", f"/workers/scripts/{SCRIPT}/subdomain", {"enabled": True})
    account = client.json_call("GET", "/workers/subdomain") or {}
    host = account.get("subdomain")
    if not host:
        print(
            "worker: the account has no workers.dev subdomain yet: choose one in the "
            "dashboard under Workers & Pages",
            file=sys.stderr,
        )
        return 1
    print(f"https://{SCRIPT}.{host}.workers.dev")
    return 0


def status_cmd(args: argparse.Namespace) -> int:
    loaded = load_secrets()
    if loaded is None:
        return 1
    have = loaded[0]
    if not have.has("cloudflare_api_token") or not have.has("r2_account_id"):
        print(TOKEN_HELP.format(source=have.source), file=sys.stderr)
        return 1
    client = Client(
        args.api, str(have.get("cloudflare_api_token")), str(have.get("r2_account_id"))
    )
    try:
        bucket = client.json_call("GET", f"/r2/buckets/{BUCKET}", ok_status=(404,))
        print(f"bucket {BUCKET}: {'present' if bucket else 'absent'}")
        rules: list[Any] = []
        if bucket:
            found = client.json_call(
                "GET", f"/r2/buckets/{BUCKET}/lifecycle", ok_status=(404,)
            )
            rules = (found or {}).get("rules", [])
        print(
            f"lifecycle rules: {', '.join(str(r.get('id')) for r in rules) or 'none'}"
        )
        scripts = client.json_call("GET", "/workers/scripts") or []
        mine = [s for s in scripts if s.get("id") == SCRIPT]
        if mine:
            print(f"script {SCRIPT}: present, modified {mine[0].get('modified_on')}")
        else:
            print(f"script {SCRIPT}: absent")
    except ApiError as e:
        print(f"worker: {e}", file=sys.stderr)
        return 1
    return 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("worker", help="deploy the intake Worker and its bucket")
    p.add_argument("--api", default=API, help="the Cloudflare API's base URL")
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser("deploy", help="create the bucket and upload the Worker")
    v.add_argument("--dry-run", action="store_true", help="print the calls, send none")
    v.set_defaults(func=deploy_cmd)
    v = verbs.add_parser("status", help="what exists now (GET calls only)")
    v.set_defaults(func=status_cmd)
