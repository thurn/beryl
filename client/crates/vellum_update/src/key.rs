//! The public keys a manifest's signature is checked against, in minisign's format.
//!
//! A minisign public key is a line of base64 holding the algorithm tag `Ed` (2 bytes), a key id
//! (8 bytes) and an Ed25519 public key (32 bytes). Its file has an `untrusted comment:` line
//! before it.

use ed25519_dalek::VerifyingKey;

/// The release channel's public key: the base64 line of a minisign public key.
///
/// It is empty until the owner creates the signing key. While it is empty no manifest verifies
/// and the updater does not poll. Tests pass their own key through [`Keys`]; a test key is never
/// compiled in, because its secret half is in the repository.
pub const RELEASE_PUBLIC_KEY: &str = "";

/// The algorithm tag of a minisign key, and of a signature over the message itself (legacy
/// minisign). Minisign's default signature tag `ED` signs a `BLAKE2b` hash of the message instead,
/// and is refused.
pub const ALGORITHM: [u8; 2] = *b"Ed";

/// One minisign public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    /// The key id that every signature by this key repeats.
    pub id: [u8; 8],
    /// The Ed25519 key.
    pub key: VerifyingKey,
}

impl PublicKey {
    /// The key in `text`: either a minisign public key file or its base64 line alone.
    ///
    /// # Errors
    ///
    /// When `text` has no base64 line or more than one, the line is not base64 of 42 bytes, the
    /// algorithm tag is not `Ed`, or the 32 bytes are not an Ed25519 point.
    pub fn parse(text: &str) -> Result<PublicKey, String> {
        let mut lines = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("untrusted comment:"));
        let (Some(line), None) = (lines.next(), lines.next()) else {
            return Err("a public key is one line of base64".into());
        };
        let bytes = decode_base64(line).ok_or("the public key is not base64")?;
        let Ok::<[u8; 42], _>(bytes) = bytes.try_into() else {
            return Err("a public key is 42 bytes".into());
        };
        if bytes[..2] != ALGORITHM {
            return Err("the public key's algorithm is not Ed".into());
        }
        let key = VerifyingKey::from_bytes(bytes[10..].try_into().expect("32 bytes"))
            .map_err(|error| format!("the public key is not an Ed25519 key: {error}"))?;
        Ok(PublicKey {
            id: bytes[2..10].try_into().expect("8 bytes"),
            key,
        })
    }
}

/// The keys a manifest may be signed by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The release channel's key, `None` while none is compiled in.
    pub release: Option<PublicKey>,
}

impl Keys {
    /// The keys compiled into this build: [`RELEASE_PUBLIC_KEY`], or none while it is empty.
    ///
    /// # Panics
    ///
    /// When [`RELEASE_PUBLIC_KEY`] is not empty and is not a key, which a test catches.
    pub fn compiled() -> Keys {
        Keys {
            release: (!RELEASE_PUBLIC_KEY.is_empty())
                .then(|| PublicKey::parse(RELEASE_PUBLIC_KEY).expect("RELEASE_PUBLIC_KEY")),
        }
    }

    /// Whether any manifest can verify. Without a key the updater does not poll.
    pub fn can_verify(&self) -> bool {
        self.release.is_some()
    }
}

/// The bytes whose standard base64 with padding is `text`, the encoding minisign uses.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    for (index, chunk) in text.chunks(4).enumerate() {
        let last = index + 1 == text.len() / 4;
        let padding = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if padding > 2 || (padding > 0 && !last) {
            return None;
        }
        let mut value = 0u32;
        for &c in &chunk[..4 - padding] {
            value = value << 6 | u32::from(sextet(c)?);
        }
        value <<= 6 * padding;
        let decoded = value.to_be_bytes();
        bytes.extend_from_slice(&decoded[1..4 - padding]);
    }
    Some(bytes)
}

/// The value of one base64 digit.
fn sextet(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// The standard base64 with padding of `bytes`, for tests that write keys and signatures.
#[cfg(test)]
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for digit in 0..4 {
            if digit <= chunk.len() {
                text.push(char::from(
                    DIGITS[(value >> (18 - 6 * digit) & 63) as usize],
                ));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_every_length() {
        let bytes: Vec<u8> = (0..=255).collect();
        for length in 0..40 {
            let text = encode_base64(&bytes[..length]);
            assert_eq!(decode_base64(&text).as_deref(), Some(&bytes[..length]));
        }
        assert_eq!(encode_base64(b"Ed"), "RWQ=");
        assert_eq!(decode_base64("RWQ"), None);
        assert_eq!(decode_base64("R=Q="), None);
        assert_eq!(decode_base64("RWQ=RWQ="), None);
        assert_eq!(decode_base64("RW-="), None);
    }

    #[test]
    fn the_compiled_key_is_empty_or_a_key() {
        let keys = Keys::compiled();
        assert_eq!(keys.can_verify(), !RELEASE_PUBLIC_KEY.is_empty());
    }

    #[test]
    fn a_key_with_another_algorithm_or_length_is_refused() {
        let mut bytes = vec![b'E', b'd'];
        bytes.extend([7; 8]);
        bytes.extend([0; 31]);
        assert!(PublicKey::parse(&encode_base64(&bytes)).is_err());
        bytes.push(0);
        bytes[1] = b'D';
        assert!(PublicKey::parse(&encode_base64(&bytes)).is_err());
        assert!(PublicKey::parse("").is_err());
    }
}
