use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

#[path = "build/i18n.rs"]
mod i18n;

const FONT_FILE_NAME: &str = "NotoSansCJKsc-Regular.otf";
const FONT_OVERRIDE_ENV: &str = "MACINDECODE_UI_FONT_PATH";
const FONT_CACHE_ENV: &str = "MACINDECODE_UI_FONT_CACHE_DIR";
const PIXEL_ZIP: &str = "fusion-pixel-font-12px-proportional-ttf-v2026.11.10.zip";
const PIXEL_SHA: &str = "aa6b4da3f80d95af45f41d74b37db0fa3a832d7f428adeb7234b4758d50bbae9";
const PIXEL_ENV: &str = "MACINDECODE_PIXEL_FONT_ARCHIVE";
const FONT_SHA256: &str = "2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b";
const FONT_URL: &str = "https://raw.githubusercontent.com/notofonts/noto-cjk/165c01b46ea533872e002e0785ff17e44f6d97d8c/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={FONT_OVERRIDE_ENV}");
    println!("cargo:rerun-if-env-changed={FONT_CACHE_ENV}");
    println!("cargo:rerun-if-env-changed={PIXEL_ENV}");

    println!("cargo::rustc-check-cfg=cfg(video_export)");
    if env::var_os("CARGO_FEATURE_VIDEO_EXPORT").is_some()
        && matches!(
            env::var("TARGET").as_deref(),
            Ok("aarch64-apple-darwin" | "x86_64-pc-windows-msvc")
        )
    {
        println!("cargo::rustc-cfg=video_export");
    }
    declare_spatial_output();
    embed_windows_icon();
    embed_licenses();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    if let Err(error) = i18n::generate(&root, &out) {
        panic!("the interface translations under i18n/ are inconsistent:\n{error}");
    }

    if let Err(error) = prepare_ui_font() {
        panic!("failed to prepare the UI font: {error}");
    }
    prepare_pixel_fonts().expect("prepare Fusion Pixel");
}

fn prepare_pixel_fonts() -> Result<(), String> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let variants = [
        (
            "zh_hans",
            "7e93fedda2c55bb37badb2262aaf43b08e3cb5976a0e3de2d90986ce59fe902e",
        ),
        (
            "ja",
            "360cdd712e863f19e7df50dfd7e17ebf3f99626d31739824852501adcca5d30b",
        ),
    ];
    let dest = |name: &str| out.join(format!("fusion-{name}.ttf"));
    let source = env::var_os(PIXEL_ENV);
    if source.is_none()
        && variants
            .iter()
            .all(|(name, sha)| verified(&dest(name), sha).is_ok())
    {
        return Ok(());
    }
    let cache = env::var_os(FONT_CACHE_ENV).map_or_else(|| out.clone(), PathBuf::from);
    if !cache.is_absolute() {
        return Err(format!("{FONT_CACHE_ENV} must be absolute"));
    }
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(cache.join(".font.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let bytes = if let Some(path) = source {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        verified(&path, PIXEL_SHA)?
    } else {
        let url = format!(
            "https://github.com/TakWolf/fusion-pixel-font/releases/download/2026.11.10/{PIXEL_ZIP}"
        );
        download(&cache.join(PIXEL_ZIP), &url, PIXEL_SHA, PIXEL_ENV)?
    };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for (name, sha) in variants {
        let entry = format!("fusion-pixel-12px-proportional-{name}.ttf");
        let mut stream = zip.by_name(&entry).map_err(|e| e.to_string())?;
        let mut file = fs::File::create(dest(name)).map_err(|e| e.to_string())?;
        std::io::copy(&mut stream, &mut file).map_err(|e| e.to_string())?;
        verified(&dest(name), sha)?;
    }
    Ok(())
}

fn embed_licenses() {
    println!("cargo:rerun-if-env-changed=MACINDECODE_LICENSES_JSON");
    let destination = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("licenses.json");
    if let Some(source) = env::var_os("MACINDECODE_LICENSES_JSON").map(PathBuf::from) {
        println!("cargo:rerun-if-changed={}", source.display());
        fs::copy(source, destination).expect("Cannot embed third-party notices");
        println!("cargo:rustc-env=MACINDECODE_HAS_LICENSES=true");
    } else {
        fs::write(destination, r#"{"licenses":[]}"#).unwrap();
        println!("cargo:rustc-env=MACINDECODE_HAS_LICENSES=false");
    }
}

fn embed_windows_icon() {
    println!("cargo:rerun-if-changed=assets/icons/windows.rc");
    println!("cargo:rerun-if-changed=assets/icons/app-windows.ico");
    println!("cargo:rerun-if-changed=assets/icons/app.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for(
            "assets/icons/windows.rc",
            ["macindecode-spatial-player"],
            embed_resource::ParamsIncludeDirs(["assets/icons"]),
        )
        .manifest_required()
        .expect("failed to embed the Windows application icon");
    }
}

