import pytest

from vellum_tools.publish import minisign


def test_key_files_round_trip() -> None:
    secret = minisign.generate()
    assert minisign.parse_secret_key(secret.file_text()) == secret
    public = secret.public()
    assert minisign.parse_public_key(public.file_text()) == public
    assert minisign.parse_public_key(public.line()) == public


def test_sign_and_verify_round_trip() -> None:
    secret = minisign.generate()
    sig = minisign.sign(secret, b"hello", "timestamp:1\tfile:x")
    assert minisign.verify(secret.public(), b"hello", sig) == "timestamp:1\tfile:x"


def test_wrong_key_fails() -> None:
    sig = minisign.sign(minisign.generate(), b"hello", "c")
    with pytest.raises(minisign.FormatError):
        minisign.verify(minisign.generate().public(), b"hello", sig)


def test_same_id_other_key_fails() -> None:
    a, b = minisign.generate(), minisign.generate()
    forged = minisign.SecretKey(a.key_id, b.seed)
    sig = minisign.sign(forged, b"hello", "c")
    with pytest.raises(minisign.FormatError, match="does not match"):
        minisign.verify(a.public(), b"hello", sig)


def test_tampered_message_or_comment_fails() -> None:
    secret = minisign.generate()
    sig = minisign.sign(secret, b"hello", "comment")
    with pytest.raises(minisign.FormatError):
        minisign.verify(secret.public(), b"hellp", sig)
    with pytest.raises(minisign.FormatError, match="trusted comment"):
        minisign.verify(
            secret.public(), b"hello", sig.replace(b"comment\n", b"commen7\n")
        )


def test_prehashed_algorithm_is_refused() -> None:
    import base64

    secret = minisign.generate()
    lines = minisign.sign(secret, b"hello", "c").decode().split("\n")
    blob = bytearray(base64.b64decode(lines[1]))
    blob[:2] = b"ED"
    lines[1] = base64.b64encode(bytes(blob)).decode()
    with pytest.raises(minisign.FormatError, match="not Ed"):
        minisign.verify(secret.public(), b"hello", "\n".join(lines).encode())


def test_malformed_files_are_refused() -> None:
    secret = minisign.generate()
    sig = minisign.sign(secret, b"hello", "c").decode()
    for bad in ("", "untrusted comment: x\n", sig.split("\n", 1)[1], sig + "extra\n"):
        with pytest.raises(minisign.FormatError):
            minisign.verify(secret.public(), b"hello", bad.encode())
    with pytest.raises(minisign.FormatError):
        minisign.parse_public_key("not base64!")
