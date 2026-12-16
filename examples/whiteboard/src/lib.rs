#[cfg(target_arch = "wasm32")]
pub mod pages;
#[cfg(target_arch = "wasm32")]
pub mod routes;
#[cfg(target_arch = "wasm32")]
pub mod store;

pub mod api;
#[cfg(not(target_arch = "wasm32"))]
pub mod ws;
#[cfg(not(target_arch = "wasm32"))]
pub mod api_routes;
#[cfg(not(target_arch = "wasm32"))]
pub mod db;

// --- threadloom-android managed entry (do not edit) ---
#[cfg(target_os = "android")]
pub use threadloom_android::tao;

#[cfg(target_os = "android")]
#[derive(rust_embed::RustEmbed)]
#[folder = "dist"]
struct ThreadloomAndroidAssets;

#[cfg(target_os = "android")]
fn threadloom_android_config() -> threadloom_android::AndroidConfig {
    let runtime_port = std::env::var("THREADLOOM_DEV_PORT")
        .ok()
        .and_then(|port| port.trim().parse::<u16>().ok());
    let build_port = option_env!("THREADLOOM_DEV_PORT")
        .and_then(|port| port.trim().parse::<u16>().ok());
    if let Some(port) = runtime_port.or(build_port) {
        return threadloom_android::AndroidConfig::dev_port(port);
    }
    threadloom_android::AndroidConfig::embedded::<ThreadloomAndroidAssets>()
}

#[cfg(target_os = "android")]
pub fn run_android_app() {
    threadloom_android::run_android_app_with_config(threadloom_android_config());
}

#[cfg(target_os = "android")]
#[allow(non_snake_case)]
#[no_mangle]
pub extern "C" fn _tao_init() {
    threadloom_android::tao::android_binding!(
        com_threadloom,
        app,
        WryActivity,
        threadloom_android::wry::android_setup,
        run_android_app,
        threadloom_android::tao
    );
    threadloom_android::wry::android_binding!(com_threadloom, app, threadloom_android::wry);
}
