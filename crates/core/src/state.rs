use serde::{Deserialize, Serialize};

/// Network state machine exposed to the UI (01-P1 P1-F).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetworkStatus {
    Local,
    Probing,
    Online,
    Degraded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusReason {
    NotProbed,
    Probing,
    Connected,
    AllProbesFailed,
    PartialFailure,
    ProbeSkipped,
    EgressChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkState {
    pub status: NetworkStatus,
    pub reason: StatusReason,
    pub egress_ip: Option<String>,
}

impl NetworkState {
    pub fn local(reason: StatusReason) -> Self {
        Self {
            status: NetworkStatus::Local,
            reason,
            egress_ip: None,
        }
    }

    pub fn probing() -> Self {
        Self {
            status: NetworkStatus::Probing,
            reason: StatusReason::Probing,
            egress_ip: None,
        }
    }

    pub fn online(egress_ip: Option<String>) -> Self {
        Self {
            status: NetworkStatus::Online,
            reason: StatusReason::Connected,
            egress_ip,
        }
    }

    pub fn degraded(reason: StatusReason) -> Self {
        Self {
            status: NetworkStatus::Degraded,
            reason,
            egress_ip: None,
        }
    }
}

impl Default for NetworkState {
    fn default() -> Self {
        Self::local(StatusReason::NotProbed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_local_not_probed() {
        let s = NetworkState::default();
        assert_eq!(s.status, NetworkStatus::Local);
        assert_eq!(s.reason, StatusReason::NotProbed);
        assert!(s.egress_ip.is_none());
    }

    #[test]
    fn constructors_track_ip() {
        let s = NetworkState::online(Some("203.0.113.7".into()));
        assert_eq!(s.status, NetworkStatus::Online);
        assert_eq!(s.egress_ip.as_deref(), Some("203.0.113.7"));
        assert_eq!(NetworkState::probing().status, NetworkStatus::Probing);
        assert_eq!(
            NetworkState::degraded(StatusReason::PartialFailure).status,
            NetworkStatus::Degraded
        );
    }
}
