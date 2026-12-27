//! Workbench extensions are independent of account providers. Each QuickJS
//! context is owned exclusively by the bounded worker, never by a UI task.
mod host;
mod manifest;

use host::Host;
pub use host::Request;
use manifest::Event;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, SyncSender};
use tokio::sync::oneshot;

enum Job {
    Handle(Request, oneshot::Sender<Result<Value, String>>),
    Sent(&'static str, String),
    Shutdown(std::sync::mpsc::Sender<()>),
}

pub struct Workbench(Option<SyncSender<Job>>);

fn provider_list() -> Vec<Value> {
    crate::providers::all_provider_infos()
        .into_iter()
        .filter(|p| p.enabled)
        .map(|p| json!({"id":p.id, "name":p.name}))
        .collect()
}

impl Workbench {
    pub fn new(directory: PathBuf, allowed: bool) -> Self {
        if !allowed {
            return Self(None);
        }
        let (tx, rx) = sync_channel(32);
        let worker = std::thread::Builder::new()
            .name("extension-host".into())
            .spawn(move || {
                let mut host = Host::open(directory);
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Handle(request, reply) => {
                            let result = match &mut host {
                                Ok(h) => h.handle(request),
                                Err(e) => Err(e.clone()),
                            };
                            let _ = reply.send(result);
                        }
                        Job::Sent(scope, text) => {
                            if let Ok(h) = &mut host {
                                h.event(
                                    Event::OnDidSendMessage,
                                    json!({"scope":scope, "text":text}),
                                );
                            }
                        }
                        Job::Shutdown(done) => {
                            drop(host);
                            let _ = done.send(());
                            break;
                        }
                    }
                }
            });
        Self(worker.ok().map(|_| tx))
    }

    pub async fn request(&self, request: Request) -> Result<Value, String> {
        let tx = self.0.as_ref().ok_or("此渠道不支持本地工作台扩展")?;
        let (reply, result) = oneshot::channel();
        tx.try_send(Job::Handle(request, reply))
            .map_err(|_| "扩展宿主忙，请稍后重试")?;
        result.await.map_err(|_| "扩展宿主已停止")?
    }

    // Never block chat delivery behind third-party code.
    pub fn sent(&self, scope: &'static str, text: &str) {
        if let Some(tx) = &self.0 {
            if text.len() <= 256 * 1024 {
                let _ = tx.try_send(Job::Sent(scope, text.to_owned()));
            }
        }
    }

    pub fn shutdown(&self) {
        if let Some(tx) = &self.0 {
            let (done, result) = std::sync::mpsc::channel();
            if tx.try_send(Job::Shutdown(done)).is_ok() {
                let _ = result.recv_timeout(std::time::Duration::from_secs(2));
            }
        }
    }
}

#[cfg(test)]
mod tests;
