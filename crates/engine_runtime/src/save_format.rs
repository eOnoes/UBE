//! Versioned checksummed game-save framing; world/game/session decoding is separate.
use crate::save_store::{RecordCodec, RecordFault, RecordInfo, safe_segment};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
const MAGIC: &[u8; 8] = b"UBESAVE\0";
pub const SAVE_FORMAT_VERSION: u32 = 1;
pub const MAX_SAVE_PAYLOAD: usize = 32 * 1024 * 1024;
const PREFIX: usize = 56;
const MAX_HEADER: usize = 4096;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameIdentity {
    studio: String,
    game: String,
}
impl GameIdentity {
    pub fn new(studio: &str, game: &str) -> Result<Self, String> {
        Ok(Self {
            studio: safe_segment(studio)?,
            game: safe_segment(game)?,
        })
    }
    pub fn studio(&self) -> &str {
        &self.studio
    }
    pub fn game(&self) -> &str {
        &self.game
    }
    fn valid(&self) -> bool {
        Self::new(&self.studio, &self.game).is_ok_and(|v| v == *self)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveHeader {
    pub identity: GameIdentity,
    pub game_version: String,
    pub generation: u64,
    pub unix_millis: u64,
    pub playtime_millis: u64,
}
#[derive(Clone, Debug)]
pub struct GameSaveCodec {
    identity: GameIdentity,
}
impl GameSaveCodec {
    pub fn new(identity: GameIdentity) -> Self {
        Self { identity }
    }
    pub fn encode(
        &self,
        generation: u64,
        game_version: &str,
        unix_millis: u64,
        playtime_millis: u64,
        payload: &[u8],
    ) -> Result<Vec<u8>, String> {
        if generation == 0 || payload.len() > MAX_SAVE_PAYLOAD || !valid_version(game_version) {
            return Err("invalid save generation, game version or payload size".into());
        }
        let header = SaveHeader {
            identity: self.identity.clone(),
            game_version: game_version.into(),
            generation,
            unix_millis,
            playtime_millis,
        };
        let json = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
        if json.len() > MAX_HEADER {
            return Err("save header exceeds byte limit".into());
        }
        let mut bytes = Vec::with_capacity(PREFIX + json.len() + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&SAVE_FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&[0; 32]);
        bytes.extend_from_slice(&json);
        bytes.extend_from_slice(payload);
        let digest = checksum(&bytes);
        bytes[24..56].copy_from_slice(&digest);
        Ok(bytes)
    }
    pub fn decode<'a>(&self, bytes: &'a [u8]) -> Result<(SaveHeader, &'a [u8]), RecordFault> {
        if bytes.len() < 12 || &bytes[..8] != MAGIC {
            return Err(RecordFault::Foreign("unrecognized save header".into()));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != SAVE_FORMAT_VERSION {
            return Err(RecordFault::Unsupported(version));
        }
        if bytes.len() < PREFIX {
            return Err(RecordFault::Foreign("truncated ownership header".into()));
        }
        let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let payload_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        if header_len > MAX_HEADER
            || PREFIX
                .checked_add(header_len)
                .is_none_or(|end| end > bytes.len())
        {
            return Err(RecordFault::Foreign(
                "invalid ownership header length".into(),
            ));
        }
        let header: SaveHeader = serde_json::from_slice(&bytes[PREFIX..PREFIX + header_len])
            .map_err(|_| RecordFault::Foreign("invalid ownership header".into()))?;
        if !header.identity.valid() || header.identity != self.identity {
            return Err(RecordFault::Foreign("game identity mismatch".into()));
        }
        let damaged = |reason: &str| RecordFault::Damaged {
            reason: reason.into(),
            generation: Some(header.generation),
        };
        if payload_len > MAX_SAVE_PAYLOAD as u64
            || (PREFIX + header_len).checked_add(payload_len as usize) != Some(bytes.len())
            || header.generation == 0
            || !valid_version(&header.game_version)
        {
            return Err(damaged("invalid save length or metadata"));
        }
        if checksum(bytes).as_slice() != &bytes[24..56] {
            return Err(damaged("save checksum mismatch"));
        }
        Ok((header, &bytes[PREFIX + header_len..]))
    }
}
fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}
fn checksum(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(&bytes[..24]);
    hash.update(&bytes[PREFIX..]);
    hash.finalize().into()
}
impl RecordCodec for GameSaveCodec {
    fn inspect(&self, bytes: &[u8]) -> Result<RecordInfo, RecordFault> {
        let (header, _) = self.decode(bytes)?;
        Ok(RecordInfo {
            generation: header.generation,
            fingerprint: bytes[24..56].try_into().unwrap(),
        })
    }
}
