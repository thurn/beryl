"""A client for Cloudflare R2's S3-compatible API, written with the standard library.

Requests are signed with AWS Signature Version 4, so tools need no `boto3`. R2 serves the
bucket at `https://<account>.r2.cloudflarestorage.com/<bucket>/<key>` (path style) and takes
the region name `auto`. Cache lifetimes are chosen by the caller and only sent from here.
"""

from __future__ import annotations

import datetime
import email.message
import hashlib
import hmac
import http.client
import logging
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path

from ..secrets import Secrets
from .store import MUST_NOT_EXIST, PreconditionFailed

log: logging.Logger = logging.getLogger(__name__)

ALGORITHM: str = "AWS4-HMAC-SHA256"
REGION: str = "auto"
SERVICE: str = "s3"
# R2 accepts one PUT of up to 5 GiB, so files are never uploaded in parts.
RETRIES: int = 3
BACKOFF_SECONDS: float = 0.2
CHUNK: int = 1 << 20
EMPTY_SHA256: str = hashlib.sha256(b"").hexdigest()
# A query as (name, value) pairs. `R2Store.list` shadows the builtin inside the class body, so
# annotations after it use this alias.
Query = list[tuple[str, str]]


class R2Error(Exception):
    """A request failed for a reason other than an absent key or a failed precondition."""


def _hmac(key: bytes, message: str) -> bytes:
    return hmac.new(key, message.encode("utf-8"), hashlib.sha256).digest()


def _quote(text: str, safe: str = "") -> str:
    return urllib.parse.quote(text, safe="-_.~" + safe)


def signing_key(secret: str, date: str, region: str, service: str) -> bytes:
    """The key derived from the secret for one day, region and service."""
    key = _hmac(("AWS4" + secret).encode("utf-8"), date)
    for part in (region, service, "aws4_request"):
        key = _hmac(key, part)
    return key


def canonical_request(
    method: str,
    path: str,
    query: list[tuple[str, str]],
    headers: dict[str, str],
    payload_hash: str,
) -> tuple[str, str]:
    """Returns the canonical request and the semicolon-joined list of signed header names."""
    canonical_query = "&".join(
        f"{k}={v}" for k, v in sorted((_quote(k), _quote(v)) for k, v in query)
    )
    lowered = {k.lower(): " ".join(v.split()) for k, v in headers.items()}
    names = sorted(lowered)
    canonical_headers = "".join(f"{n}:{lowered[n]}\n" for n in names)
    signed = ";".join(names)
    request = "\n".join(
        [
            method,
            _quote(path, "/"),
            canonical_query,
            canonical_headers,
            signed,
            payload_hash,
        ]
    )
    return request, signed


def authorization(
    method: str,
    path: str,
    query: list[tuple[str, str]],
    headers: dict[str, str],
    payload_hash: str,
    access_key_id: str,
    secret_access_key: str,
    amz_date: str,
    region: str = REGION,
    service: str = SERVICE,
) -> str:
    """The `Authorization` header value for a request. `headers` holds every header to sign,
    including `Host` and `x-amz-date`."""
    request, signed = canonical_request(method, path, query, headers, payload_hash)
    date = amz_date[:8]
    scope = f"{date}/{region}/{service}/aws4_request"
    to_sign = "\n".join(
        [
            ALGORITHM,
            amz_date,
            scope,
            hashlib.sha256(request.encode("utf-8")).hexdigest(),
        ]
    )
    key = signing_key(secret_access_key, date, region, service)
    signature = hmac.new(key, to_sign.encode("utf-8"), hashlib.sha256).hexdigest()
    return (
        f"{ALGORITHM} Credential={access_key_id}/{scope}, "
        f"SignedHeaders={signed}, Signature={signature}"
    )


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(CHUNK):
            digest.update(chunk)
    return digest.hexdigest()


