use std::thread::JoinHandle;
use tokio::runtime::Handle;
use tokio::sync::oneshot;

/// Dedicated background tokio runtime so the UI thread never performs network work.
pub struct ProxyRuntime {
    handle: Handle,
    shutdown: Option<oneshot::Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl ProxyRuntime {
    pub fn new(worker_threads: usize) -> std::io::Result<Self> {
        let (handle_tx, handle_rx) = std::sync::mpsc::channel();
        let (shutdown, shutdown_rx) = oneshot::channel::<()>();
        let join = std::thread::Builder::new()
            .name("kordwin-proxy-rt".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(worker_threads.max(1))
                    .enable_all()
                    .thread_name("kordwin-proxy-worker")
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = handle_tx.send(Err(e));
                        return;
                    }
                };
                let handle = rt.handle().clone();
                if handle_tx.send(Ok(handle)).is_err() {
                    return;
                }
                rt.block_on(async move {
                    let _ = shutdown_rx.await;
                });
            })?;
        let handle = handle_rx
            .recv()
            .map_err(|e| std::io::Error::other(format!("runtime thread died: {e}")))??;
        Ok(Self {
            handle,
            shutdown: Some(shutdown),
            join: Some(join),
        })
    }

    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }
}

impl Drop for ProxyRuntime {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_runs_work_off_thread() {
        let rt = ProxyRuntime::new(2).unwrap();
        let h = rt.handle();
        let result = h.block_on(async { 21 * 2 });
        assert_eq!(result, 42);
        assert_ne!(
            h.block_on(async { std::thread::current().name().map(|s| s.to_string()) }),
            Some("main".into())
        );
    }
}
