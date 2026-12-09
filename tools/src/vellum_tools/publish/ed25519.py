"""Ed25519 (RFC 8032, section 5.1) in pure Python: key generation, signing and verifying.

Python's standard library has no Ed25519 and tools take no dependencies. Signing is rare and the
messages are a few kilobytes, so this follows the RFC's reference code and does not try to be
fast. It is not constant-time: use it only for the publishing machine's own key.
"""

from __future__ import annotations

import hashlib
import os

# RFC 8032 section 5.1: "p = 2^255 - 19", the curve's `d`, and the group order `L`.
P: int = 2**255 - 19
L: int = 2**252 + 27742317777372353535851937790883648493
D: int = -121665 * pow(121666, P - 2, P) % P
# "sqrt(-1)" in the field, used when recovering a point's x coordinate.
SQRT_M1: int = pow(2, (P - 1) // 4, P)

Point = tuple[int, int, int, int]  # extended coordinates (X, Y, Z, T)


def _inv(x: int) -> int:
    return pow(x, P - 2, P)


def _add(a: Point, b: Point) -> Point:
    # RFC 8032 section 5.1.4, point addition on the twisted Edwards curve.
    a1 = (a[1] - a[0]) * (b[1] - b[0]) % P
    b1 = (a[1] + a[0]) * (b[1] + b[0]) % P
    c1 = 2 * a[3] * b[3] * D % P
    d1 = 2 * a[2] * b[2] % P
    e, f, g, h = b1 - a1, d1 - c1, d1 + c1, b1 + a1
    return (e * f % P, g * h % P, f * g % P, e * h % P)


def _multiply(scalar: int, point: Point) -> Point:
    result: Point = (0, 1, 1, 0)
    while scalar > 0:
        if scalar & 1:
            result = _add(result, point)
        point = _add(point, point)
        scalar >>= 1
    return result


def _equal(a: Point, b: Point) -> bool:
    return (a[0] * b[2] - b[0] * a[2]) % P == 0 and (a[1] * b[2] - b[1] * a[2]) % P == 0


def _recover_x(y: int, sign: int) -> int | None:
    if y >= P:
        return None
    x2 = (y * y - 1) * _inv(D * y * y + 1) % P
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P != 0:
        x = x * SQRT_M1 % P
    if (x * x - x2) % P != 0:
        return None
    if (x & 1) != sign:
        x = P - x
    return x


_GY: int = 4 * _inv(5) % P
_GX: int = _recover_x(_GY, 0) or 0
BASE: Point = (_GX, _GY, 1, _GX * _GY % P)


def _compress(point: Point) -> bytes:
    zinv = _inv(point[2])
    x, y = point[0] * zinv % P, point[1] * zinv % P
    return int.to_bytes(y | ((x & 1) << 255), 32, "little")


def _decompress(data: bytes) -> Point | None:
    if len(data) != 32:
        return None
    y = int.from_bytes(data, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    if x is None:
        return None
    return (x, y, 1, x * y % P)


def _sha512_int(data: bytes) -> int:
    return int.from_bytes(hashlib.sha512(data).digest(), "little")


def _expand(seed: bytes) -> tuple[int, bytes]:
    """RFC 8032 section 5.1.5: the secret scalar (clamped) and the prefix for nonces."""
    if len(seed) != 32:
        raise ValueError("an Ed25519 seed is 32 bytes")
    h = hashlib.sha512(seed).digest()
    a = int.from_bytes(h[:32], "little")
    a &= (1 << 254) - 8
    a |= 1 << 254
    return a, h[32:]


def generate_seed() -> bytes:
    """A fresh 32-byte secret seed from the operating system's random source."""
    return os.urandom(32)


def public_key(seed: bytes) -> bytes:
    a, _ = _expand(seed)
    return _compress(_multiply(a, BASE))


def sign(seed: bytes, message: bytes) -> bytes:
    """The 64-byte signature of `message` (RFC 8032 section 5.1.6). Deterministic."""
    a, prefix = _expand(seed)
    public = _compress(_multiply(a, BASE))
    r = _sha512_int(prefix + message) % L
    r_point = _compress(_multiply(r, BASE))
    k = _sha512_int(r_point + public + message) % L
    s = (r + k * a) % L
    return r_point + int.to_bytes(s, 32, "little")


def verify(public: bytes, message: bytes, signature: bytes) -> bool:
    """RFC 8032 section 5.1.7. False for any malformed key or signature, never an exception."""
    if len(public) != 32 or len(signature) != 64:
        return False
    a_point = _decompress(public)
    if a_point is None:
        return False
    r_point = _decompress(signature[:32])
    if r_point is None:
        return False
    s = int.from_bytes(signature[32:], "little")
    # "the integer s must be in the range 0 <= s < L" (RFC 8032 section 5.1.7).
    if s >= L:
        return False
    k = _sha512_int(signature[:32] + public + message) % L
    left = _multiply(s, BASE)
    right = _add(r_point, _multiply(k, a_point))
    return _equal(left, right)