/// Derive the decode/native gates in one place. `windows_spatial_output`
/// enables the existing COM/object path; `macinrender_output` enables the
/// optional C ABI on macOS/Windows; `spatial_output` is their union. Shared
/// Scene arithmetic and preview remain gated only by `decode`.
fn declare_spatial_output() {
    println!("cargo::rustc-check-cfg=cfg(spatial_output)");
    println!("cargo::rustc-check-cfg=cfg(posebridge_input)");
    println!("cargo::rustc-check-cfg=cfg(windows_spatial_output)");
    println!("cargo::rustc-check-cfg=cfg(macinrender_output)");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let macos = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let decode = env::var_os("CARGO_FEATURE_DECODE").is_some();
    if (windows || macos) && env::var_os("CARGO_FEATURE_POSEBRIDGE").is_some() {
        println!("cargo::rustc-cfg=posebridge_input");
    }
    let macinrender =
        decode && (windows || macos) && env::var_os("CARGO_FEATURE_MACINRENDER").is_some();
    if windows && decode {
        println!("cargo::rustc-cfg=windows_spatial_output");
    }
    if macinrender {
        println!("cargo::rustc-cfg=macinrender_output");
        // The room tests play ADM Core's synthetic room fixture.
        if let Some(source) = env::var_os("DEP_MACINRENDER_SOURCE_DIR") {
            println!(
                "cargo::rustc-env=MACINRENDER_CORE_SOURCE={}",
                PathBuf::from(source).display()
            );
        }
    }
    if (windows && decode) || macinrender {
        println!("cargo::rustc-cfg=spatial_output");
    }
}

fn prepare_ui_font() -> Result<(), String> {
    let out_dir = env::var_os("OUT_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| "Cargo did not provide OUT_DIR".to_owned())?;
    let destination = out_dir.join(FONT_FILE_NAME);

    if let Some(source) = env::var_os(FONT_OVERRIDE_ENV).map(PathBuf::from) {
        println!("cargo:rerun-if-changed={}", source.display());
        let bytes = read_verified_font(&source)?;
        fs::write(&destination, bytes).map_err(|error| {
            format!(
                "could not copy {} to {}: {error}",
                source.display(),
                destination.display()
            )
        })?;
        return Ok(());
    }

    if destination.is_file() && read_verified_font(&destination).is_ok() {
        return Ok(());
    }

    if let Some(cache) = env::var_os(FONT_CACHE_ENV).map(PathBuf::from) {
        if !cache.is_absolute() {
            return Err(format!("{FONT_CACHE_ENV} must be absolute"));
        }
        fs::create_dir_all(&cache)
            .map_err(|error| format!("could not create {}: {error}", cache.display()))?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(cache.join(".font.lock"))
            .map_err(|error| format!("could not open the font cache lock: {error}"))?;
        lock.lock()
            .map_err(|error| format!("could not lock the font cache: {error}"))?;
        let bytes = ensure_ui_font(&cache.join(FONT_FILE_NAME))?;
        fs::write(&destination, bytes)
            .map_err(|error| format!("could not write {}: {error}", destination.display()))?;
    } else {
        ensure_ui_font(&destination)?;
    }
    Ok(())
}

fn ensure_ui_font(destination: &Path) -> Result<Vec<u8>, String> {
    download(destination, FONT_URL, FONT_SHA256, FONT_OVERRIDE_ENV)
}

fn download(
    destination: &Path,
    url: &str,
    sha: &str,
    override_env: &str,
) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = verified(destination, sha) {
        return Ok(bytes);
    }
    let partial = destination.with_extension("otf.part");
    if partial.exists() {
        fs::remove_file(&partial)
            .map_err(|error| format!("could not remove stale {}: {error}", partial.display()))?;
    }
    println!("cargo:warning=Downloading checksum-pinned font {url}");
    let status = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--compressed",
            "--connect-timeout",
            "20",
            "--max-time",
            "300",
            "--retry",
            "2",
            "--retry-all-errors",
        ])
        .arg("--output")
        .arg(&partial)
        .arg(url)
        .status()
        .map_err(|error| {
            format!("could not start curl ({error}); install curl or set {override_env}")
        })?;
    if !status.success() {
        return Err(format!(
            "curl could not download {url}; set {override_env} for an offline build"
        ));
    }

    let bytes = verified(&partial, sha)?;
    if destination.exists() {
        fs::remove_file(destination).map_err(|error| {
            format!(
                "could not replace invalid {}: {error}",
                destination.display()
            )
        })?;
    }
    fs::rename(&partial, destination).map_err(|error| {
        format!(
            "could not move {} to {}: {error}",
            partial.display(),
            destination.display()
        )
    })?;
    Ok(bytes)
}

fn read_verified_font(path: &Path) -> Result<Vec<u8>, String> {
    verified(path, FONT_SHA256)
}
fn verified(path: &Path, sha: &str) -> Result<Vec<u8>, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let digest = Sha256::digest(&bytes);
    let mut actual = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(&mut actual, "{byte:02x}")
            .map_err(|error| format!("could not format the font checksum: {error}"))?;
    }
    if actual != sha {
        return Err(format!(
            "{} has SHA-256 {actual}, expected {sha}",
            path.display()
        ));
    }
    Ok(bytes)
}
