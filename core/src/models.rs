//! The catalog of background-removal models callers can choose from, plus
//! downloading and caching whichever ones they've selected.
//!
//! This is the only module in this crate that ever makes a network request,
//! and it only does so lazily: the first time a given model is actually
//! needed. Every call after that reads the cached file straight from disk.
//!
//! Unlike the rest of this crate, nothing here is tied to any particular
//! host (Tauri app, HTTP server, CLI, ...): every function takes the
//! model-cache directory and a progress callback explicitly, so callers
//! decide where models live and how (or whether) to surface progress.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// The client used for the one-time model download.
///
/// On every platform except Android this is just `reqwest`'s defaults
/// (OS-native certificate verification). On Android it's built with a
/// bundled Mozilla root store instead - see the comment on the
/// `target_os = "android"` dependencies in Cargo.toml for why.
fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let builder = reqwest::Client::builder();

        #[cfg(target_os = "android")]
        let builder = {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let tls_config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .expect("rustls default protocol versions are always valid")
            .with_root_certificates(roots)
            .with_no_client_auth();
            builder.use_preconfigured_tls(tls_config)
        };

        builder.build().expect("failed to build the HTTP client")
    })
}

/// How a model's raw output tensor should be turned into an alpha mask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    /// A single-channel prediction: min-max normalize it directly into an
    /// alpha mask. Used by every matting-style model (U2-Net, Silueta,
    /// IS-Net, BiRefNet).
    Alpha,
    /// A multi-class segmentation (background / upper cloth / lower cloth /
    /// full-body cloth): take the argmax per pixel and treat anything that
    /// isn't the background class as foreground.
    ClothSegAnyForeground,
    /// BEN3 returns three sigmoid-activated alpha hypotheses plus ranking
    /// logits. Select the highest-ranked mask without min-max normalization.
    RankedAlpha,
}

/// Static description of one selectable background-removal model.
pub struct ModelSpec {
    /// Stable identifier used by callers (frontend, API request bodies,
    /// settings.json, ...).
    pub key: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    file_name: &'static str,
    url: &'static str,
    pub size_bytes: u64,
    sha256: &'static str,
    /// The model's expected square input resolution.
    pub input_size: u32,
    /// BEN2's reference ONNX runner scales RGB bytes by 1/255 directly;
    /// rembg-derived models instead divide by the image's own maximum byte.
    pub divide_by_image_max: bool,
    /// Whether the output alpha mask should be resized with bilinear filtering.
    pub use_bilinear_resize: bool,
    /// BEN3's reference preprocessing uses Lanczos4; Lanczos3 is the closest
    /// filter available in the shared image crate.
    pub use_lanczos_input: bool,
    /// Per-channel (R, G, B) normalization mean.
    pub mean: [f32; 3],
    /// Per-channel (R, G, B) normalization std-dev.
    pub std: [f32; 3],
    /// Whether the raw output needs a sigmoid applied before normalizing
    /// (BiRefNet outputs logits; the U2-Net/IS-Net family doesn't).
    pub apply_sigmoid: bool,
    pub output_mode: OutputMode,
}