class R2Store:
    """A `Store` backed by one R2 bucket."""

    def __init__(
        self,
        account_id: str,
        bucket: str,
        access_key_id: str,
        secret_access_key: str,
        endpoint: str | None = None,
        now: Callable[[], datetime.datetime] | None = None,
        sleep: Callable[[float], None] = time.sleep,
        timeout: float = 300.0,
    ) -> None:
        self._endpoint: str = (
            endpoint or f"https://{account_id}.r2.cloudflarestorage.com"
        )
        self._host: str = urllib.parse.urlsplit(self._endpoint).netloc
        self._bucket: str = bucket
        self._access_key_id: str = access_key_id
        self._secret: str = secret_access_key
        self._now: Callable[[], datetime.datetime] = now or (
            lambda: datetime.datetime.now(datetime.timezone.utc)
        )
        self._sleep: Callable[[float], None] = sleep
        self._timeout: float = timeout

    def __repr__(self) -> str:
        return f"R2Store(bucket={self._bucket!r})"

    @classmethod
    def from_secrets(cls, secrets: Secrets) -> R2Store:
        """Raises `secrets.NotConfigured` when a key is absent."""
        return cls(
            secrets.get("r2_account_id"),
            secrets.get("r2_bucket"),
            secrets.get("r2_access_key_id"),
            secrets.get("r2_secret_access_key"),
        )

    # -- the Store interface -------------------------------------------------------------

    def get(self, key: str) -> tuple[bytes, str] | None:
        response = self._request("GET", key, ok=(404,))
        if response is None:
            return None
        status, headers, body = response
        return (body, headers.get("ETag", "").strip('"')) if status == 200 else None

    def put(
        self,
        key: str,
        data: bytes,
        content_type: str,
        cache_control: str,
        if_match: str | None = None,
    ) -> str:
        return self._put(
            key,
            data,
            hashlib.sha256(data).hexdigest(),
            len(data),
            content_type,
            cache_control,
            if_match,
        )

    def put_file(
        self,
        key: str,
        path: Path,
        content_type: str,
        cache_control: str,
        if_match: str | None = None,
    ) -> str:
        """Streams the file from disk in one PUT, sending its SHA-256."""
        path = Path(path)
        return self._put(
            key,
            path,
            file_sha256(path),
            path.stat().st_size,
            content_type,
            cache_control,
            if_match,
        )

    def exists(self, key: str) -> bool:
        return self._request("HEAD", key, ok=(404,))[0] == 200  # type: ignore[index]

    def head_meta(self, key: str) -> dict[str, str] | None:
        status, headers, _ = self._request("HEAD", key, ok=(404,))  # type: ignore[misc]
        if status != 200:
            return None
        prefix = "x-amz-meta-"
        return {
            name.lower().removeprefix(prefix): value
            for name, value in headers.items()
            if name.lower().startswith(prefix)
        }

    def stat(self, key: str) -> tuple[int, str] | None:
        status, headers, _ = self._request("HEAD", key, ok=(404,))  # type: ignore[misc]
        if status != 200:
            return None
        lowered = {name.lower(): value for name, value in headers.items()}
        return int(lowered.get("content-length", "0")), lowered.get("last-modified", "")

    def list(self, prefix: str) -> list[str]:
        keys: list[str] = []
        token: str | None = None
        while True:
            query = [("list-type", "2"), ("prefix", prefix)]
            if token:
                query.append(("continuation-token", token))
            _, _, body = self._request("GET", None, query=query)  # type: ignore[misc]
            root = ET.fromstring(body)
            for element in root.iter():
                tag = element.tag.rsplit("}", 1)[-1]
                if tag == "Contents":
                    for child in element:
                        if child.tag.rsplit("}", 1)[-1] == "Key":
                            keys.append(child.text or "")
            fields = {e.tag.rsplit("}", 1)[-1]: e.text for e in root}
            token = fields.get("NextContinuationToken")
            if fields.get("IsTruncated") != "true" or not token:
                return keys

    def delete(self, key: str) -> None:
        self._request("DELETE", key, ok=(404,))

    # -- requests ------------------------------------------------------------------------

    def _put(
        self,
        key: str,
        body: bytes | Path,
        payload_hash: str,
        length: int,
        content_type: str,
        cache_control: str,
        if_match: str | None,
    ) -> str:
        extra = {"Content-Type": content_type, "Cache-Control": cache_control}
        if if_match == MUST_NOT_EXIST:
            extra["If-None-Match"] = "*"
        elif if_match:
            extra["If-Match"] = f'"{if_match}"'
        _, headers, _ = self._request(  # type: ignore[misc]
            "PUT", key, extra=extra, body=body, payload_hash=payload_hash, length=length
        )
        return headers.get("ETag", "").strip('"')

    def _request(
        self,
        method: str,
        key: str | None,
        query: Query | None = None,
        extra: dict[str, str] | None = None,
        body: bytes | Path | None = None,
        payload_hash: str = EMPTY_SHA256,
        length: int = 0,
        ok: tuple[int, ...] = (),
    ) -> tuple[int, email.message.Message[str, str], bytes] | None:
        """Sends a signed request with retries. Returns None for a status in `ok` that is
        not a success (an absent key), except that HEAD returns its status for the caller.
        """
        path = f"/{self._bucket}" + ("" if key is None else f"/{key}")
        query = query or []
        last = "no attempt"
        for attempt in range(RETRIES + 1):
            if attempt:
                self._sleep(BACKOFF_SECONDS * 2 ** (attempt - 1))
            amz_date = self._now().strftime("%Y%m%dT%H%M%SZ")
            headers = {
                "Host": self._host,
                "x-amz-content-sha256": payload_hash,
                "x-amz-date": amz_date,
                **(extra or {}),
            }
            headers["Authorization"] = authorization(
                method, path, query, headers, payload_hash,
                self._access_key_id, self._secret, amz_date,
            )  # fmt: skip
            url = self._endpoint + _quote(path, "/")
            if query:
                url += "?" + "&".join(f"{_quote(k)}={_quote(v)}" for k, v in query)
            data = None
            file = None
            if isinstance(body, Path):
                file = open(body, "rb")
                data = file
            elif body is not None:
                data = body
            if data is not None:
                headers["Content-Length"] = str(length)
            request = urllib.request.Request(
                url, data=data, method=method, headers=headers
            )
            try:
                with urllib.request.urlopen(request, timeout=self._timeout) as response:
                    result = response.status, response.headers, response.read()
                log.info("%s %s -> %d", method, path, result[0])
                return result
            except urllib.error.HTTPError as e:
                status = e.code
                e.read()
                log.info("%s %s -> %d", method, path, status)
                if status == 412:
                    raise PreconditionFailed(key) from None
                if status in ok:
                    return (status, e.headers, b"") if method == "HEAD" else None
                if status < 500:
                    raise R2Error(
                        f"{method} {path} failed with status {status}"
                    ) from None
                last = f"status {status}"
            except (urllib.error.URLError, OSError, http.client.HTTPException) as e:
                last = type(e).__name__
                log.info("%s %s failed: %s", method, path, last)
            finally:
                if file is not None:
                    file.close()
        raise R2Error(f"{method} {path} failed after {RETRIES + 1} attempts ({last})")
