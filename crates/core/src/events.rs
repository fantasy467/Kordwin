//! Minimal in-process event bus (P3-A).
//!
//! Multi-subscriber broadcast over `std::sync::mpsc`: `publish` clones the
//! event to every live subscriber; dropped receivers are pruned lazily. No
//! async runtime dependency, safe to use from any thread.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

pub struct EventBus<E: Clone + Send + 'static> {
    subscribers: Arc<Mutex<Vec<Sender<E>>>>,
}

impl<E: Clone + Send + 'static> Default for EventBus<E> {
    fn default() -> Self {
        Self {
            subscribers: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl<E: Clone + Send + 'static> EventBus<E> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribe: returns a receiver that gets every event published from now on.
    pub fn subscribe(&self) -> Receiver<E> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.subscribers.lock().unwrap().push(tx);
        rx
    }

    /// Publish to all live subscribers; receivers whose channel is closed are pruned.
    pub fn publish(&self, event: E) {
        let mut subs = self.subscribers.lock().unwrap();
        subs.retain(|tx| tx.send(event.clone()).is_ok());
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_reaches_all_subscribers() {
        let bus = EventBus::new();
        let a = bus.subscribe();
        let b = bus.subscribe();
        bus.publish(7u32);
        assert_eq!(a.recv().unwrap(), 7);
        assert_eq!(b.recv().unwrap(), 7);
    }

    #[test]
    fn dropped_subscribers_are_pruned() {
        let bus = EventBus::new();
        let a = bus.subscribe();
        {
            let _b = bus.subscribe();
        } // _b dropped
        bus.publish(1u32);
        bus.publish(2u32);
        assert_eq!(bus.subscriber_count(), 1);
        assert_eq!(a.recv().unwrap(), 1);
        assert_eq!(a.recv().unwrap(), 2);
    }

    #[test]
    fn publish_without_subscribers_is_ok() {
        let bus: EventBus<u8> = EventBus::new();
        bus.publish(1);
        assert_eq!(bus.subscriber_count(), 0);
    }
}