/// BEN2 Base and BEN3 are downloaded from their official PramaLLC Hugging
/// Face repositories (both model cards declare MIT).
/// Input size, scaling and resize behavior are recorded per model so the
/// inference path can match each model's reference implementation.
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        key: "ben2-base",
        display_name: "BEN2 Base",
        description: "High-quality general foreground matting; optional 223 MB download",
        file_name: "BEN2_Base.onnx",
        url: "https://huggingface.co/PramaLLC/BEN2/resolve/main/BEN2_Base.onnx",
        size_bytes: 222_932_053,
        sha256: "22cea62108ff53b7ccc20f7a008bf30494228d84b1687f29ecbe76936a998101",
        input_size: 1024,
        divide_by_image_max: false,
        use_bilinear_resize: true,
        use_lanczos_input: false,
        mean: [0.0, 0.0, 0.0],
        std: [1.0, 1.0, 1.0],
        apply_sigmoid: false,
        output_mode: OutputMode::Alpha,
    },
    ModelSpec {
        key: "ben3",
        display_name: "BEN3",
        description: "Multi-hypothesis DINOv3 foreground model; optional ~432 MB download",
        file_name: "ben3.onnx",
        url: "https://huggingface.co/PramaLLC/BEN3/resolve/main/ben3.onnx",
        // Hugging Face reports the model as 432 MB; use this lower-bound
        // threshold because its UI rounds the exact Xet object byte count.
        size_bytes: 432_000_000,
        sha256: "a8aee342cb7742e95cf1a3251201608e0978701c6ddc39598ca1b6fce7ccd4f3",
        input_size: 1024,
        // The ONNX graph itself performs ImageNet normalization and sigmoid.
        // Its input is RGB float32 in [0, 1], and outputs are ranked masks.
        divide_by_image_max: false,
        use_bilinear_resize: true,
        use_lanczos_input: true,
        mean: [0.0, 0.0, 0.0],
        std: [1.0, 1.0, 1.0],
        apply_sigmoid: false,
        output_mode: OutputMode::RankedAlpha,
    },
];

pub const DEFAULT_MODEL_KEY: &str = "ben2-base";

pub fn find_model(key: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.key == key)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub key: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub size_bytes: u64,
    pub downloaded: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub key: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

pub fn model_file_path(models_dir: &Path, spec: &ModelSpec) -> PathBuf {
    models_dir.join(spec.file_name)
}

fn verification_marker_path(model_path: &Path) -> PathBuf {
    let mut name = model_path.as_os_str().to_os_string();
    name.push(".verified");
    PathBuf::from(name)
}

/// Validate cached model contents by checksum, not a rounded file-size
/// estimate. A marker makes later model-list refreshes constant-time.
pub fn is_downloaded(models_dir: &Path, spec: &ModelSpec) -> bool {
    let path = model_file_path(models_dir, spec);
    let Ok(metadata) = path.metadata() else { return false; };
    if !metadata.is_file() || metadata.len() == 0 { return false; }

    let marker = verification_marker_path(&path);
    if std::fs::read_to_string(&marker)
        .map(|value| value.trim() == spec.sha256)
        .unwrap_or(false)
    {
        return true;
    }

    // One-time migration: older builds didn't create verification markers.
    let Ok(mut file) = std::fs::File::open(&path) else { return false; };
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hasher.update(&buffer[..count]),
            Err(_) => return false,
        }
    }
    if hex::encode(hasher.finalize()) != spec.sha256 { return false; }
    let _ = std::fs::write(marker, spec.sha256);
    true
}

pub fn list_models(models_dir: &Path) -> Vec<ModelInfo> {
    MODELS
        .iter()
        .map(|spec| ModelInfo {
            key: spec.key,
            display_name: spec.display_name,
            description: spec.description,
            size_bytes: spec.size_bytes,
            downloaded: is_downloaded(models_dir, spec),
        })
        .collect()
}

