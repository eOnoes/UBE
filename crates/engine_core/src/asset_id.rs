use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, str::FromStr};

/// Opaque, random 128-bit content identity; independent of names and runtime handles.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct AssetId([u8; 16]);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetIdError;
impl fmt::Display for AssetIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("asset ID must contain exactly 32 hexadecimal digits and must not be zero")
    }
}
impl std::error::Error for AssetIdError {}
impl AssetId {
    /// Uses operating-system randomness; entropy failures are never replaced with timestamps.
    pub fn random() -> Result<Self, getrandom::Error> {
        loop {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes)?;
            if bytes != [0; 16] {
                return Ok(Self(bytes));
            }
        }
    }
}
impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut text = [[0; 2]; 16];
        for (digits, byte) in text.iter_mut().zip(self.0) {
            digits[0] = HEX[usize::from(byte >> 4)];
            digits[1] = HEX[usize::from(byte & 15)];
        }
        f.write_str(std::str::from_utf8(text.as_flattened()).expect("hexadecimal digits are ASCII"))
    }
}
impl FromStr for AssetId {
    type Err = AssetIdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != 32 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AssetIdError);
        }
        let mut bytes = [0; 16];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| AssetIdError)?;
        }
        if bytes == [0; 16] {
            return Err(AssetIdError);
        }
        Ok(Self(bytes))
    }
}
impl Serialize for AssetId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for AssetId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_are_checked_canonical_and_random() {
        let id: AssetId = "0123456789ABCDEF0123456789abcdef".parse().unwrap();
        assert_eq!(id.to_string(), "0123456789abcdef0123456789abcdef");
        for bad in [
            "",
            "00000000000000000000000000000000",
            "0123456789abcdef0123456789abcdeg",
            "é123456789abcdef0123456789abcdef",
        ] {
            assert!(bad.parse::<AssetId>().is_err());
        }
        let ids: std::collections::HashSet<_> =
            (0..128).map(|_| AssetId::random().unwrap()).collect();
        assert_eq!(ids.len(), 128);
    }
}
