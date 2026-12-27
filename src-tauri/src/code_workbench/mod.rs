//! Desktop-only, explicitly installed Code OSS workbench. Remote web content
//! has its own label and does not share the manager's Tauri capabilities.
mod runtime;
#[cfg(test)]
mod tests;

use runtime::{Intent, Runtime, MAX_ARCHIVE};
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Manager, Webview, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

const LABEL: &str = "code-workbench";
pub struct CodeWorkbench {
    host: Arc<Mutex<Runtime>>,
    gate: tokio::sync::Mutex<()>,
}
impl CodeWorkbench {
    pub fn new(root: PathBuf) -> Self {
        Self {
            host: Arc::new(Mutex::new(Runtime::new(root))),
            gate: tokio::sync::Mutex::new(()),
        }
    }
    pub fn stop(&self) {
        if let Ok(mut host) = self.host.lock() {
            host.stop();
        }
    }
    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Runtime) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let host = self.host.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut h = host.lock().map_err(|_| "工作台进程状态异常")?;
            f(&mut h)
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
    Status {},
    Prepare {
        offline: bool,
    },
    Open {
        intent: Option<Intent>,
        #[serde(default)]
        browser: bool,
    },
    Clear {
        id: String,
    },
    InstallVsix {},
    Sample {},
    Close {},
}

async fn pick(app: &AppHandle, webview: &Webview, vsix: bool) -> Result<Option<PathBuf>, String> {
    let dialog = app.dialog().file().set_parent(&webview.window());
    let dialog = if vsix {
        dialog
            .set_title("仅选择你信任的 VSIX，选中后将安装到 Code 工作台")
            .add_filter("VSIX", &["vsix"])
    } else {
        dialog
            .set_title("选择已下载的 VSCodium REH Web 运行包")
            .add_filter("VSCodium REH Web", &["gz"])
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.pick_file(move |p| {
        let _ = tx.send(p);
    });
    rx.await
        .map_err(|_| "文件选择器已关闭")?
        .map(|p| p.into_path().map_err(|e| e.to_string()))
        .transpose()
}

async fn download() -> Result<Vec<u8>, String> {
    let (url, _) = runtime::asset()?;
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(600))
        .connect_timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("下载运行包失败，可改用本地运行包。{}", e.without_url()))?;
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if (data.len() + chunk.len()) as u64 > MAX_ARCHIVE {
            return Err("运行包超过大小限制".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

async fn open(
    app: &AppHandle,
    state: &CodeWorkbench,
    intent: Option<Intent>,
    browser: bool,
) -> Result<(), String> {
    let (existing, (port, token, folder)) = state.run(|h| Ok((h.running(), h.start()?))).await?;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        window.show().map_err(|e| e.to_string())?;
        window.set_focus().map_err(|e| e.to_string())?;
    } else if existing && intent.is_some() {
        // A browser session already consumes the same queue.
    } else {
        let url = runtime::editor_url(port, &token, &folder)?;
        if browser || existing {
            if open::that_detached(url.as_str()).is_err() {
                if !existing {
                    state.stop();
                }
                return Err("无法启动系统浏览器".into());
            }
            if let Some(intent) = intent {
                state.run(move |h| h.send(&intent)).await?;
            }
            return Ok(());
        }
        let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url));
        #[cfg(target_os = "macos")]
        let builder = builder.data_store_identifier(*b"diehao-code-oss1");
        #[cfg(not(target_os = "macos"))]
        let builder = builder.data_directory(
            app.path()
                .app_data_dir()
                .map_err(|e| e.to_string())?
                .join("code-workbench/browser"),
        );
        let result = builder
            .title("叠号 · Code OSS")
            .inner_size(1280.0, 840.0)
            .min_inner_size(800.0, 560.0)
            .disable_drag_drop_handler()
            .on_navigation(move |url| {
                (url.scheme() == "http"
                    && url.host_str() == Some("editor.diehao.localhost")
                    && url.port() == Some(port))
                    || url.as_str() == "about:blank"
                    || url.scheme() == "blob"
                    || (url.scheme() == "http"
                        && url.host_str().is_some_and(|s| {
                            s.strip_suffix(".diehao.localhost").is_some_and(|name| {
                                name.len() == 52
                                    && name
                                        .bytes()
                                        .all(|b| b.is_ascii_digit() || (b'a'..=b'v').contains(&b))
                            })
                        }))
            })
            .build();
        let window = match result {
            Ok(w) => w,
            Err(_) => {
                state.stop();
                return Err("无法创建 Code 工作台窗口".into());
            }
        };
        let host = state.host.clone();
        window.on_window_event(move |event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Ok(mut h) = host.lock() {
                    if h.owns(port) {
                        h.stop();
                    }
                }
            }
        });
    }
    if let Some(intent) = intent {
        state.run(move |h| h.send(&intent)).await?;
    }
    Ok(())
}

pub async fn handle(app: AppHandle, webview: Webview, request: Value) -> Result<Value, String> {
    let state = app.state::<CodeWorkbench>();
    let _guard = state
        .gate
        .try_lock()
        .map_err(|_| "工作台正在处理其他操作")?;
    let req: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    match req {
        Request::Status {} => {}
        Request::Prepare { offline } => {
            let archive = if offline {
                let Some(path) = pick(&app, &webview, false).await? else {
                    return state.run(Runtime::status).await;
                };
                tauri::async_runtime::spawn_blocking(move || {
                    use std::io::Read;
                    let mut data = vec![];
                    std::fs::File::open(path)
                        .and_then(|f| f.take(MAX_ARCHIVE + 1).read_to_end(&mut data))
                        .map_err(|e| e.to_string())?;
                    Ok::<_, String>(data)
                })
                .await
                .map_err(|e| e.to_string())??
            } else {
                download().await?
            };
            state
                .run(move |h| runtime::install(&h.root, archive))
                .await?;
        }
        Request::Open { intent, browser } => open(&app, &state, intent, browser).await?,
        Request::Sample {} => state.run(Runtime::sample).await?,
        Request::InstallVsix {} => {
            if let Some(path) = pick(&app, &webview, true).await? {
                state.run(move |h| h.install_vsix(&path)).await?;
            }
        }
        Request::Clear { id } => {
            Uuid::parse_str(&id).map_err(|_| "结果标识无效")?;
            state.run(move |h| h.clear(&id)).await?;
        }
        Request::Close {} => {
            if let Some(window) = app.get_webview_window(LABEL) {
                window.close().map_err(|e| e.to_string())?;
            } else {
                state.stop();
            }
        }
    }
    state.run(Runtime::status).await
}