/// Ensures the given model is present in `models_dir`, downloading and
/// checksum-verifying it if it isn't. Calls `on_progress` as the download
/// proceeds (throttled to roughly 10/sec, plus once on completion) so
/// callers can surface it however fits their host (a Tauri event, a log
/// line, nothing at all).
///
/// Safe to call every time inference is needed: if the model is already
/// cached, this does nothing but a metadata check and returns immediately.
pub async fn ensure_model(
    models_dir: &Path,
    spec: &ModelSpec,
    mut on_progress: impl FnMut(ModelDownloadProgress),
) -> Result<PathBuf, String> {
    let final_path = model_file_path(models_dir, spec);
    if is_downloaded(models_dir, spec) {
        return Ok(final_path);
    }

    tokio::fs::create_dir_all(models_dir)
        .await
        .map_err(|e| format!("could not create the models directory: {e}"))?;

    let tmp_path = models_dir.join(format!("{}.part", spec.file_name));

    // Large model downloads can finish at the transport layer with a truncated
    // body on mobile networks. Retry the complete transfer and only publish the
    // file after its official SHA-256 matches. A .part file is never treated as
    // a completed model.
    const MAX_ATTEMPTS: u8 = 3;
    let mut verified = false;
    let mut last_failure = String::new();

    for attempt in 1..=MAX_ATTEMPTS {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        on_progress(ModelDownloadProgress {
            key: spec.key.to_string(),
            downloaded_bytes: 0,
            total_bytes: spec.size_bytes,
        });

        let attempt_result: Result<(String, u64, u64), String> = async {
            let response = http_client()
                .get(spec.url)
                .send()
                .await
                .map_err(|e| format!("model download request failed: {e}"))?;
            if !response.status().is_success() {
                return Err(format!(
                    "model download failed: server returned HTTP {}",
                    response.status()
                ));
            }
            let total_bytes = response.content_length().unwrap_or(spec.size_bytes);
            let mut file = tokio::fs::File::create(&tmp_path)
                .await
                .map_err(|e| format!("could not create the model file: {e}"))?;

            let mut hasher = Sha256::new();
            let mut downloaded_bytes: u64 = 0;
            let mut stream = response.bytes_stream();
            let mut last_emit = std::time::Instant::now();

            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| format!("model download stream failed: {e}"))?;
                hasher.update(&chunk);
                file.write_all(&chunk)
                    .await
                    .map_err(|e| format!("could not write the model file: {e}"))?;
                downloaded_bytes += chunk.len() as u64;

                if last_emit.elapsed().as_millis() >= 100 {
                    last_emit = std::time::Instant::now();
                    on_progress(ModelDownloadProgress {
                        key: spec.key.to_string(),
                        downloaded_bytes,
                        total_bytes,
                    });
                }
            }

            file.flush()
                .await
                .map_err(|e| format!("could not flush the model file: {e}"))?;
            file.sync_all()
                .await
                .map_err(|e| format!("could not sync the model file: {e}"))?;
            drop(file);

            Ok((hex::encode(hasher.finalize()), downloaded_bytes, total_bytes))
        }
        .await;

        match attempt_result {
            Ok((digest, downloaded_bytes, total_bytes)) if digest == spec.sha256 => {
                on_progress(ModelDownloadProgress {
                    key: spec.key.to_string(),
                    downloaded_bytes,
                    total_bytes,
                });
                verified = true;
                break;
            }
            Ok((digest, downloaded_bytes, total_bytes)) => {
                last_failure = format!(
                    "checksum verification failed after receiving {downloaded_bytes} bytes                      (expected {}, got {digest})",
                    spec.sha256
                );
            }
            Err(error) => last_failure = error,
        }

        let _ = tokio::fs::remove_file(&tmp_path).await;
        if attempt < MAX_ATTEMPTS {
            tokio::time::sleep(std::time::Duration::from_secs(attempt as u64)).await;
        }
    }

    if !verified {
        return Err(format!(
            "model download failed after {MAX_ATTEMPTS} attempts: {last_failure}"
        ));
    }

    tokio::fs::rename(&tmp_path, &final_path)
        .await
        .map_err(|e| format!("could not finalize the model file: {e}"))?;

    tokio::fs::write(verification_marker_path(&final_path), spec.sha256)
        .await
        .map_err(|e| format!("model downloaded but verification marker could not be saved: {e}"))?;

    Ok(final_path)
}

/// Deletes a cached model file, if present, freeing its disk space.
pub async fn clear_model(models_dir: &Path, spec: &ModelSpec) -> Result<(), String> {
    let path = model_file_path(models_dir, spec);
    if path.exists() {
        tokio::fs::remove_file(&path)
            .await
            .map_err(|e| format!("could not remove cached model: {e}"))?;
    }
    let marker = verification_marker_path(&path);
    if marker.exists() {
        tokio::fs::remove_file(marker)
            .await
            .map_err(|e| format!("could not remove model verification marker: {e}"))?;
    }
    Ok(())
}
