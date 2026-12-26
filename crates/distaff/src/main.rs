#![allow(warnings)]
use clap::{Parser, Subcommand};
use tracing::info;

mod server;
mod hot_reload;
mod plugins;
mod adapter;
mod init;
mod mod_gen;
mod hot_patch;

use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "android_java"]
struct AndroidJavaTemplate;

#[derive(Parser)]
#[command(name = "distaff")]
#[command(about = "Vite-equivalent dev tool for Threadloom and Rust UI frameworks", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the dev server with hot-reload
    Dev {
        #[arg(short, long, default_value_t = 3000)]
        port: u16,
        #[arg(long)]
        desktop: bool,
        #[arg(long)]
        android: bool,
        /// Show verbose debug logs
        #[arg(long)]
        verbose: bool,
    },
    /// Alias for Dev
    Run {
        #[arg(short, long, default_value_t = 3000)]
        port: u16,
        #[arg(long)]
        desktop: bool,
        #[arg(long)]
        android: bool,
        /// Show verbose debug logs
        #[arg(long)]
        verbose: bool,
    },
    /// Build the project for production
    Build {
        #[command(subcommand)]
        command: BuildCommand,
    },
    /// Initialize a new project
    Init,
    /// Start the Model Context Protocol (MCP) server for AI assistants
    Mcp,
    /// Update distaff to the latest version
    Update,
}

#[derive(Subcommand)]
pub enum BuildCommand {
    /// Build the web project for production
    Web,
    /// Build the desktop app
    Desktop,
    /// Build the android app
    Android,
    /// Setup project for Vercel serverless deployment
    Vercel,
}

fn check_update() {
    println!("Checking for distaff updates...");
    if let Ok(output) = std::process::Command::new("cargo").args(["search", "distaff", "--limit", "1"]).output() {
        let out = String::from_utf8_lossy(&output.stdout);
        let version = env!("CARGO_PKG_VERSION");
        if let Some(line) = out.lines().find(|l| l.starts_with("distaff = ")) {
            if let Some(start) = line.find('"') {
                if let Some(end) = line[start + 1..].find('"') {
                    let remote_version = &line[start + 1..start + 1 + end];
                    let parse = |v: &str| -> Vec<u32> {
                        v.split('.').filter_map(|s| s.parse().ok()).collect()
                    };
                    if parse(remote_version) > parse(version) {
                        println!("New version found (v{})! Updating from v{}...", remote_version, version);
                        let _ = std::process::Command::new("cargo").args(["install", "distaff"]).status();
                        return;
                    }
                }
            }
        }
        println!("Distaff is up to date (v{}).", version);
    }
}

fn convert_svg_to_icons() {
    let svg_path = std::path::Path::new("assets/favicon.svg");
    let png_path = std::path::Path::new("assets/icon.png");
    let ico_path = std::path::Path::new("assets/icon.ico");

    if svg_path.exists() && (!png_path.exists() || !ico_path.exists()) {
        use colored::Colorize;
        println!("{} auto-converting SVG to PNG/ICO", "[🖼️] icon:".blue());
        if let Ok(svg_data) = std::fs::read(svg_path) {
            let opt = resvg::usvg::Options::default();
            let mut fontdb = resvg::usvg::fontdb::Database::new();
            fontdb.load_system_fonts();
            if let Ok(tree) = resvg::usvg::Tree::from_data(&svg_data, &opt, &fontdb) {
                let size = tree.size();
                let width = (size.width() as u32).max(1);
                let height = (size.height() as u32).max(1);
                if let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(width, height) {
                    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
                    let rgba = pixmap.take();
                    if let Some(img_buffer) = image::RgbaImage::from_raw(width, height, rgba) {
                        let dynamic_img = image::DynamicImage::ImageRgba8(img_buffer);
                        if !png_path.exists() {
                            let _ = dynamic_img.save_with_format(png_path, image::ImageFormat::Png);
                        }
                        if !ico_path.exists() {
                            let _ = dynamic_img.save_with_format(ico_path, image::ImageFormat::Ico);
                        }
                    }
                }
            }
        }
    }
}

/// Render assets/favicon.svg into Android launcher icons (legacy mipmaps +
/// adaptive foreground/background) and wire them into the manifest.
fn generate_android_icons() -> anyhow::Result<()> {
    let svg_path = std::path::Path::new("assets/favicon.svg");
    if !svg_path.exists() {
        return Ok(());
    }

    use colored::Colorize;
    println!("{} generating Android launcher icons", "[📱] android:".blue());

    let opt = resvg::usvg::Options::default();
    let mut fontdb = resvg::usvg::fontdb::Database::new();
    fontdb.load_system_fonts();
    let svg_data = std::fs::read(svg_path)?;
    let tree = resvg::usvg::Tree::from_data(&svg_data, &opt, &fontdb)
        .map_err(|e| anyhow::anyhow!("failed to parse favicon.svg: {}", e))?;
    let size = tree.size();
    let w = (size.width() as u32).max(1);
    let h = (size.height() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| anyhow::anyhow!("failed to allocate pixmap"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    let rgba = pixmap.take();
    let base_img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| anyhow::anyhow!("failed to build image from pixmap"))?;
    let base = image::DynamicImage::ImageRgba8(base_img);

    // (density, px) where px is the launcher icon edge length.
    let densities: &[(&str, u32)] = &[
        ("mdpi", 48),
        ("hdpi", 72),
        ("xhdpi", 96),
        ("xxhdpi", 144),
        ("xxxhdpi", 192),
    ];

    // Dark backdrop so the (white, transparent) logo reads well on any launcher.
    let bg = image::Rgba([26u8, 26u8, 46u8, 255u8]);

    for (density, edge) in densities {
        let dir = format!("android/app/src/main/res/mipmap-{}", density);
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir)?;

        // Legacy icon: background colour + logo at 80% (with padding).
        let legacy_logo = ((*edge as f32) * 0.80) as u32;
        let logo = base.resize_exact(legacy_logo, legacy_logo, image::imageops::FilterType::Lanczos3);
        let mut legacy = image::RgbaImage::from_pixel(*edge, *edge, bg);
        let legacy_off = ((*edge - legacy_logo) / 2) as i64;
        image::imageops::overlay(&mut legacy, &logo, legacy_off, legacy_off);
        image::DynamicImage::ImageRgba8(legacy)
            .save_with_format(dir.join("ic_launcher.png"), image::ImageFormat::Png)?;

        // Adaptive foreground: transparent + logo within the 66% safe zone.
        let fg_size = ((*edge as f32) * 0.66) as u32;
        let fg = base.resize_exact(fg_size, fg_size, image::imageops::FilterType::Lanczos3);
        let mut fg_canvas = image::RgbaImage::new(*edge, *edge);
        let fg_off = ((*edge - fg_size) / 2) as i64;
        image::imageops::overlay(&mut fg_canvas, &fg, fg_off, fg_off);
        image::DynamicImage::ImageRgba8(fg_canvas)
            .save_with_format(dir.join("ic_launcher_foreground.png"), image::ImageFormat::Png)?;
    }

    // Adaptive-icon background colour.
    let values_dir = std::path::Path::new("android/app/src/main/res/values");
    std::fs::create_dir_all(values_dir)?;
    std::fs::write(
        values_dir.join("ic_launcher_background.xml"),
        r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <color name="ic_launcher_background">#1a1a2e</color>
</resources>
"#,
    )?;

    // Adaptive-icon descriptor (API 26+, anydpi).
    let anydpi_dir = std::path::Path::new("android/app/src/main/res/mipmap-anydpi-v26");
    std::fs::create_dir_all(anydpi_dir)?;
    std::fs::write(
        anydpi_dir.join("ic_launcher.xml"),
        r#"<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background"/>
    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
"#,
    )?;

    // Point the manifest at the icon (idempotent + self-correcting).
    let manifest = std::path::Path::new("android/app/src/main/AndroidManifest.xml");
    if manifest.exists() {
        let raw = std::fs::read_to_string(manifest)?;
        let mut lines: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
        // Drop any pre-existing icon attribute (whether well-placed or dangling).
        lines.retain(|l| l.trim() != "android:icon=\"@mipmap/ic_launcher\"");
        // Insert it inside the <application> opening tag.
        if let Some(idx) = lines
            .iter()
            .position(|l| l.trim_start().starts_with("<application"))
        {
            let already = lines
                .get(idx + 1)
                .map_or(false, |l| l.contains("android:icon"));
            if !already {
                let indent = " ".repeat(lines[idx].len() - lines[idx].trim_start().len());
                lines.insert(
                    idx + 1,
                    format!("{}android:icon=\"@mipmap/ic_launcher\"", indent),
                );
            }
        }
        std::fs::write(manifest, lines.join("\n"))?;
    }

    Ok(())
}

fn toml_section_bounds(lines: &[String], header: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.trim() == header)?;
    let mut end = lines.len();
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            end = i;
            break;
        }
    }
    Some((start, end))
}

