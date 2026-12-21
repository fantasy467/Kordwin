//! P5-D R2 queue persistence: queue list + current index + playback position
//! stored as versioned JSON in the Store kv (`player.queue`), restored at boot.
//!
//! Only structural track data (video_id / title / artists / duration /
//! thumb_url) and playback state are stored — never cookies, SAPISID, proxy
//! credentials or any other secret. Old/empty/unknown payloads are tolerated
//! (missing fields default; invalid JSON → None; newer schema versions are
//! ignored instead of mis-parsed).

use kordwin_engine::queue::{QueueCore, QueueState, RepeatMode, TrackRef};
use serde::{Deserialize, Serialize};

/// Store kv key.
pub const QUEUE_KEY: &str = "player.queue";
/// Current payload schema version.
pub const QUEUE_SCHEMA_VERSION: u32 = 1;

/// Persisted player queue snapshot (all fields optional on read for forward /
/// backward compatibility).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PersistedQueue {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub items: Vec<TrackRef>,
    #[serde(default)]
    pub current_index: Option<usize>,
    #[serde(default)]
    pub position_secs: f64,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: RepeatMode,
    #[serde(default)]
    pub volume: Option<f32>,
    #[serde(default)]
    pub updated_at: u64,
}

impl PersistedQueue {
    /// Snapshot the live queue core + backend playback position.
    pub fn capture(core: &QueueCore, position_secs: f64, updated_at: u64) -> Self {
        let pos = if position_secs.is_finite() && position_secs > 0.0 {
            position_secs
        } else {
            0.0
        };
        Self {
            version: QUEUE_SCHEMA_VERSION,
            items: core.queue.items.clone(),
            current_index: core.queue.pos,
            position_secs: pos,
            shuffle: core.queue.shuffle,
            repeat: core.queue.repeat,
            volume: Some(core.volume),
            updated_at,
        }
    }

    /// Clamp/normalize untrusted values read from storage.
    pub fn sanitized(mut self) -> Self {
        if self.version > QUEUE_SCHEMA_VERSION {
            // Unknown future format: keep only what we understand safely.
            return Self::default();
        }
        self.version = QUEUE_SCHEMA_VERSION;
        self.current_index = self.current_index.filter(|&i| i < self.items.len());
        if !self.position_secs.is_finite() || self.position_secs < 0.0 {
            self.position_secs = 0.0;
        }
        // Ignore a restored position when there is no current track.
        if self.current_index.is_none() {
            self.position_secs = 0.0;
        }
        self.volume = self
            .volume
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 1.0));
        self
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Decode a stored payload; `None` = missing/corrupt/future schema.
    pub fn decode(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let pq: PersistedQueue = serde_json::from_str(trimmed).ok()?;
        if pq.version > QUEUE_SCHEMA_VERSION {
            return None;
        }
        Some(pq.sanitized())
    }

    /// True when there is nothing worth restoring.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Apply a decoded snapshot to a queue core (does not start playback).
pub fn apply_to_core(core: &mut QueueCore, pq: &PersistedQueue) {
    core.restore_queue(
        pq.items.clone(),
        pq.current_index,
        pq.shuffle,
        pq.repeat,
        pq.volume,
    );
    let _ = QueueState::Idle;
}

#[cfg(test)]
mod tests {
    use super::*;
    use kordwin_engine::queue::QueueOp;

    fn sample_core() -> QueueCore {
        let mut c = QueueCore::default();
        c.apply_op(QueueOp::Enqueue(vec![
            TrackRef::new("v1", "曲目 1", "艺人 A", Some(120)),
            TrackRef::new("v2", "曲目 2", "艺人 B", Some(90)),
            TrackRef::new("v3", "曲目 3", "艺人 C", None),
        ]))
        .unwrap();
        c.restore_queue(
            c.queue.items.clone(),
            Some(1),
            false,
            RepeatMode::All,
            Some(0.8),
        );
        c
    }

