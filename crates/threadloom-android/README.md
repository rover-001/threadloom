# threadloom-android

Android integration for the [Threadloom](https://github.com/Parth3930/threadloom) full-stack Rust framework.

It runs your Threadloom frontend inside a native Android app using `tao` + `wry`, and serves the built frontend (`dist/`) either from a hot-reloading dev server or embedded directly in the APK.

## Features

- Compile-time embedded frontend assets with [`AndroidConfig::embedded`] (`rust-embed`)
- In-process `threadloom://localhost/` custom protocol with SPA fallback to `index.html`
- Development hot reload through `adb reverse` and `THREADLOOM_DEV_PORT`
- Filesystem loading via `prod_dir` for custom layouts
- Safe asset lookup (path traversal rejected, correct MIME types, status codes)
- Configurable WebView background color

## Usage with `distaff` (recommended)

`distaff` generates and manages the Android glue automatically. In your project:

```bash
# Development: dev server on the host + adb reverse + hot reload
distaff run --android

# Production: frontend is built and embedded into the APK (no dev server needed)
distaff build android
# APK: android/app/build/outputs/apk/release/
```

`distaff` adds `threadloom-android` and `rust-embed` to `Cargo.toml`, creates/patches the `android/` Gradle project, and writes a managed block into `src/lib.rs`:

```rust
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
```

Set `THREADLOOM_ANDROID_PACKAGE=com.example.app` before the first `distaff run --android` / `distaff build android` to choose the Android package name (default: `com.threadloom.app`). For an existing Android project, the package declared in `android/app/build.gradle` is used.

## Manual configuration

```rust
use threadloom_android::{run_android_app_with_config, AndroidConfig};

// Development server (e.g. http://localhost:3000/)
run_android_app_with_config(AndroidConfig::dev_port(3000));
// or a custom URL
run_android_app_with_config(AndroidConfig::dev_url("http://localhost:3000/"));

// Compile-time embedded dist/ (requires `rust-embed` with `#[folder = "dist"]`)
run_android_app_with_config(AndroidConfig::embedded::<MyAssets>());

// Runtime directory on device
run_android_app_with_config(AndroidConfig::prod_dir("/data/local/tmp/dist"));
```

`AndroidConfig` exposes `dev_url`, `prod_dir`, `embedded_assets`, and `background_color`. Serving precedence is:

1. `dev_url`
2. `embedded_assets`
3. `prod_dir`
4. a diagnostic HTML page explaining how to provide assets

`run_android_app()` remains available as a backwards-compatible entry point using `AndroidConfig::from_env()` (`THREADLOOM_DEV_PORT` at runtime or compile time, otherwise the diagnostic page). Generated apps use their own `run_android_app` with embedded assets so production never needs a host dev server or `adb reverse`.

### Helpers

- `AndroidConfig::dev(port)` / `dev_port(port)` / `dev_url(url)`
- `AndroidConfig::prod_dir(dir)`
- `AndroidConfig::embedded::<T>()` and `embedded_assets::<T>()`
- `AndroidConfig::from_env()`
- `resolve_asset_path(uri_path)` — maps `/` and extension-less routes to `index.html`
- `lookup_asset(uri_path, &loader)` — applies SPA fallback and rejects traversal

These helpers are host-testable even though the runtime entry points only run on Android.

## Development vs production

| Mode | Frontend source | How to run |
|---|---|---|
| Development | Host `distaff` dev server via `http://localhost:<port>/` | `distaff run --android` (runs `adb reverse tcp:<port> tcp:<port>` and passes `-PthreadloomDevPort=<port>`) |
| Production | Compile-time embedded `dist/` inside the native library | `distaff build android` (release build, `THREADLOOM_DEV_PORT` cleared) |

The Gradle `buildRust` task forwards `-PthreadloomDevPort=<port>` as `THREADLOOM_DEV_PORT` for dev builds and sets it to an empty string for release builds, so a stray host environment variable cannot bake a dev server URL into a production APK.

## Prerequisites for Android builds

- Android SDK/NDK and `ANDROID_HOME`/`NDK_HOME` configured
- Rust Android target, e.g. `rustup target add aarch64-linux-android`
- `cargo-ndk` (`cargo install cargo-ndk`)
- Gradle and JDK 17

## Limitations

- The `tao`/`wry` runtime entry points are compiled only for `target_os = "android"`; calling `run_android_app_with_config` on other targets prints a diagnostic message.
- Embedded assets are captured at compile time. Rebuild the native library (or APK) after rebuilding the web frontend.
- The generated glue is intentionally minimal; use `AndroidConfig` directly if you need custom Rust-side Android setup.