fn toml_section_value(lines: &[String], header: &str, key: &str) -> Option<String> {
    let (start, end) = toml_section_bounds(lines, header)?;
    for line in &lines[start + 1..end] {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&format!("{} =", key)) {
            let value = rest.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn toml_insert_in_section(lines: &mut Vec<String>, header: &str, new_line: &str) {
    if let Some((_, end)) = toml_section_bounds(lines, header) {
        let mut pos = end;
        while pos > 0 && lines[pos - 1].trim().is_empty() {
            pos -= 1;
        }
        lines.insert(pos, new_line.to_string());
    }
}

fn toml_append_section(lines: &mut Vec<String>, header: &str, body: &[&str]) {
    if !lines.is_empty() && !lines.last().map_or(true, |l| l.trim().is_empty()) {
        lines.push(String::new());
    }
    lines.push(header.to_string());
    for line in body {
        lines.push(line.to_string());
    }
}

fn has_toml_key(lines: &[String], key: &str) -> bool {
    lines.iter().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            return false;
        }
        trimmed
            .strip_prefix(key)
            .map_or(false, |rest| rest.trim_start().starts_with('='))
    })
}

fn ensure_android_feature(lines: &mut Vec<String>) -> bool {
    if let Some((start, end)) = toml_section_bounds(lines, "[features]") {
        let existing = (start + 1..end).find(|&i| {
            let trimmed = lines[i].trim_start();
            if trimmed.starts_with('#') {
                return false;
            }
            trimmed
                .strip_prefix("android")
                .map_or(false, |rest| rest.trim_start().starts_with('='))
        });
        if let Some(idx) = existing {
            if lines[idx].contains("threadloom-android") {
                return false;
            }
            let line = lines[idx].clone();
            if let Some(close) = line.rfind(']') {
                let mut updated = line;
                let before = updated[..close].trim_end();
                if !before.ends_with('[') && !before.ends_with(',') {
                    updated.insert(close, ',');
                }
                let close = updated.rfind(']').unwrap();
                let insert_at = updated[..close].trim_end().len();
                updated.insert_str(insert_at, " \"dep:threadloom-android\"");
                lines[idx] = updated;
            } else {
                lines[idx] = "android = [\"dep:threadloom-android\"]".to_string();
            }
            return true;
        }
        lines.insert(
            start + 1,
            "android = [\"dep:threadloom-android\"]".to_string(),
        );
        true
    } else {
        toml_append_section(
            lines,
            "[features]",
            &["android = [\"dep:threadloom-android\"]"],
        );
        true
    }
}

fn cargo_package_name(cargo_toml: &str) -> String {
    let lines: Vec<String> = cargo_toml.lines().map(String::from).collect();
    toml_section_value(&lines, "[package]", "name").unwrap_or_else(|| "app".to_string())
}

fn cargo_lib_name(cargo_toml: &str, pkg_name: &str) -> String {
    let lines: Vec<String> = cargo_toml.lines().map(String::from).collect();
    let safe_pkg_name = pkg_name.replace('-', "_");
    if let Some(value) = toml_section_value(&lines, "[lib]", "name") {
        return value;
    }
    if toml_section_bounds(&lines, "[lib]").is_some() {
        // Cargo defaults [lib] name to the package name when omitted.
        return safe_pkg_name;
    }
    format!("{}_lib", safe_pkg_name)
}

fn cargo_lib_path(cargo_toml: &str) -> std::path::PathBuf {
    let lines: Vec<String> = cargo_toml.lines().map(String::from).collect();
    toml_section_value(&lines, "[lib]", "path")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("src/lib.rs"))
}

fn android_binding_idents(package: &str) -> (String, String) {
    let segments: Vec<String> = package
        .split('.')
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('-', "_"))
        .collect();
    if segments.len() >= 2 {
        let domain = segments[..segments.len() - 1].join("_");
        let pkg = segments[segments.len() - 1].clone();
        (domain, pkg)
    } else if segments.len() == 1 {
        ("com".to_string(), segments[0].clone())
    } else {
        ("com_threadloom".to_string(), "app".to_string())
    }
}