    #[test]
    fn capture_encode_decode_roundtrip() {
        let core = sample_core();
        let pq = PersistedQueue::capture(&core, 42.5, 1_797_868_800);
        assert_eq!(pq.version, 1);
        assert_eq!(pq.items.len(), 3);
        assert_eq!(pq.current_index, Some(1));
        assert!((pq.position_secs - 42.5).abs() < 1e-9);
        assert_eq!(pq.repeat, RepeatMode::All);
        let json = pq.encode();
        let back = PersistedQueue::decode(&json).unwrap();
        assert_eq!(back, pq);
        // Restore into a fresh core: list + current index + position + volume.
        let mut c2 = QueueCore::default();
        apply_to_core(&mut c2, &back);
        assert_eq!(c2.queue.items, core.queue.items);
        assert_eq!(c2.queue.pos, Some(1));
        assert_eq!(c2.queue.current().unwrap().video_id, "v2");
        assert_eq!(c2.queue.repeat, RepeatMode::All);
        assert!((c2.volume - 0.8).abs() < 1e-6);
        assert_eq!(back.position_secs, 42.5);
        println!("QUEUE_PERSIST roundtrip items=3 index=1 pos=42.5 repeat=All PASS");
    }

    #[test]
    fn legacy_empty_and_corrupt_payloads_are_tolerated() {
        // Old payload without version/optional fields (pre-persistence layout).
        let legacy = r#"{"items":[{"video_id":"old1","title":"Old","artists":"X","duration_secs":60}],"current_index":0}"#;
        let pq = PersistedQueue::decode(legacy).unwrap();
        assert_eq!(pq.version, 1);
        assert_eq!(pq.items.len(), 1);
        assert_eq!(pq.current_index, Some(0));
        assert_eq!(pq.position_secs, 0.0, "missing position defaults to 0");
        // Empty object → empty valid payload.
        let empty = PersistedQueue::decode("{}").unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.current_index, None);
        // Extra unknown fields are ignored.
        let extra = r#"{"version":1,"items":[],"future_field":{"a":1}}"#;
        assert!(PersistedQueue::decode(extra).is_some());
        // Future schema version is ignored (None) rather than mis-parsed.
        assert!(PersistedQueue::decode(r#"{"version":99,"items":[]}"#).is_none());
        // Corrupt / blank payloads.
        assert!(PersistedQueue::decode("not json").is_none());
        assert!(PersistedQueue::decode("   ").is_none());
        // Bad index/position/volume are clamped.
        let bad = PersistedQueue::decode(
            r#"{"version":1,"items":[{"video_id":"a","title":"A","artists":"B"}],"current_index":5,"position_secs":-3,"volume":9.0}"#,
        )
        .unwrap();
        assert_eq!(bad.current_index, None);
        assert_eq!(bad.position_secs, 0.0);
        assert_eq!(bad.volume, Some(1.0));
        let bad2 = PersistedQueue::decode(
            r#"{"version":1,"items":[{"video_id":"a","title":"A","artists":"B"}],"current_index":0,"position_secs":-3,"volume":-1}"#,
        )
        .unwrap();
        assert_eq!(bad2.position_secs, 0.0);
        assert_eq!(bad2.volume, Some(0.0));
        println!("QUEUE_PERSIST legacy/empty/corrupt/future/bad-values tolerance=PASS");
    }

    #[test]
    fn persisted_payload_has_no_sensitive_fields() {
        let core = sample_core();
        let mut pq = PersistedQueue::capture(&core, 10.0, 1);
        pq.items[0].thumb_url = Some("https://lh3.googleusercontent.com/x=w60-h60-l90-rj".into());
        let json = pq.encode().to_ascii_lowercase();
        for key in [
            "video_id",
            "title",
            "artists",
            "current_index",
            "position_secs",
            "shuffle",
            "repeat",
            "volume",
            "version",
            "updated_at",
        ] {
            assert!(json.contains(key), "missing {key}");
        }
        for banned in [
            "cookie",
            "sapisid",
            "password",
            "passwd",
            "token",
            "authorization",
            "proxy",
            "secret",
            "credential",
        ] {
            assert!(
                !json.contains(banned),
                "sensitive field `{banned}` in payload: {json}"
            );
        }
        println!("QUEUE_PERSIST payload_keys_structural_only no_sensitive_fields=PASS");
    }
}
