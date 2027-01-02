//! `kordwin-engine` — P3 playback core: queue state machine + `PlayerBackend`
//! dual-channel abstraction + controller + event bus integration.
//!
//! - `queue`: pure state machine (no IO, fully offline-testable)
//! - `backend`: `PlayerBackend` trait + `MockBackend` test double
//! - `controller`: command/event → backend dispatch → event bus
//! - `health`: bridge circuit breaker (`BridgeHealth`)
//! - `bridge_protocol`: bridge wire protocol (offline-testable, always built)
//! - `bridge_process` (feature `bridge`): child-process bridge (P3-B)

pub mod backend;
pub mod bridge_protocol;
pub mod controller;
pub mod dual;
pub mod health;
pub mod native;
pub mod perf;
pub mod queue;

pub use backend::{BackendError, BackendKind, PlayerBackend};
#[cfg(any(test, feature = "dev-fixtures"))]
pub use bridge_protocol::fixture_bridge_html;
pub use bridge_protocol::{watch_url, BridgeBackend, BridgeCmd, BridgeState, COMMAND_TIMEOUT};
pub use controller::PlayerController;
pub use health::{BridgeHealth, HealthConfig};
pub use queue::{PlayerEvent, Queue, QueueCore, QueueOp, QueueState, RepeatMode, TrackRef};

#[cfg(feature = "bridge")]
pub mod bridge_process;