fn detect_android_package_from(gradle: &str, manifest: &str) -> Option<String> {
    for line in gradle.lines() {
        let trimmed = line.trim();
        if (trimmed.starts_with("namespace ") || trimmed.starts_with("applicationId "))
            && !trimmed.starts_with('#')
        {
            if let Some(start) = trimmed.find(|c| c == '\'' || c == '"') {
                let quote = trimmed.as_bytes()[start] as char;
                if let Some(end) = trimmed[start + 1..].find(quote) {
                    let value = &trimmed[start + 1..start + 1 + end];
                    if !value.trim().is_empty() {
                        return Some(value.trim().to_string());
                    }
                }
            }
        }
    }
    // Older AGP projects declared the package on <manifest package=...>.
    if let Some(idx) = manifest.find("<manifest") {
        let rest = &manifest[idx..];
        if let Some(pkg_pos) = rest.find("package=\"") {
            let value_start = pkg_pos + "package=\"".len();
            if let Some(end) = rest[value_start..].find('"') {
                let value = &rest[value_start..value_start + end];
                if !value.trim().is_empty() {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

fn detect_android_package(android_dir: &std::path::Path) -> String {
    let gradle = std::fs::read_to_string(android_dir.join("app/build.gradle")).unwrap_or_default();
    let manifest =
        std::fs::read_to_string(android_dir.join("app/src/main/AndroidManifest.xml"))
            .unwrap_or_default();
    if let Some(package) = detect_android_package_from(&gradle, &manifest) {
        return package;
    }
    if let Ok(pkg) = std::env::var("THREADLOOM_ANDROID_PACKAGE") {
        if !pkg.trim().is_empty() {
            return pkg.trim().to_string();
        }
    }
    "com.threadloom.app".to_string()
}

fn android_lib_name_in_kotlin(content: &str) -> Option<String> {
    let marker = "System.loadLibrary(\"";
    let start = content.find(marker)? + marker.len();
    let end = content[start..].find('"')?;
    Some(content[start..start + end].to_string())
}

fn patch_cargo_toml_for_android(cargo_toml: &str, lib_name: &str) -> (String, bool) {
    let mut lines: Vec<String> = cargo_toml.lines().map(String::from).collect();
    let mut changed = false;

    let android_deps = "[target.'cfg(target_os = \"android\")'.dependencies]";

    if !has_toml_key(&lines, "threadloom-android") {
        let dep = "threadloom-android = { optional = true, version = \"*\" }";
        if toml_section_bounds(&lines, android_deps).is_some() {
            toml_insert_in_section(&mut lines, android_deps, dep);
        } else {
            toml_append_section(&mut lines, android_deps, &[dep]);
        }
        changed = true;
    }

    if ensure_android_feature(&mut lines) {
        changed = true;
    }

    if !has_toml_key(&lines, "rust-embed") {
        let dep = "rust-embed = { version = \"8\", features = [\"debug-embed\"] }";
        if toml_section_bounds(&lines, android_deps).is_some() {
            toml_insert_in_section(&mut lines, android_deps, dep);
        } else {
            toml_append_section(&mut lines, android_deps, &[dep]);
        }
        changed = true;
    }

    if toml_section_bounds(&lines, "[lib]").is_none() {
        toml_append_section(
            &mut lines,
            "[lib]",
            &[
                &format!("name = \"{}\"", lib_name),
                "crate-type = [\"cdylib\", \"rlib\"]",
                "path = \"src/lib.rs\"",
            ],
        );
        changed = true;
    } else if let Some((start, mut end)) = toml_section_bounds(&lines, "[lib]") {
        let has_name = lines[start + 1..end].iter().any(|l| {
            let t = l.trim_start();
            !t.starts_with('#')
                && t.strip_prefix("name")
                    .map_or(false, |r| r.trim_start().starts_with('='))
        });
        if !has_name {
            lines.insert(start + 1, format!("name = \"{}\"", lib_name));
            changed = true;
            end += 1;
        }
        let crate_type_idx = lines[start + 1..end]
            .iter()
            .position(|l| {
                let t = l.trim_start();
                !t.starts_with('#')
                    && t.strip_prefix("crate-type")
                        .map_or(false, |r| r.trim_start().starts_with('='))
            })
            .map(|i| start + 1 + i);
        match crate_type_idx {
            Some(idx) => {
                if !lines[idx].contains("cdylib") || !lines[idx].contains("rlib") {
                    lines[idx] = "crate-type = [\"cdylib\", \"rlib\"]".to_string();
                    changed = true;
                }
            }
            None => {
                lines.insert(
                    start + 1,
                    "crate-type = [\"cdylib\", \"rlib\"]".to_string(),
                );
                changed = true;
            }
        }
    }

    let mut out = lines.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    (out, changed)
}

fn brace_delta(line: &str) -> i32 {
    let mut delta = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        match c {
            '"' => in_string = true,
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn extract_modules_for_lib(main_rs: &str) -> String {
    let mut out = String::new();
    let mut attrs: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    for line in main_rs.lines() {
        let trimmed = line.trim();
        if depth == 0 {
            if trimmed.is_empty() {
                attrs.clear();
            } else if trimmed.starts_with("#[") {
                attrs.push(trimmed.to_string());
            } else {
                let decl = if trimmed.starts_with("pub mod ") && trimmed.ends_with(';') {
                    Some(trimmed.to_string())
                } else if let Some(rest) = trimmed.strip_prefix("mod ") {
                    rest.ends_with(';').then(|| format!("pub mod {}", rest))
                } else {
                    None
                };
                if let Some(decl) = decl {
                    for attr in attrs.drain(..) {
                        out.push_str(&attr);
                        out.push('\n');
                    }
                    out.push_str(&decl);
                    out.push('\n');
                } else {
                    attrs.clear();
                }
            }
        }
        depth = (depth + brace_delta(trimmed)).max(0);
    }
    out
}

fn find_legacy_android_block_start(content: &str) -> Option<usize> {
    let has_legacy = content.contains("pub use threadloom_android::run_android_app;")
        || content.contains("pub use threadloom_android::tao;")
        || content.contains("threadloom_android::tao::android_binding!")
        || content.contains("threadloom_android::wry::android_binding!");
    if !has_legacy {
        return None;
    }
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let first = lines.iter().position(|l| l.contains("threadloom_android"))?;
    let mut start_idx = first;
    while start_idx > 0 && lines[start_idx - 1].trim().starts_with("#[") {
        start_idx -= 1;
    }
    let offset: usize = lines[..start_idx].iter().map(|l| l.len()).sum();
    Some(offset)
}

fn render_android_lib_rs(existing: &str, package: &str) -> String {
    const MARKER: &str = "// --- threadloom-android managed entry (do not edit) ---";

    let mut content = existing.to_string();
    if let Some(idx) = content.find(MARKER) {
        content.truncate(idx);
    } else if let Some(idx) = find_legacy_android_block_start(&content) {
        content.truncate(idx);
    }

    let (domain, package_ident) = android_binding_idents(package);
    let trimmed = content.trim_end();
    let block = format!(
        r#"{MARKER}
#[cfg(target_os = "android")]
pub use threadloom_android::tao;

#[cfg(target_os = "android")]
#[derive(rust_embed::RustEmbed)]
#[folder = "dist"]
struct ThreadloomAndroidAssets;

#[cfg(target_os = "android")]
fn threadloom_android_config() -> threadloom_android::AndroidConfig {{
    let runtime_port = std::env::var("THREADLOOM_DEV_PORT")
        .ok()
        .and_then(|port| port.trim().parse::<u16>().ok());
    let build_port = option_env!("THREADLOOM_DEV_PORT")
        .and_then(|port| port.trim().parse::<u16>().ok());
    if let Some(port) = runtime_port.or(build_port) {{
        return threadloom_android::AndroidConfig::dev_port(port);
    }}
    threadloom_android::AndroidConfig::embedded::<ThreadloomAndroidAssets>()
}}

#[cfg(target_os = "android")]
pub fn run_android_app() {{
    threadloom_android::run_android_app_with_config(threadloom_android_config());
}}

#[cfg(target_os = "android")]
#[allow(non_snake_case)]
#[no_mangle]
pub extern "C" fn _tao_init() {{
    threadloom_android::tao::android_binding!(
        {domain},
        {package_ident},
        WryActivity,
        threadloom_android::wry::android_setup,
        run_android_app,
        threadloom_android::tao
    );
    threadloom_android::wry::android_binding!({domain}, {package_ident}, threadloom_android::wry);
}}
"#,
        domain = domain,
        package_ident = package_ident
    );

    if trimmed.is_empty() {
        block
    } else {
        format!("{}\n\n{}", trimmed, block)
    }
}

fn ensure_lib_rs_for_android(
    lib_path: &std::path::Path,
    package: &str,
) -> anyhow::Result<()> {
    if !lib_path.exists() {
        if let Some(parent) = lib_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let main_rs = std::fs::read_to_string("src/main.rs").unwrap_or_default();
        let lib_content = extract_modules_for_lib(&main_rs);
        std::fs::write(lib_path, lib_content)?;
    }

    let existing = std::fs::read_to_string(lib_path)?;
    let new_content = render_android_lib_rs(&existing, package);
    if new_content != existing {
        std::fs::write(lib_path, new_content)?;
    }
    Ok(())
}

fn patch_gradle_build_rust(gradle: &str) -> String {
    let mut lines: Vec<String> = gradle.lines().map(String::from).collect();
    let is_build_rust_cmd = |line: &str| {
        line.contains("commandLine") && line.contains("cargo") && line.contains("ndk")
    };
    let Some(cmd_idx) = lines.iter().position(|l| is_build_rust_cmd(l)) else {
        return gradle.to_string();
    };

    if !lines[cmd_idx].contains("--release") {
        if lines[cmd_idx].contains("'build'") {
            lines[cmd_idx] = lines[cmd_idx].replacen("'build'", "'build', '--release'", 1);
        } else if lines[cmd_idx].contains("\"build\"") {
            lines[cmd_idx] = lines[cmd_idx].replacen("\"build\"", "\"build\", \"--release\"", 1);
        } else if lines[cmd_idx].contains("'--lib'") {
            lines[cmd_idx] = lines[cmd_idx].replacen("'--lib'", "'--release', '--lib'", 1);
        } else if lines[cmd_idx].contains("\"--lib\"") {
            lines[cmd_idx] = lines[cmd_idx].replacen("\"--lib\"", "\"--release\", \"--lib\"", 1);
        } else if lines[cmd_idx].contains("'--features'") {
            lines[cmd_idx] =
                lines[cmd_idx].replacen("'--features'", "'--release', '--features'", 1);
        } else if lines[cmd_idx].contains("\"--features\"") {
            lines[cmd_idx] =
                lines[cmd_idx].replacen("\"--features\"", "\"--release\", \"--features\"", 1);
        }
    }

    if !lines.iter().any(|l| l.contains("threadloomDevPort")) {
        let indent: String = lines[cmd_idx]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let block = [
            format!("{}def devPort = project.findProperty('threadloomDevPort')", indent),
            format!("{}if (devPort != null) {{", indent),
            format!(
                "{}    environment 'THREADLOOM_DEV_PORT', devPort.toString()",
                indent
            ),
            format!("{}}} else {{", indent),
            format!("{}    environment 'THREADLOOM_DEV_PORT', ''", indent),
            format!("{}}}", indent),
        ];
        for (offset, line) in block.into_iter().enumerate() {
            lines.insert(cmd_idx + offset, line);
        }
    }

    let cmd_idx = lines
        .iter()
        .position(|l| is_build_rust_cmd(l))
        .unwrap_or(cmd_idx);
    if !lines.iter().any(|l| l.contains("upToDateWhen")) {
        let indent: String = lines[cmd_idx]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        lines.insert(
            cmd_idx + 1,
            format!("{}outputs.upToDateWhen {{ false }}", indent),
        );
    }

    let mut out = lines.join("\n");
    if gradle.ends_with('\n') && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn patch_manifest_for_android(raw: &str, lib_name: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let mut line = line.to_string();
        if line.trim_start().starts_with("<manifest") {
            if let Some(pkg_pos) = line.find(" package=\"") {
                if let Some(end) = line[pkg_pos + " package=\"".len()..].find('"') {
                    let end_abs = pkg_pos + " package=\"".len() + end + 1;
                    line.replace_range(pkg_pos..end_abs, "");
                }
            }
        }
        if line.contains("android.app.lib_name") {
            if let Some(val_pos) = line.find("android:value=\"") {
                let start = val_pos + "android:value=\"".len();
                if let Some(end) = line[start..].find('"') {
                    line.replace_range(start..start + end, lib_name);
                }
            }
        }
        lines.push(line);
    }
    let mut out = lines.join("\n");
    if raw.ends_with('\n') || !out.is_empty() {
        out.push('\n');
    }

    for (attribute, inserted) in [
        ("hardwareAccelerated", "\n        android:hardwareAccelerated=\"true\""),
        ("usesCleartextTraffic", "\n        android:usesCleartextTraffic=\"true\""),
    ] {
        if !out.contains(attribute) {
            if let Some(app_start) = out.find("<application") {
                if let Some(rel_gt) = out[app_start..].find('>') {
                    let gt = app_start + rel_gt;
                    out.insert_str(gt, inserted);
                }
            }
        }
    }

    if !out.contains("FileProvider") {
        if let Some(pos) = out.find("</application>") {
            let provider = r#"        <provider
            android:name="androidx.core.content.FileProvider"
            android:authorities="${applicationId}.fileprovider"
            android:exported="false"
            android:grantUriPermissions="true">
            <meta-data
                android:name="android.support.FILE_PROVIDER_PATHS"
                android:resource="@xml/file_paths" />
        </provider>
"#;
            out.insert_str(pos, provider);
        }
    }
    out
}

fn patch_existing_android_project(
    android_root: &std::path::Path,
    package: &str,
    lib_name: &str,
) -> anyhow::Result<()> {
    let manifest_path = android_root.join("app/src/main/AndroidManifest.xml");
    if manifest_path.exists() {
        let raw = std::fs::read_to_string(&manifest_path)?;
        let out = patch_manifest_for_android(&raw, lib_name);
        if out != raw {
            std::fs::write(&manifest_path, out)?;
        }
    }

    let file_paths = android_root.join("app/src/main/res/xml/file_paths.xml");
    if !file_paths.exists() {
        if let Some(parent) = file_paths.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &file_paths,
            r#"<?xml version="1.0" encoding="utf-8"?>
<paths xmlns:android="http://schemas.android.com/apk/res/android">
    <external-files-path name="pictures" path="Pictures/" />
</paths>
"#,
        )?;
    }

    let proguard_path = android_root.join("app/proguard-rules.pro");
    if !proguard_path.exists() {
        std::fs::write(
            &proguard_path,
            format!(
                "-keep class {}.** {{ *; }}\n-keepclasseswithmembernames class * {{ native <methods>; }}\n",
                package
            ),
        )?;
    }

    let java_root = android_root.join("app/src/main/java");
    if java_root.exists() {
        for entry in walkdir::WalkDir::new(&java_root).into_iter().flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) != Some("kt") {
                continue;
            }
            let mut content = std::fs::read_to_string(entry.path())?;
            let original = content.clone();
            if let Some(old_lib) = android_lib_name_in_kotlin(&content) {
                if old_lib != lib_name {
                    content = content.replace(
                        &format!("System.loadLibrary(\"{}\")", old_lib),
                        &format!("System.loadLibrary(\"{}\")", lib_name),
                    );
                }
            }
            if package != "com.threadloom.app" {
                content = content.replace("com.threadloom.app", package);
            }
            if content != original {
                std::fs::write(entry.path(), content)?;
            }
        }
    }

    let gradle_path = android_root.join("app/build.gradle");
    if gradle_path.exists() {
        let gradle = std::fs::read_to_string(&gradle_path)?;
        let mut patched = patch_gradle_build_rust(&gradle);
        if patched.contains("proguardFiles")
            && !patched.contains("proguard-rules.pro")
            && patched.contains("getDefaultProguardFile('proguard-android-optimize.txt')")
        {
            patched = patched.replace(
                "getDefaultProguardFile('proguard-android-optimize.txt')",
                "getDefaultProguardFile('proguard-android-optimize.txt'), 'proguard-rules.pro'",
            );
        }
        if patched != gradle {
            std::fs::write(&gradle_path, patched)?;
        }
    }

    Ok(())
}

fn is_valid_android_package(package: &str) -> bool {
    !package.is_empty()
        && package.split('.').all(|segment| {
            let mut chars = segment.chars();
            match chars.next() {
                Some(first) if first.is_ascii_alphabetic() || first == '_' => {
                    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                }
                _ => false,
            }
        })
}

fn setup_android() -> anyhow::Result<()> {
    let ndk_check = std::process::Command::new("cargo")
        .args(["ndk", "--version"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    if ndk_check.is_err() || !ndk_check.unwrap().success() {
        use colored::Colorize;
        println!("{} cargo-ndk not found, installing...", "[📱] android:".blue());
        let status = std::process::Command::new("cargo")
            .args(["install", "cargo-ndk"])
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            anyhow::bail!(
                "cargo-ndk is required for Android builds; install it with `cargo install cargo-ndk`"
            );
        }
    }

    let cargo_toml_str = std::fs::read_to_string("Cargo.toml").unwrap_or_default();
    let pkg_name = cargo_package_name(&cargo_toml_str);
    let lib_name = cargo_lib_name(&cargo_toml_str, &pkg_name);

    let android_dir = std::path::Path::new("android");
    let android_existed = android_dir.exists();
    let package = if android_existed {
        detect_android_package(android_dir)
    } else {
        match std::env::var("THREADLOOM_ANDROID_PACKAGE") {
            Ok(pkg) if !pkg.trim().is_empty() => {
                let pkg = pkg.trim();
                if !is_valid_android_package(pkg) {
                    anyhow::bail!(
                        "invalid THREADLOOM_ANDROID_PACKAGE `{}` (expected e.g. com.example.app)",
                        pkg
                    );
                }
                pkg.to_string()
            }
            _ => "com.threadloom.app".to_string(),
        }
    };

    if !android_existed {
        use colored::Colorize;
        println!("{} creating android project template", "[📱] android:".green());
        std::fs::create_dir_all("android/app/src/main/res/values")?;
        std::fs::create_dir_all("android/app/src/main/res/xml")?;
        let java_pkg_dir = format!("android/app/src/main/java/{}", package.replace('.', "/"));
        std::fs::create_dir_all(&java_pkg_dir)?;

        for file in AndroidJavaTemplate::iter() {
            if let Some(embedded_file) = AndroidJavaTemplate::get(&file) {
                let rel_path = file
                    .as_ref()
                    .strip_prefix("com/threadloom/app/")
                    .unwrap_or(file.as_ref());
                let dst_path = std::path::Path::new(&java_pkg_dir).join(rel_path);
                if let Some(parent) = dst_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }

                if file.as_ref().ends_with(".kt") {
                    if let Ok(mut kotlin_code) = String::from_utf8(embedded_file.data.to_vec()) {
                        kotlin_code = kotlin_code.replace("whiteboard_lib", &lib_name);
                        kotlin_code = kotlin_code.replace("com.threadloom.app", &package);
                        let _ = std::fs::write(&dst_path, kotlin_code);
                        continue;
                    }
                }

                std::fs::write(&dst_path, embedded_file.data)?;
            }
        }

        std::fs::write(
            "android/app/src/main/res/xml/file_paths.xml",
            r#"<?xml version="1.0" encoding="utf-8"?>
<paths xmlns:android="http://schemas.android.com/apk/res/android">
    <external-files-path name="pictures" path="Pictures/" />
</paths>
"#,
        )?;

        std::fs::write(
            "android/app/proguard-rules.pro",
            format!(
                "-keep class {}.** {{ *; }}\n-keepclasseswithmembernames class * {{ native <methods>; }}\n",
                package
            ),
        )?;

        std::fs::write(
            "android/build.gradle",
            format!("{}\n", r#"
buildscript {
    repositories { google(); mavenCentral() }
    dependencies { 
        classpath 'com.android.tools.build:gradle:8.5.0' 
        classpath "org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.24"
    }
}
allprojects {
    repositories { google(); mavenCentral() }
}
        "#.trim()),
        )?;

        std::fs::write("android/settings.gradle", "include ':app'")?;
        std::fs::write(
            "android/gradle.properties",
            "android.useAndroidX=true\nandroid.enableJetifier=true\n",
        )?;

        std::fs::write(
            "android/app/build.gradle",
            format!(
                "{}\n",
                format!(
                    r#"
plugins {{
    id 'com.android.application'
    id 'org.jetbrains.kotlin.android'
}}
android {{
    namespace '{package}'
    compileSdk 34
    defaultConfig {{
        applicationId "{package}"
        minSdk 24
        targetSdk 34
        versionCode 1
        versionName "1.0"
    }}
    buildFeatures {{
        buildConfig = true
    }}
    buildTypes {{
        release {{
            minifyEnabled true
            proguardFiles getDefaultProguardFile('proguard-android-optimize.txt'), 'proguard-rules.pro'
        }}
    }}
    sourceSets {{
        main {{
            jniLibs.srcDirs = ['src/main/jniLibs']
        }}
    }}
    kotlinOptions {{
        jvmTarget = '17'
    }}
    compileOptions {{
        sourceCompatibility JavaVersion.VERSION_17
        targetCompatibility JavaVersion.VERSION_17
    }}
}}
dependencies {{
    implementation 'androidx.appcompat:appcompat:1.6.1'
    implementation 'androidx.webkit:webkit:1.8.0'
    implementation 'androidx.core:core-ktx:1.12.0'
    implementation 'org.jetbrains.kotlin:kotlin-stdlib:1.9.10'
}}
task buildRust(type: Exec) {{
    workingDir '../../'
    def devPort = project.findProperty('threadloomDevPort')
    if (devPort != null) {{
        environment 'THREADLOOM_DEV_PORT', devPort.toString()
    }} else {{
        environment 'THREADLOOM_DEV_PORT', ''
    }}
    commandLine 'cargo', 'ndk', '-t', 'arm64-v8a', '-o', 'android/app/src/main/jniLibs', 'build', '--release', '--lib', '--features', 'android'
    outputs.upToDateWhen {{ false }}
}}
tasks.whenTaskAdded {{ task ->
    if (task.name == 'javaPreCompileDebug' || task.name == 'javaPreCompileRelease') {{
        task.dependsOn buildRust
    }}
}}
        "#,
                    package = package
                )
                .trim()
            ),
        )?;

        std::fs::write(
            "android/app/src/main/AndroidManifest.xml",
            format!(
                "{}\n",
                format!(
                    r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <application
        android:allowBackup="true"
        android:usesCleartextTraffic="true"
        android:hardwareAccelerated="true"
        android:label="Threadloom App"
        android:theme="@style/Theme.AppCompat.Light.NoActionBar">
        <!-- tao/wry NativeActivity integration -->
        <activity android:name=".MainActivity"
                  android:exported="true"
                  android:configChanges="orientation|keyboardHidden|keyboard|screenSize|screenLayout|smallestScreenSize">
            <meta-data android:name="android.app.lib_name" android:value="{lib_name}" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
        <provider
            android:name="androidx.core.content.FileProvider"
            android:authorities="${{applicationId}}.fileprovider"
            android:exported="false"
            android:grantUriPermissions="true">
            <meta-data
                android:name="android.support.FILE_PROVIDER_PATHS"
                android:resource="@xml/file_paths" />
        </provider>
    </application>
</manifest>
        "#,
                    lib_name = lib_name
                )
                .trim()
            ),
        )?;

        std::fs::write(
            "android/gradlew",
            "#!/bin/sh\n# Fallback to system gradle if no wrapper\ngradle \"$@\"\n",
        )?;
        #[cfg(unix)]
        std::fs::set_permissions(
            "android/gradlew",
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )?;
    } else {
        patch_existing_android_project(android_dir, &package, &lib_name)?;
    }

    if std::path::Path::new("Cargo.toml").exists() {
        // Re-read in case it was just generated/modified.
        let cargo_toml = std::fs::read_to_string("Cargo.toml")?;
        let (patched, changed) = patch_cargo_toml_for_android(&cargo_toml, &lib_name);
        if changed {
            std::fs::write("Cargo.toml", patched.clone())?;
            use colored::Colorize;
            println!("{} auto-patched Cargo.toml for Android", "[📱] android:".green());
        }
        let lib_path = cargo_lib_path(&patched);
        ensure_lib_rs_for_android(&lib_path, &package)?;
    }

    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    let _ = colored::control::set_virtual_terminal(true);

    use colored::Colorize;

    let cli = Cli::parse();
    let verbose = matches!(&cli.command, Commands::Dev { verbose: true, .. } | Commands::Run { verbose: true, .. });
    let level = if verbose { tracing::Level::DEBUG } else { tracing::Level::INFO };

    tracing_subscriber::fmt()
        .without_time()
        .with_target(false)
        .with_level(false)
        .with_max_level(level)
        .init();

    if verbose {
        println!("{} verbose logging enabled — use RUST_LOG=trace for even more detail", "[🔍] debug:".yellow());
    }

    match &cli.command {
        Commands::Dev { port, desktop, android, .. } | Commands::Run { port, desktop, android, .. } => {

            if matches!(cli.command, Commands::Run { .. }) {
                check_update();
            }
            use colored::Colorize;
            println!("{} starting on port {}", "[🚀] distaff:".green(), port);
            println!("{} ⭐ Like Threadloom? Star us on GitHub! https://github.com/Parth3930/threadloom", "[⭐] support:".yellow());

            let mut plugins: Vec<Box<dyn plugins::DistaffPlugin + Send>> = vec![
                Box::new(plugins::TailwindPlugin),
                Box::new(plugins::AutoModPlugin),
                Box::new(plugins::SvgToComponentPlugin),
            ];

            for p in &mut plugins {
                if let Err(e) = p.on_build_start() {
                    tracing::error!("Plugin {} failed on build start: {}", p.name(), e);
                }
                if let Err(e) = p.on_dev_start() {
                    tracing::error!("Plugin {} failed on dev start: {}", p.name(), e);
                }
            }

            let adapter = adapter::FrameworkAdapter::detect(std::path::Path::new("."));
            println!("{} initial WASM build", "[🏗️] build:".yellow());
            let mut build_cmd = adapter.build_command();
            match build_cmd.status() {
                Ok(status) if status.success() => {}
                Ok(_) => {
                    tracing::error!("Build failed. Please check the errors above.");
                    std::process::exit(1);
                }
                Err(e) => {
                    tracing::error!("Failed to execute build command ({:?}). Is it installed? Error: {}", build_cmd.get_program(), e);
                    std::process::exit(1);
                }
            }

            let plugins = std::sync::Arc::new(std::sync::Mutex::new(plugins));

            if *android {
                if let Err(e) = setup_android() {
                    tracing::error!("Failed to setup android project: {}", e);
                    std::process::exit(1);
                }
                if let Err(e) = generate_android_icons() {
                    tracing::warn!("Failed to generate android launcher icon: {}", e);
                }
                
                let port_clone = *port;
                let plugins_clone = plugins.clone();
                tokio::spawn(async move {
                    if let Err(e) = server::start_dev_server(port_clone, plugins_clone).await {
                        tracing::error!("Dev server error: {}", e);
                    }
                });

                println!("{} port forwarding via adb", "[📱] android:".blue());
                let _ = std::process::Command::new("adb")
                    .args(["reverse", &format!("tcp:{}", port), &format!("tcp:{}", port)])
                    .status();

                println!("{} building android app", "[📱] android:".blue());
                
                let mut cmd = if cfg!(windows) {
                    let mut c = std::process::Command::new("cmd");
                    c.args(["/C", "gradle"]);
                    c
                } else {
                    std::process::Command::new("gradle")
                };
                let dev_prop = format!("-PthreadloomDevPort={}", port);
                let status = cmd
                    .current_dir("android")
                    .arg(&dev_prop)
                    .arg("installDebug")
                    .env("THREADLOOM_DEV_PORT", port.to_string())
                    .status();
                    
                if let Ok(s) = status {
                    if !s.success() {
                        tracing::error!("Failed to build android app");
                        crate::hot_reload::kill_all();
                        std::process::exit(1);
                    }
                } else {
                    tracing::error!("Failed to run gradle. Is it installed?");
                    crate::hot_reload::kill_all();
                    std::process::exit(1);
                }

                println!("{} launching android app", "[📱] android:".blue());
                let android_package = detect_android_package(std::path::Path::new("android"));
                let _ = std::process::Command::new("adb")
                    .args([
                        "shell",
                        "am",
                        "start",
                        "-n",
                        &format!("{}/.MainActivity", android_package),
                    ])
                    .status();
                
                println!("{} streaming logcat...", "[📱] android:".blue());
                let mut logcat = tokio::process::Command::new("adb")
                    .args(["logcat", "-v", "time", "-s", "Threadloom:V", "RustStdoutStderr:V"])
                    .spawn()?;
                    
                tokio::select! {
                    _ = logcat.wait() => {},
                    _ = tokio::signal::ctrl_c() => {
                        println!("{} shutting down...", "[👋] exit:".yellow());
                        let _ = std::process::Command::new("adb")
                            .args(["reverse", "--remove", &format!("tcp:{}", port)])
                            .status();
                    }
                }
                crate::hot_reload::kill_all();
                std::process::exit(0);
            } else if *desktop {
                let port_clone = *port;
                tokio::spawn(async move {
                    if let Err(e) = server::start_dev_server(port_clone, plugins).await {
                        tracing::error!("Dev server error: {}", e);
                    }
                });

                println!("{} building desktop window", "[💻] desktop:".blue());
                let build_status = std::process::Command::new("cargo")
                    .args(["build", "--bin", "desktop", "--features", "desktop", "--target-dir", "target/desktop"])
                    .status()?;
                if !build_status.success() {
                    tracing::error!("Failed to build desktop app");
                    crate::hot_reload::kill_all();
                    std::process::exit(1);
                }

                println!("{} starting desktop window", "[💻] desktop:".blue());
                let mut bin_path = std::path::PathBuf::from("target/desktop/debug/desktop");
                if cfg!(windows) { bin_path.set_extension("exe"); }
                if !bin_path.exists() {
                    bin_path = std::path::PathBuf::from("../target/desktop/debug/desktop");
                    if cfg!(windows) { bin_path.set_extension("exe"); }
                }
                if !bin_path.exists() {
                    bin_path = std::path::PathBuf::from("../../target/desktop/debug/desktop");
                    if cfg!(windows) { bin_path.set_extension("exe"); }
                }
                if !bin_path.exists() {
                    bin_path = std::path::PathBuf::from("target/debug/desktop");
                    if cfg!(windows) { bin_path.set_extension("exe"); }
                }
                let mut cmd = tokio::process::Command::new(bin_path);
                cmd.env("THREADLOOM_DEV_PORT", port.to_string());
                // ponytail: isolate child from parent console so Ctrl+C doesn't propagate
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    // CREATE_NEW_PROCESS_GROUP (0x00000200) prevents Ctrl+C forwarding
                    cmd.creation_flags(0x00000200);
                }
                let mut child = cmd.spawn()?;
                let child_pid = child.id();

                tokio::select! {
                    status = child.wait() => {
                        // Window closed by user (X button) — clean exit
                        if let Ok(s) = status {
                            if !s.success() {
                                tracing::error!("Desktop window exited with error");
                            }
                        }
                    }
                    _ = tokio::signal::ctrl_c() => {
                        println!("{} shutting down...", "[👋] exit:".yellow());
                        #[cfg(windows)]
                        if let Some(pid) = child_pid {
                            let _ = std::process::Command::new("taskkill")
                                .args(["/F", "/T", "/PID", &pid.to_string()])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status();
                        }
                        #[cfg(not(windows))]
                        let _ = child.kill().await;
                    }
                }
                crate::hot_reload::kill_all();
                std::process::exit(0);
            } else {
                tokio::select! {
                    res = server::start_dev_server(*port, plugins) => {
                        if let Err(e) = res {
                            tracing::error!("Server error: {}", e);
                        }
                    }
                    _ = tokio::signal::ctrl_c() => {
                        println!("{} shutting down...", "[👋] exit:".yellow());
                    }
                }
                crate::hot_reload::kill_all();
                std::process::exit(0);
            }
        }
        Commands::Build { command } => {
            match command {
                BuildCommand::Vercel => {
                    use colored::Colorize;
                    println!("{} Setting up Vercel serverless deployment...", "[🚀] vercel:".green());

                    // 1. Create api/ directory
                    let api_dir = std::path::Path::new("api");
                    if !api_dir.exists() {
                        let _ = std::fs::create_dir(api_dir);
                    }

                    // Read Cargo.toml to get package name
                    let cargo_toml = std::fs::read_to_string("Cargo.toml").unwrap_or_default();
                    let pkg_name = if let Some(name_line) = cargo_toml.lines().find(|l| l.starts_with("name = ")) {
                        name_line.replace("name = ", "").replace("\"", "").trim().to_string()
                    } else {
                        "distaff_landing".to_string()
                    };
                    let safe_pkg_name = pkg_name.replace("-", "_");

                    // 2. Write api/index.rs (vercel_runtime v2: TCP listener, no AWS Lambda env vars needed)
                    let index_content = format!(r#"use {}::api_routes;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {{
    let mut server = threadloom::server_types::Server::new();
    api_routes::configure_api(&mut server);
    threadloom::server_types::lambda_adapter::run(server).await
}}
"#, safe_pkg_name);
                    let _ = std::fs::write("api/index.rs", index_content);
                    println!("{} Created api/index.rs", "[+]".green());

                    // 3. Write vercel.json
                    let vercel_json = r#"{
  "rewrites": [
    { "source": "/api/(.*)", "destination": "/api/index" },
    { "source": "/(.*)", "destination": "/index.html" }
  ]
}"#;
                    let _ = std::fs::write("vercel.json", vercel_json);
                    println!("{} Created vercel.json", "[+]".green());

                    // 3.5 Write build_vercel.sh
                    let build_script = format!(r#"#!/bin/bash
set -e

if ! command -v rustup &> /dev/null; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    source $HOME/.cargo/env
fi

rustup target add wasm32-unknown-unknown
cargo fetch
npm run build:css
curl -sL https://github.com/trunk-rs/trunk/releases/download/v0.20.1/trunk-x86_64-unknown-linux-musl.tar.gz | tar -xz
./trunk build --release
cargo build --bin index --features lambda --release --target-dir target/vercel
"#);
                    let _ = std::fs::write("build_vercel.sh", build_script);
                    println!("{} Created build_vercel.sh", "[+]".green());
                    
                    // Update package.json if it exists
                    if let Ok(pkg_json) = std::fs::read_to_string("package.json") {
                        if pkg_json.contains("\"build:css\"") && !pkg_json.contains("\"build\":") {
                            let updated = pkg_json.replace(
                                "\"build:css\": \"tailwindcss -i ./src/input.css -o ./assets/tailwind.css\",",
                                "\"build\": \"bash build_vercel.sh\",\n    \"build:css\": \"tailwindcss -i ./src/input.css -o ./assets/tailwind.css\","
                            );
                            let _ = std::fs::write("package.json", updated);
                        }
                    }

                    // 4. Update Cargo.toml
                    if !cargo_toml.is_empty() {
                        let mut updated_toml = cargo_toml.clone();

                        // Add lambda feature to top-level [features]
                        if !updated_toml.contains("lambda = [\"threadloom/lambda\"]") {
                            if let Some(features_idx) = updated_toml.find("[features]") {
                                updated_toml.insert_str(features_idx + 10, "\nlambda = [\"threadloom/lambda\"]");
                            }
                        }

                        // Enable lambda in threadloom cfg dependency
                        if updated_toml.contains("features = [\"actix\"]") {
                            updated_toml = updated_toml.replace("features = [\"actix\"]", "features = [\"actix\", \"lambda\"]");
                        } else if !updated_toml.contains("lambda") {
                            updated_toml = updated_toml.replace(
                                "threadloom = { path = \"../crates/threadloom\" }",
                                "threadloom = { path = \"../crates/threadloom\", features = [\"actix\", \"lambda\"] }"
                            );
                        }

                        // Add tokio as a direct dep in non-wasm section (needed for #[tokio::main] macro)
                        if !updated_toml.contains("tokio = ") {
                            let tokio_dep = "tokio = { version = \"1\", features = [\"macros\", \"rt-multi-thread\", \"process\", \"signal\", \"net\", \"sync\", \"time\"] }\n";
                            if let Some(idx) = updated_toml.find("[target.'cfg(not(target_arch") {
                                // find the end of that section header line
                                if let Some(newline) = updated_toml[idx..].find('\n') {
                                    let insert_at = idx + newline + 1;
                                    updated_toml.insert_str(insert_at, tokio_dep);
                                }
                            }
                        }

                        // Add [lib]
                        if !updated_toml.contains("[lib]") {
                            updated_toml.push_str("\n\n[lib]\npath = \"src/lib.rs\"\n");
                        }

                        // Add [[bin]] index
                        if !updated_toml.contains("[[bin]]\nname = \"index\"") {
                            updated_toml.push_str("\n[[bin]]\nname = \"index\"\npath = \"api/index.rs\"\n");
                        }

                        if updated_toml != cargo_toml {
                            let _ = std::fs::write("Cargo.toml", &updated_toml);
                            println!("{} Updated Cargo.toml with Vercel targets and lambda feature", "[+]".green());
                        }
                    }

                    // 5. Ensure src/lib.rs exists
                    let lib_rs = std::path::Path::new("src/lib.rs");
                    if !lib_rs.exists() {
                        let main_rs = std::fs::read_to_string("src/main.rs").unwrap_or_default();
                        let mut lib_content = String::new();
                        for line in main_rs.lines() {
                            if line.starts_with("pub mod ") || line.starts_with("mod ") {
                                lib_content.push_str(&line.replace("mod ", "pub mod "));
                                lib_content.push('\n');
                            }
                        }
                        if lib_content.is_empty() {
                            lib_content.push_str("pub mod api;\npub mod api_routes;\n");
                        }
                        let _ = std::fs::write(lib_rs, lib_content);
                        println!("{} Generated src/lib.rs for serverless compilation", "[+]".green());
                    }

                    // 6. Write IDE settings to make rust-analyzer aware of lambda feature
                    // VS Code
                    let vscode_dir = std::path::Path::new(".vscode");
                    if !vscode_dir.exists() {
                        let _ = std::fs::create_dir(vscode_dir);
                    }
                    let settings_path = vscode_dir.join("settings.json");
                    let existing = std::fs::read_to_string(&settings_path).unwrap_or_default();
                    if !existing.contains("rust-analyzer.cargo.features") {
                        let new_settings = if existing.trim().is_empty() || existing.trim() == "{}" {
                            r#"{
  "rust-analyzer.cargo.features": ["lambda"],
  "tailwindCSS.experimental.classRegex": [
    "class\s*=\s*\"([^\"]*)\""
  ],
  "tailwindCSS.includeLanguages": {
    "rust": "html"
  }
}"#.to_string()
                        } else {
                            existing.replacen("{", "{\n  \"rust-analyzer.cargo.features\": [\"lambda\"],", 1)
                        };
                        let _ = std::fs::write(&settings_path, new_settings);
                        println!("{} Updated .vscode/settings.json for rust-analyzer", "[+]".green());
                    }

                    // Zed IDE
                    let zed_dir = std::path::Path::new(".zed");
                    if !zed_dir.exists() {
                        let _ = std::fs::create_dir(zed_dir);
                    }
                    let zed_settings_path = zed_dir.join("settings.json");
                    if !zed_settings_path.exists() || !std::fs::read_to_string(&zed_settings_path).unwrap_or_default().contains("lambda") {
                        let zed_settings = r#"{
  "lsp": {
    "rust-analyzer": {
      "initialization_options": {
        "cargo": {
          "features": ["lambda"]
        }
      }
    }
  }
}
"#;
                        let _ = std::fs::write(&zed_settings_path, zed_settings);
                        println!("{} Updated .zed/settings.json for rust-analyzer (Zed IDE)", "[+]".green());
                    }

                    println!("{} Vercel setup complete! Run `vercel deploy` to push.", "[✅] vercel:".green());
                }
                BuildCommand::Web | BuildCommand::Android | BuildCommand::Desktop => {
                    use colored::Colorize;
                    println!("{} production", "[🏗️] build:".yellow());
                    let mut plugins: Vec<Box<dyn plugins::DistaffPlugin + Send>> = vec![
                        Box::new(plugins::TailwindPlugin),
                        Box::new(plugins::AutoModPlugin),
                        Box::new(plugins::SvgToComponentPlugin),
                    ];
                    for p in &mut plugins {
                        if let Err(e) = p.on_build_start() {
                            tracing::error!("Plugin {} failed on build start: {}", p.name(), e);
                        }
                    }
                    let adapter = adapter::FrameworkAdapter::detect(std::path::Path::new("."));
                    let mut build_cmd = adapter.build_command_release();
                    match build_cmd.status() {
                        Ok(status) if status.success() => {
                            println!("{} Web built successfully", "[✅] web:".green());
                        }
                        Ok(_) => {
                            tracing::error!("Build failed. Please check the errors above.");
                            std::process::exit(1);
                        }
                        Err(e) => {
                            tracing::error!("Failed to execute build command ({:?}). Is it installed? Error: {}", build_cmd.get_program(), e);
                            std::process::exit(1);
                        }
                    }

                    if matches!(command, BuildCommand::Android) {
                        if let Err(e) = setup_android() {
                            tracing::error!("Failed to setup android project: {}", e);
                            std::process::exit(1);
                        }
                        if let Err(e) = generate_android_icons() {
                            tracing::warn!("Failed to generate android launcher icon: {}", e);
                        }
                        println!("{} building android app", "[📱] android:".blue());
                        
                        let mut cmd = if cfg!(windows) {
                            let mut c = std::process::Command::new("cmd");
                            c.args(["/C", "gradle"]);
                            c
                        } else {
                            std::process::Command::new("gradle")
                        };
                        
                        let status = cmd
                            .current_dir("android")
                            .args(["--no-daemon", "assembleRelease"])
                            .env_remove("THREADLOOM_DEV_PORT")
                            .status();
                            
                        match status {
                            Ok(status) if status.success() => {
                                println!("{} Android APK built in android/app/build/outputs/apk/release/", "[✅] android:".green());
                            }
                            Ok(_) => {
                                tracing::error!("Failed to build android app");
                                std::process::exit(1);
                            }
                            Err(e) => {
                                tracing::error!("Failed to run gradle for android: {}", e);
                                std::process::exit(1);
                            }
                        }
                    }

                    if matches!(command, BuildCommand::Desktop) {
                        println!("{} building desktop app", "[💻] desktop:".blue());
                        let status = std::process::Command::new("cargo")
                            .args(["build", "--release", "--bin", "desktop", "--features", "desktop"])
                            .status();
                        if let Ok(status) = status {
                            if status.success() {
                                println!("{} Desktop app built in target/release/", "[✅] desktop:".green());
                                
                                convert_svg_to_icons();
                                
                                println!("{} packaging installer", "[📦] package:".blue());
                                let packager_status = std::process::Command::new("cargo")
                                    .args(["packager", "--release"])
                                    .status();
                                
                                if let Ok(p) = packager_status {
                                    if p.success() {
                                        println!("{} Installer generated successfully", "[✅] package:".green());
                                    } else {
                                        tracing::error!("Failed to generate installer");
                                    }
                                } else {
                                    tracing::warn!("cargo-packager not found. Install it with: cargo install cargo-packager");
                                }
                            } else {
                                tracing::error!("Failed to build desktop app");
                            }
                        } else {
                            tracing::error!("Failed to run cargo build for desktop");
                        }
                    }
                }
            }
        }
        Commands::Init => {
            init::init_project()?;
        }
        Commands::Mcp => {
            let server = threadloom_mcp::McpServer::new();
            server.run_stdio().await?;
        }
        Commands::Update => {
            println!("Updating distaff to the latest version...");
            let status = std::process::Command::new("cargo").args(["install", "distaff", "--force"]).status()?;
            if status.success() {
                println!("Distaff updated successfully from crates.io!");
            } else {
                println!("Not found on crates.io, falling back to Git repository...");
                let git_status = std::process::Command::new("cargo")
                    .args(["install", "--git", "https://github.com/Parth3930/threadloom.git", "distaff", "--force"])
                    .status()?;
                if git_status.success() {
                    println!("Distaff updated successfully from Git!");
                } else {
                    eprintln!("Failed to update distaff.");
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_binding_idents_split_package() {
        assert_eq!(
            android_binding_idents("com.threadloom.app"),
            ("com_threadloom".to_string(), "app".to_string())
        );
        assert_eq!(
            android_binding_idents("com.example.my-app"),
            ("com_example".to_string(), "my_app".to_string())
        );
        assert_eq!(
            android_binding_idents("single"),
            ("com".to_string(), "single".to_string())
        );
    }

    #[test]
    fn parses_package_from_gradle_and_manifest() {
        let gradle = "android {\n    namespace 'com.acme.app'\n    defaultConfig {\n        applicationId \"com.acme.app\"\n    }\n}";
        assert_eq!(
            detect_android_package_from(gradle, ""),
            Some("com.acme.app".to_string())
        );
        let manifest = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.old.app">"#;
        assert_eq!(
            detect_android_package_from("", manifest),
            Some("com.old.app".to_string())
        );
        assert_eq!(detect_android_package_from("", ""), None);
    }

    #[test]
    fn validates_android_package_names() {
        assert!(is_valid_android_package("com.threadloom.app"));
        assert!(is_valid_android_package("com.acme_1.app2"));
        assert!(!is_valid_android_package(""));
        assert!(!is_valid_android_package("com..app"));
        assert!(!is_valid_android_package("com.1app"));
        assert!(!is_valid_android_package("com.my-app"));
    }

    #[test]
    fn patches_double_quoted_gradle_and_existing_devport_block() {
        let gradle = r#"task buildRust(type: Exec) {
    commandLine "cargo", "ndk", "-t", "arm64-v8a", "-o", "android/app/src/main/jniLibs", "build", "--lib", "--features", "android"
}
"#;
        let patched = patch_gradle_build_rust(gradle);
        assert!(patched.contains(
            "commandLine \"cargo\", \"ndk\", \"-t\", \"arm64-v8a\", \"-o\", \"android/app/src/main/jniLibs\", \"build\", \"--release\", \"--lib\", \"--features\", \"android\""
        ));
        assert!(patched.contains("threadloomDevPort"));
        assert!(patched.contains("outputs.upToDateWhen { false }"));
        assert_eq!(patch_gradle_build_rust(&patched), patched);
    }

    #[test]
    fn cargo_lib_name_and_path_detection() {
        let toml = r#"[package]
name = "my-app"
version = "0.1.0"

[lib]
name = "custom_lib"
crate-type = ["cdylib"]
path = "src/android_lib.rs"
"#;
        assert_eq!(cargo_package_name(toml), "my-app");
        assert_eq!(cargo_lib_name(toml, "my-app"), "custom_lib");
        assert_eq!(cargo_lib_path(toml), std::path::PathBuf::from("src/android_lib.rs"));

        let default_name = "[package]\nname = \"my-app\"\n";
        assert_eq!(cargo_lib_name(default_name, "my-app"), "my_app_lib");
        assert_eq!(cargo_lib_name("[lib]\ncrate-type = [\"cdylib\"]\n", "my-app"), "my_app");
    }

    #[test]
    fn patches_fresh_template_cargo_toml_idempotently() {
        let template = include_str!("../template/Cargo.toml.tmpl");
        let (patched, changed) = patch_cargo_toml_for_android(template, "demo_lib");
        assert!(changed);
        assert!(patched.contains("[target.'cfg(target_os = \"android\")'.dependencies]"));
        assert!(patched.contains("threadloom-android = { optional = true, version = \"*\" }"));
        assert!(patched.contains("rust-embed = { version = \"8\", features = [\"debug-embed\"] }"));
        assert!(patched.contains("android = [\"dep:threadloom-android\"]"));
        assert!(patched.contains("[lib]\nname = \"demo_lib\""));
        assert!(patched.contains("crate-type = [\"cdylib\", \"rlib\"]"));
        assert!(patched.parse::<toml::Value>().is_ok());

        let (again, changed_again) = patch_cargo_toml_for_android(&patched, "demo_lib");
        assert!(!changed_again);
        assert_eq!(patched, again);
    }

    #[test]
    fn patches_existing_cargo_toml_with_custom_feature_and_lib() {
        let toml = r#"[package]
name = "existing"
version = "0.1.0"

[features]
android = ["foo"]

[lib]
crate-type = ["cdylib"]

[target.'cfg(target_os = "android")'.dependencies]
serde = "1"
"#;
        let (patched, changed) = patch_cargo_toml_for_android(toml, "existing_lib");
        assert!(changed);
        assert!(patched.contains("android = [\"foo\", \"dep:threadloom-android\"]"));
        assert!(patched.contains("[lib]\nname = \"existing_lib\"\ncrate-type = [\"cdylib\", \"rlib\"]"));
        assert!(patched.contains("serde = \"1\"\nthreadloom-android"));
        assert!(patched.parse::<toml::Value>().is_ok());
    }

    #[test]
    fn extracts_modules_preserving_cfg_attributes() {
        let main_rs = r#"#![allow(unused)]
#[cfg(target_arch = "wasm32")]
mod pages;
pub mod already_public;
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
mod api_routes;

fn main() {
    #[cfg(test)]
    mod inside_function;
}
"#;
        let extracted = extract_modules_for_lib(main_rs);
        assert_eq!(
            extracted,
            "#[cfg(target_arch = \"wasm32\")]\npub mod pages;\npub mod already_public;\n#[cfg(not(target_arch = \"wasm32\"))]\n#[allow(dead_code)]\npub mod api_routes;\n"
        );
    }

    #[test]
    fn generates_and_migrates_android_glue_in_lib_rs() {
        let generated = render_android_lib_rs("pub mod api;\n", "com.acme.app");
        assert!(generated.contains("pub mod api;\n\n// --- threadloom-android managed entry"));
        assert!(generated.contains("AndroidConfig::embedded::<ThreadloomAndroidAssets>()"));
        assert!(generated.contains("com_acme,\n        app,"));
        assert!(generated.contains("threadloom_android::wry::android_binding!(com_acme, app,"));

        // Re-running replaces the managed block without duplicating it.
        let regenerated = render_android_lib_rs(&generated, "com.acme.app");
        assert_eq!(generated, regenerated);
        assert_eq!(regenerated.matches("managed entry").count(), 1);

        // Migrates the legacy generated glue block.
        let legacy = r#"pub mod api;

#[cfg(target_os = "android")]
pub use threadloom_android::tao;
#[cfg(target_os = "android")]
pub use threadloom_android::run_android_app;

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
"#;
        let migrated = render_android_lib_rs(legacy, "com.threadloom.app");
        assert!(migrated.starts_with("pub mod api;\n\n// --- threadloom-android managed entry"));
        assert_eq!(migrated.matches("_tao_init").count(), 1);
        assert!(!migrated.contains("pub use threadloom_android::run_android_app;"));
        assert!(migrated.contains("struct ThreadloomAndroidAssets"));
    }

    struct Restore<T: FnOnce()>(Option<T>);
    impl<T: FnOnce()> Drop for Restore<T> {
        fn drop(&mut self) {
            if let Some(f) = self.0.take() {
                f();
            }
        }
    }

    #[test]
    fn setup_android_creates_project_and_is_idempotent() {
        let _lock = static_lock();
        let root = std::env::temp_dir().join(format!(
            "threadloom-distaff-setup-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();

        let template = include_str!("../template/Cargo.toml.tmpl")
            .replace("name = \"demo\"", "name = \"my-app\"");
        std::fs::write(root.join("Cargo.toml"), template).unwrap();
        std::fs::write(
            root.join("src/main.rs"),
            "#[cfg(target_arch = \"wasm32\")]\nmod pages;\nmod api;\n\nfn main() {\n    mod nested;\n}\n",
        )
        .unwrap();

        let fake_bin = root.join("fake-bin");
        std::fs::create_dir_all(&fake_bin).unwrap();
        let fake_cargo = fake_bin.join("cargo");
        std::fs::write(
            &fake_cargo,
            "#!/bin/sh\nif [ \"$1\" = \"ndk\" ]; then echo cargo-ndk; exit 0; fi\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake_cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let old_cwd = std::env::current_dir().unwrap();
        let old_path = std::env::var("PATH").unwrap_or_default();
        let old_pkg = std::env::var("THREADLOOM_ANDROID_PACKAGE").ok();
        std::env::set_var(
            "PATH",
            format!("{}:{}", fake_bin.display(), old_path),
        );
        std::env::set_var("THREADLOOM_ANDROID_PACKAGE", "com.acme.app");
        std::env::set_current_dir(&root).unwrap();
        let _restore_cwd = Restore(Some(move || {
            let _ = std::env::set_current_dir(&old_cwd);
        }));
        let _restore_env = Restore(Some(move || {
            std::env::set_var("PATH", old_path);
            match &old_pkg {
                Some(p) => std::env::set_var("THREADLOOM_ANDROID_PACKAGE", p),
                None => std::env::remove_var("THREADLOOM_ANDROID_PACKAGE"),
            }
        }));

        setup_android().unwrap();

        let kotlin_dir = root.join("android/app/src/main/java/com/acme/app");
        assert!(kotlin_dir.join("MainActivity.kt").is_file());
        assert!(kotlin_dir.join("WryActivity.kt").is_file());
        let main_activity = std::fs::read_to_string(kotlin_dir.join("MainActivity.kt")).unwrap();
        assert!(main_activity.contains("package com.acme.app"));
        let wry_activity = std::fs::read_to_string(kotlin_dir.join("WryActivity.kt")).unwrap();
        assert!(wry_activity.contains("package com.acme.app"));
        assert!(wry_activity.contains("import com.acme.app.RustWebView"));
        assert!(wry_activity.contains("System.loadLibrary(\"my_app_lib\")"));

        let manifest =
            std::fs::read_to_string(root.join("android/app/src/main/AndroidManifest.xml")).unwrap();
        assert!(!manifest.contains("package=\""));
        assert!(manifest.contains("android:value=\"my_app_lib\""));
        assert!(manifest.contains("android:hardwareAccelerated=\"true\""));
        assert!(manifest.contains("androidx.core.content.FileProvider"));

        let gradle = std::fs::read_to_string(root.join("android/app/build.gradle")).unwrap();
        assert!(gradle.contains("namespace 'com.acme.app'"));
        assert!(gradle.contains("applicationId \"com.acme.app\""));
        assert!(gradle.contains("'--release', '--lib', '--features', 'android'"));
        assert!(gradle.contains("threadloomDevPort"));
        assert!(gradle.contains("outputs.upToDateWhen { false }"));
        assert!(root.join("android/app/proguard-rules.pro").is_file());
        assert!(root.join("android/app/src/main/res/xml/file_paths.xml").is_file());

        let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(cargo_toml.contains("threadloom-android = { optional = true, version = \"*\" }"));
        assert!(cargo_toml.contains("rust-embed = { version = \"8\", features = [\"debug-embed\"] }"));
        assert!(cargo_toml.contains("name = \"my_app_lib\""));
        assert!(cargo_toml.contains("android = [\"dep:threadloom-android\"]"));

        let lib_rs = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
        assert!(lib_rs.contains("pub mod pages;"));
        assert!(lib_rs.contains("pub mod api;"));
        assert!(!lib_rs.contains("nested"));
        assert!(lib_rs.contains("AndroidConfig::embedded::<ThreadloomAndroidAssets>()"));
        assert!(lib_rs.contains("threadloom_android::wry::android_binding!(com_acme, app,"));
        assert_eq!(lib_rs.matches("managed entry").count(), 1);

        // Running setup again should be a no-op.
        setup_android().unwrap();
        let lib_rs_again = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
        assert_eq!(lib_rs, lib_rs_again);
        let manifest_again =
            std::fs::read_to_string(root.join("android/app/src/main/AndroidManifest.xml")).unwrap();
        assert_eq!(manifest, manifest_again);
        let cargo_toml_again = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert_eq!(cargo_toml, cargo_toml_again);
        let gradle_again = std::fs::read_to_string(root.join("android/app/build.gradle")).unwrap();
        assert_eq!(gradle, gradle_again);

        drop(_restore_env);
        drop(_restore_cwd);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn static_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn patches_legacy_gradle_and_manifest() {
        let gradle = r#"android {
    defaultConfig {
        applicationId "com.threadloom.app"
    }
}
task buildRust(type: Exec) {
    workingDir '../../'
    commandLine 'cargo', 'ndk', '-t', 'arm64-v8a', '-o', 'android/app/src/main/jniLibs', 'build', '--lib', '--features', 'android'
}
"#;
        let patched = patch_gradle_build_rust(gradle);
        assert!(patched.contains("'build', '--release', '--lib', '--features', 'android'"));
        assert!(patched.contains("project.findProperty('threadloomDevPort')"));
        assert!(patched.contains("environment 'THREADLOOM_DEV_PORT', devPort.toString()"));
        assert!(patched.contains("environment 'THREADLOOM_DEV_PORT', ''"));
        assert!(patched.contains("outputs.upToDateWhen { false }"));
        assert_eq!(patch_gradle_build_rust(&patched), patched);

        let modern = r#"task buildRust(type: Exec) {
    workingDir '../../'
    def devPort = project.findProperty('threadloomDevPort')
    if (devPort != null) {
        environment 'THREADLOOM_DEV_PORT', devPort.toString()
    } else {
        environment 'THREADLOOM_DEV_PORT', ''
    }
    commandLine 'cargo', 'ndk', '-t', 'arm64-v8a', '-o', 'android/app/src/main/jniLibs', 'build', '--release', '--lib', '--features', 'android'
    outputs.upToDateWhen { false }
}
"#;
        assert_eq!(patch_gradle_build_rust(modern), modern);

        let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.threadloom.app">
    <application
        android:allowBackup="true"
        android:label="Threadloom App">
        <activity android:name=".MainActivity" android:exported="true">
            <meta-data android:name="android.app.lib_name" android:value="old_lib" />
        </activity>
    </application>
</manifest>
"#;
        let patched = patch_manifest_for_android(manifest, "new_lib");
        assert!(!patched.contains("package=\"com.threadloom.app\""));
        assert!(patched.contains("android:value=\"new_lib\""));
        assert!(patched.contains("android:hardwareAccelerated=\"true\""));
        assert!(patched.contains("android:usesCleartextTraffic=\"true\""));
        assert!(patched.contains("androidx.core.content.FileProvider"));
        assert!(patched.contains("android:authorities=\"${applicationId}.fileprovider\""));
        assert_eq!(patch_manifest_for_android(&patched, "new_lib"), patched);
    }
}
