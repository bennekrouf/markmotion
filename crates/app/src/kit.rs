//! Names MarkMotion to desktop-kit, the code every mayorana desktop app shares (the update
//! check and the licence rule), and lends it MarkMotion's HTTP client, as PolishCast does.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use desktop_kit::http::{Method, Request, Response};

/// The product id api0's plans list to make MarkMotion Pro (a plan with `*` covers it too).
pub const PRODUCT: &str = "markmotion";

/// First thing in `main`: until then, nothing in desktop-kit records or sends.
pub fn init() {
    desktop_kit::init(desktop_kit::App {
        id: "markmotion",
        name: "MarkMotion",
        version: env!("CARGO_PKG_VERSION"),
        // MarkMotion sends no usage statistics; this only names its folder.
        telemetry_folder: "markmotion",
        product: PRODUCT,
        licence_file,
        http,
    });
}

/// ureq blocks, so the request runs on a blocking thread. Certificates are checked by the
/// operating system, as for the ffmpeg download (see `markmotion_render::http`).
fn http(req: Request) -> Pin<Box<dyn Future<Output = Option<Response>> + Send>> {
    Box::pin(async move {
        tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = markmotion_render::http::config()
                .timeout_global(Some(req.timeout))
                .http_status_as_error(false)
                .build()
                .into();
            let mut response = match req.method {
                Method::Get => {
                    let mut request = agent.get(&req.url).header("User-Agent", &req.user_agent);
                    for (name, value) in &req.headers {
                        request = request.header(*name, value);
                    }
                    request.call()
                }
                Method::Post => {
                    let mut request = agent.post(&req.url).header("User-Agent", &req.user_agent);
                    for (name, value) in &req.headers {
                        request = request.header(*name, value);
                    }
                    match req.json {
                        Some(json) => request.header("Content-Type", "application/json").send(json),
                        None => request.send_empty(),
                    }
                }
            }
            .ok()?;
            let status = response.status().as_u16();
            let body = response.body_mut().read_to_string().ok()?;
            Some(Response { status, body })
        })
        .await
        .ok()?
    })
}

/// Where the app keeps api0's last answer about its licence.
fn licence_file() -> Option<PathBuf> {
    Some(crate::licence::data_dir()?.join("licence.json"))
}
