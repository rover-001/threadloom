# distaff

> The Threadloom CLI — new, dev, build, deploy, and Android.

`distaff` is the CLI tool for Threadloom projects. It handles project scaffolding, the hot-reload dev server, production builds for web/desktop/Android, and one-command Vercel deployment setup.

## Install

```bash
cargo install distaff
```

## Commands

| Command | Description |
|---|---|
| `distaff init` | Scaffold a new Threadloom project (interactive) |
| `distaff dev` / `distaff run` | Start the dev server with hot reload |
| `distaff dev --desktop` / `distaff run --desktop` | Run the native desktop app against the dev server |
| `distaff dev --android` / `distaff run --android` | Build, install, and launch the Android app with hot reload |
| `distaff build web` | Production web build |
| `distaff build desktop` | Production desktop build/package |
| `distaff build android` | Production Android APK with embedded frontend assets |
| `distaff build vercel` | Set up Vercel serverless deployment |

## Android

### Development (hot reload)

```bash
distaff run --android
```

This builds the web frontend, sets up/patch the `android/` project, starts the dev server, runs `adb reverse tcp:<port> tcp:<port>`, and launches Gradle `installDebug` with `-PthreadloomDevPort=<port>`. The WebView loads `http://localhost:<port>/` from the host dev server. A connected device or emulator and `adb` are required.

### Production (standalone APK)

```bash
distaff build android
# APK: android/app/build/outputs/apk/release/
```

The production build:

1. Builds the frontend in release mode (`dist/`).
2. Runs Android setup/patching (Cargo.toml, `src/lib.rs` glue, Gradle, manifest).
3. Compiles the native library with `cargo ndk` in `--release` mode while clearing `THREADLOOM_DEV_PORT`.
4. Embeds `dist/` into the library via `rust-embed` and serves it through an in-process `threadloom://localhost/` custom protocol with SPA fallback to `index.html`.

No host dev server or `adb reverse` is needed at runtime.

### Android setup behavior

- Adds `threadloom-android = { optional = true, version = "*" }`, `rust-embed`, and an `android = ["dep:threadloom-android"]` feature to `Cargo.toml`.
- Ensures a `[lib]` section with `crate-type = ["cdylib", "rlib"]`.
- Generates/updates `src/lib.rs` with a managed block (safe to re-run; replaces the previous managed block or migrates the legacy glue).
- Generates `android/` Gradle project files on first run, and patches existing projects (package/lib names, Gradle `buildRust` release + dev-port env handling, manifest `package` removal, `FileProvider`, ProGuard rules, file paths).
- Default Android package: `com.threadloom.app`. Override for a new project with `THREADLOOM_ANDROID_PACKAGE=com.example.app distaff run --android` (or `distaff build android`).

### Prerequisites

- Android SDK + NDK (`ANDROID_HOME` / `NDK_HOME`)
- Rust Android target, e.g. `rustup target add aarch64-linux-android`
- `cargo-ndk` (`cargo install cargo-ndk`; `distaff` will attempt to install it if missing)
- Gradle and JDK 17

See [`crates/threadloom-android/README.md`](../threadloom-android/README.md) for the runtime/config API.

## License

[MIT](../../LICENSE)

## Links

- [Threadloom GitHub Repository](https://github.com/Parth3930/threadloom)
