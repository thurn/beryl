"""The minisign file formats the signed manifest uses, with the legacy algorithm `Ed`.

`Ed` is plain Ed25519 over the file's bytes. Minisign's default `ED` signs a BLAKE2b hash instead,
and is refused here and by the game's reader. The secret key file is the unencrypted layout the
reader's test key uses: the line `untrusted comment:` and then base64 of `Ed`, the 8-byte key id
and the 32-byte seed. The file is mode 600 on the machine; the scrypt-encrypted form is not
implemented.

A signature file is four lines: `untrusted comment: ...`, base64 of `Ed`, the key id and the 64
byte signature, `trusted comment: ...`, and base64 of the 64-byte global signature, which signs
the signature followed by the trusted comment's bytes.
"""

from __future__ import annotations

import base64
import binascii
import os
from dataclasses import dataclass

from . import ed25519

ALGORITHM: bytes = b"Ed"


class FormatError(ValueError):
    """A key or signature file is malformed, or uses another algorithm."""


@dataclass(frozen=True)
class PublicKey:
    key_id: bytes
    key: bytes

    def line(self) -> str:
        return base64.b64encode(ALGORITHM + self.key_id + self.key).decode()

    def file_text(self, comment: str = "vellum public key") -> str:
        return f"untrusted comment: {comment}\n{self.line()}\n"


@dataclass(frozen=True)
class SecretKey:
    key_id: bytes
    seed: bytes

    def public(self) -> PublicKey:
        return PublicKey(self.key_id, ed25519.public_key(self.seed))

    def file_text(self, comment: str = "vellum secret key") -> str:
        blob = base64.b64encode(ALGORITHM + self.key_id + self.seed).decode()
        return f"untrusted comment: {comment}\n{blob}\n"


def _decode(line: str, length: int, what: str) -> bytes:
    try:
        raw = base64.b64decode(line, validate=True)
    except (binascii.Error, ValueError):
        raise FormatError(f"the {what} is not base64") from None
    if len(raw) != length:
        raise FormatError(f"the {what} is not {length} bytes")
    if raw[:2] != ALGORITHM:
        raise FormatError(f"the {what}'s algorithm {raw[:2]!r} is not Ed")
    return raw


def _body_lines(text: str) -> list[str]:
    lines = [line.strip() for line in text.splitlines()]
    return [x for x in lines if x and not x.startswith("untrusted comment:")]


def parse_public_key(text: str) -> PublicKey:
    """A public key file, or its base64 line alone."""
    lines = _body_lines(text)
    if len(lines) != 1:
        raise FormatError("a public key is one line of base64")
    raw = _decode(lines[0], 42, "public key")
    return PublicKey(raw[2:10], raw[10:])


def parse_secret_key(text: str) -> SecretKey:
    lines = _body_lines(text)
    if len(lines) != 1:
        raise FormatError("a secret key is one line of base64")
    raw = _decode(lines[0], 42, "secret key")
    return SecretKey(raw[2:10], raw[10:])


def generate() -> SecretKey:
    return SecretKey(os.urandom(8), ed25519.generate_seed())


def sign(
    secret: SecretKey,
    message: bytes,
    trusted_comment: str,
    untrusted_comment: str = "signature from vellum key",
) -> bytes:
    """A signature file of `message`."""
    signature = ed25519.sign(secret.seed, message)
    blob = base64.b64encode(ALGORITHM + secret.key_id + signature).decode()
    global_sig = ed25519.sign(secret.seed, signature + trusted_comment.encode())
    global_line = base64.b64encode(global_sig).decode()
    return (
        f"untrusted comment: {untrusted_comment}\n{blob}\n"
        f"trusted comment: {trusted_comment}\n{global_line}\n"
    ).encode()


def verify(public: PublicKey, message: bytes, signature_file: bytes) -> str:
    """Returns the trusted comment when `signature_file` signs `message` with `public`.

    Raises `FormatError` for a malformed file, another algorithm, another key id, or a
    signature that does not verify, so a caller has one exception to catch.
    """
    try:
        text = signature_file.decode()
    except UnicodeDecodeError:
        raise FormatError("the signature is not UTF-8") from None
    lines = [line.rstrip("\r") for line in text.split("\n")]
    if lines and lines[-1] == "":
        lines.pop()
    if len(lines) != 4:
        raise FormatError("a signature file is four lines")
    untrusted, blob_line, trusted, global_line = lines
    if not untrusted.startswith("untrusted comment:"):
        raise FormatError("the signature's first line is not an untrusted comment")
    if not trusted.startswith("trusted comment: "):
        raise FormatError("the signature's third line is not a trusted comment")
    comment = trusted[len("trusted comment: ") :]
    blob = _decode(blob_line, 74, "signature")
    try:
        global_sig = base64.b64decode(global_line, validate=True)
    except (binascii.Error, ValueError):
        raise FormatError("the global signature is not base64") from None
    if len(global_sig) != 64:
        raise FormatError("the global signature is not 64 bytes")
    if blob[2:10] != public.key_id:
        raise FormatError("the signature is by another key")
    signature = blob[10:]
    if not ed25519.verify(public.key, message, signature):
        raise FormatError("the signature does not match the message")
    if not ed25519.verify(public.key, signature + comment.encode(), global_sig):
        raise FormatError("the trusted comment's signature does not match")
    return comment
