from vellum_tools.publish import ed25519

# RFC 8032 section 7.1, "TEST 1" and "TEST 2": (secret key, public key, message, signature).
VECTORS = [
    (
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        "",
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    ),
    (
        "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
        "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        "72",
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da"
        "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    ),
]


def test_rfc8032_vectors() -> None:
    for secret, public, message, signature in VECTORS:
        seed = bytes.fromhex(secret)
        assert ed25519.public_key(seed).hex() == public
        assert ed25519.sign(seed, bytes.fromhex(message)).hex() == signature
        assert ed25519.verify(
            bytes.fromhex(public), bytes.fromhex(message), bytes.fromhex(signature)
        )


def test_tampering_and_malformed_input_fail() -> None:
    seed = ed25519.generate_seed()
    public = ed25519.public_key(seed)
    signature = ed25519.sign(seed, b"message")
    assert ed25519.verify(public, b"message", signature)
    assert not ed25519.verify(public, b"messagf", signature)
    flipped = bytes([signature[0] ^ 1]) + signature[1:]
    assert not ed25519.verify(public, b"message", flipped)
    assert not ed25519.verify(public, b"message", signature[:-1])
    assert not ed25519.verify(public[:-1], b"message", signature)
    # A scalar that is not below the group order is refused (RFC 8032 section 5.1.7).
    high = signature[:32] + (ed25519.L).to_bytes(32, "little")
    assert not ed25519.verify(public, b"message", high)
    other = ed25519.public_key(ed25519.generate_seed())
    assert not ed25519.verify(other, b"message", signature)
