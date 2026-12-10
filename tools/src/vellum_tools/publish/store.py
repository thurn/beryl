"""The object store the publishing tools write to. The R2 client implements `Store`."""

from __future__ import annotations

import hashlib
from typing import Protocol

# `if_match` value for `put` that means "only if the key does not exist yet".
MUST_NOT_EXIST = ""


class PreconditionFailed(Exception):
    """A conditional `put` found a different etag than the caller read."""


class Store(Protocol):
    def get(self, key: str) -> tuple[bytes, str] | None:
        """The bytes and etag of `key`, or None when it is absent."""
        ...

    def put(
        self,
        key: str,
        data: bytes,
        content_type: str,
        cache_control: str,
        if_match: str | None = None,
    ) -> str:
        """Writes `key` and returns its new etag. With `if_match` an etag, writes only if the
        key still has it; with `MUST_NOT_EXIST`, only if the key is absent. Otherwise raises
        `PreconditionFailed`."""
        ...

    def exists(self, key: str) -> bool: ...

    def head_meta(self, key: str) -> dict[str, str] | None:
        """The custom metadata of `key` (`x-amz-meta-<name>` headers, by `<name>`), or None
        when it is absent."""
        ...

    def stat(self, key: str) -> tuple[int, str] | None:
        """The size in bytes and the HTTP `Last-Modified` date of `key`, or None when it is
        absent."""
        ...

    def list(self, prefix: str) -> list[str]: ...

    def delete(self, key: str) -> None: ...


class MemoryStore:
    """A `Store` in memory, for tests."""

    def __init__(self) -> None:
        self.objects: dict[str, tuple[bytes, str, str, str]] = {}
        # Custom metadata by key, which tests set directly.
        self.metadata: dict[str, dict[str, str]] = {}
        # `Last-Modified` dates by key, which tests set directly.
        self.modified: dict[str, str] = {}

    def get(self, key: str) -> tuple[bytes, str] | None:
        found = self.objects.get(key)
        return None if found is None else (found[0], found[1])

    def put(
        self,
        key: str,
        data: bytes,
        content_type: str,
        cache_control: str,
        if_match: str | None = None,
    ) -> str:
        current = self.objects.get(key)
        if if_match == MUST_NOT_EXIST and current is not None:
            raise PreconditionFailed(key)
        if if_match and (current is None or current[1] != if_match):
            raise PreconditionFailed(key)
        etag = hashlib.md5(data).hexdigest()
        self.objects[key] = (data, etag, content_type, cache_control)
        return etag

    def exists(self, key: str) -> bool:
        return key in self.objects

    def head_meta(self, key: str) -> dict[str, str] | None:
        if key not in self.objects:
            return None
        return dict(self.metadata.get(key, {}))

    def stat(self, key: str) -> tuple[int, str] | None:
        found = self.objects.get(key)
        return None if found is None else (len(found[0]), self.modified.get(key, ""))

    def list(self, prefix: str) -> list[str]:
        return sorted(k for k in self.objects if k.startswith(prefix))

    def delete(self, key: str) -> None:
        self.objects.pop(key, None)
        self.metadata.pop(key, None)
