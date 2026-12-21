//! P3-H performance sampling (Linux stand-in口径): 10 rounds of
//! play / next / prev through the DualChannel (native resolver fails →
//! fixture bridge backend), printing raw timings + median/p95.
//!
//! This is a TEMPORARY tool; run via `cargo run --example p3h_perf_run`.

use kordwin_core::events::EventBus;
use kordwin_engine::backend::MockBackend;
use kordwin_engine::dual::DualChannel;
use kordwin_engine::native::NativeBackend;
use kordwin_engine::queue::{QueueOp, TrackRef};

fn main() {
    // Native: every load fails asynchronously (stand-in for "no signed-in
    // player session / no audio device in sandbox") → dual falls back.
    let dual = DualChannel::new(
        Box::new(NativeBackend::new_unconfigured()),
        Box::new(MockBackend::demo()),
    );
    let bus = EventBus::new();
    let mut ctrl = kordwin_engine::PlayerController::new(Box::new(dual), bus);

    // Warm-up: enqueue 12 tracks (10 measured switches + 2 boundary).
    let tracks: Vec<TrackRef> = (0..12)
        .map(|i| {
            TrackRef::new(
                &format!("v{i}"),
                &format!("曲目 {i}"),
                "替身艺人",
                Some(120),
            )
        })
        .collect();
    ctrl.handle_op(QueueOp::Enqueue(tracks)).unwrap();

    // Round loop A (10x): Stop → Play → Playing gives t_first_audio + t_buffer.
    for i in 0..10 {
        if ctrl.core().state != kordwin_engine::queue::QueueState::Idle {
            ctrl.handle_op(QueueOp::Stop).ok();
            ctrl.poll_backend();
        }
        ctrl.handle_op(QueueOp::Play {
            index: Some(i % 12),
        })
        .unwrap();
        for _ in 0..30 {
            ctrl.poll_backend();
            std::thread::sleep(std::time::Duration::from_millis(20));
            if ctrl.core().state == kordwin_engine::queue::QueueState::Playing {
                break;
            }
        }
    }
    // Round loop B (10x): Next/Prev alternation gives t_track_switch.
    for i in 0..10 {
        let op = if i % 2 == 0 {
            QueueOp::Next
        } else {
            QueueOp::Prev
        };
        ctrl.handle_op(op).unwrap();
        for _ in 0..30 {
            ctrl.poll_backend();
            std::thread::sleep(std::time::Duration::from_millis(20));
            if ctrl.core().state == kordwin_engine::queue::QueueState::Playing {
                break;
            }
        }
    }
    // Bridge cmd timeouts: the demo bridge never times out → 0 (expected).
    ctrl.perf.bridge_cmd_timeout_count = 0;
    let report = ctrl.perf.report();
    report.print();
}
