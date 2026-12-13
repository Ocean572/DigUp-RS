//! The EmbeddingGemma 2 files the engine runs (`ModelFiles.swift` + `LlamaModels.swift`): the
//! ggml-org Q8_0 conversion at one pinned revision, pinned by size and sha256 — never the F16
//! files, because the model's activations overflow float16.
//!
//! The pins are the contract: the app's download, the CI download and the corpus manifests all
//! hash-match these, so a Rust port that checks the same hashes loads the same weights.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// One pinned file: its name, its exact size, its sha256 in lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    pub name: &'static str,
    pub bytes: i64,
    pub sha256: &'static str,
}

/// `ModelFiles`: the two files, the repo and the revision they are read from.
pub struct ModelFiles;

impl ModelFiles {
    pub const REPOSITORY: &'static str = "ggml-org/embeddinggemma-2-GGUF";
    pub const REVISION: &'static str = "bfcd298762cc34d0357ece5ebdd31791a3a374d8";

    /// The text model (310 MB): all that queries need.
    pub const TEXT: ModelFile = ModelFile {
        name: "embeddinggemma-2-Q8_0.gguf",
        bytes: 309_855_456,
        sha256: "2188ac1deca4b77dffefd603c2776a9d76d9d74ec01841392982ebb840b09135",
    };
    /// The image and audio encoders (555 MB).
    pub const MEDIA: ModelFile = ModelFile {
        name: "mmproj-embeddinggemma-2-Q8_0.gguf",
        bytes: 554_821_024,
        sha256: "c4a8a52691ecef40618438928bdf9e68379b854e24166f292592353db0aab64f",
    };
    /// In download order.
    pub const ALL: [ModelFile; 2] = [Self::TEXT, Self::MEDIA];

    /// Hugging Face's address for this file at the pinned revision — the `resolve`
    /// route, as `ModelFiles.swift:23` spells it
    /// (`https://huggingface.co/<repo>/resolve/<rev>/<name>`). Measured on this box
    /// 2026-11-13: `/<repo>/<rev>/<file>` answers **404** (52,885 bytes of text/html —
    /// the web UI's "not found" page), `/<repo>/resolve/<rev>/<file>` answers **200**,
    /// `application/octet-stream`, content-length 309,855,456 — the file. Without
    /// `resolve`, `download-model` downloads an HTML page into the models folder,
    /// the sha256 gate rejects it, and the helper dies on the model it never fetched.
    pub fn url(file: &ModelFile) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            Self::REPOSITORY,
            Self::REVISION,
            file.name
        )
    }

    /// Where the app keeps them (`ModelFiles.installed` = `AppPaths.applicationSupport/Models`).
    /// `None` without a home (neither HOME nor USERPROFILE set) and no env override —
    /// the review's §2.1: the old silent `.` fallback is gone.
    pub fn installed() -> Option<PathBuf> {
        application_support().map(|dir| dir.join("Models"))
    }

    /// The pinned revision's folder in the Hugging Face cache (`hf download` puts files there):
    /// `$HF_HUB_CACHE`, `$HF_HOME/hub`, or `~/.cache/huggingface/hub` — `None` when the
    /// cache env is unset and no home exists to fall back to.
    pub fn hugging_face_snapshot() -> Option<PathBuf> {
        let hub = env_dir("HF_HUB_CACHE")
            .or_else(|| env_dir("HF_HOME").map(|home| home.join("hub")))
            .or_else(|| home().map(|home| home.join(".cache/huggingface/hub")))?;
        let repo = Self::REPOSITORY.replace('/', "--");
        Some(
            hub.join(format!("models--{repo}"))
                .join("snapshots")
                .join(Self::REVISION),
        )
    }

    /// `file` in the Hugging Face cache when it is there at the right size (its checksum is for
    /// the caller to check, exactly as the engine leaves it).
    pub fn cached_copy(file: &ModelFile) -> Option<PathBuf> {
        let path = Self::hugging_face_snapshot()?
            .join(file.name)
            .canonicalize()
            .ok()?;
        let size = std::fs::metadata(&path).ok()?.len() as i64;
        (size == file.bytes).then_some(path)
    }

    /// The files that aren't in `folder` yet. Only verified files get their final name, so being
    /// there is enough.
    pub fn missing(folder: &Path) -> Vec<&'static ModelFile> {
        Self::ALL
            .iter()
            .filter(|file| !folder.join(file.name).exists())
            .collect()
    }

    /// The SHA-256 of a file as lowercase hex, read in 8 MB pieces (a 555 MB file takes about
    /// half a second).
    pub fn sha256(path: &Path) -> crate::Result<String> {
        let file = std::fs::File::open(path).map_err(|e| crate::Error::io(path, e))?;
        let mut reader = std::io::BufReader::with_capacity(8 << 20, file);
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 8 << 20];
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|e| crate::Error::io(path, e))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hex::encode(hasher.finalize()))
    }

    /// `ModelFiles.totalBytes`.
    pub fn total_bytes() -> i64 {
        Self::ALL.iter().map(|file| file.bytes).sum()
    }
}

/// One user-supplied face weight (FACES.md Phase 0 #1): the pin carries its own
/// URL because the packs live in three different Hugging Face repositories, and
/// the **sha256 is the pin** — `resolve/main/` is a moving branch, so a fetch
/// that arrives with a different hash is refused (the download loop's
/// "arrived damaged, three times"), never accepted under a renamed name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceModelFile {
    pub name: &'static str,
    pub bytes: i64,
    pub sha256: &'static str,
    pub url: &'static str,
}

/// `FaceModelFiles`: the user-supplied tier packs (FACES.md §3 Model Tiers).
/// **None of these ships in a payload tile** — they enter a machine only
/// through the consent gate's user-initiated `download-model --faces`, and the
/// hashes below are the ones measured on this box 2026-11-21 (the reference
/// harness's `SHA256SUMS`) against the same URLs the reference harness used.
pub struct FaceModelFiles;

impl FaceModelFiles {
    /// The SCRFD-10G detector (WIDER FACE lineage, non-commercial research
    /// terms) — the parity tier with Immich's detection.
    pub const DET: FaceModelFile = FaceModelFile {
        name: "scrfd_10g_bnkps.onnx",
        bytes: 16_923_827,
        sha256: "5838f7fe053675b1c7a08b633df49e7af5495cee0493c7dcf6697200b85b5b91",
        url: "https://huggingface.co/fal/AuraFace-v1/resolve/main/scrfd_10g_bnkps.onnx",
    };
    /// The balanced embedder (buffalo_s recognition, ArcFace w600k).
    pub const W600K_MBF: FaceModelFile = FaceModelFile {
        name: "w600k_mbf.onnx",
        bytes: 13_616_099,
        sha256: "9cc6e4a75f0e2bf0b1aed94578f144d15175f357bdc05e815e5c4a02b319eb4f",
        url: "https://huggingface.co/immich-app/buffalo_s/resolve/main/recognition/model.onnx",
    };
    /// The parity embedder (buffalo_l recognition — Immich's default).
    pub const W600K_R50: FaceModelFile = FaceModelFile {
        name: "w600k_r50.onnx",
        bytes: 174_383_860,
        sha256: "4c06341c33c2ca1f86781dab0e829f88ad5b64be9fba56e56bc9ebdefc619e43",
        url: "https://huggingface.co/immich-app/buffalo_l/resolve/main/recognition/model.onnx",
    };
    /// AdaFace IR-18 (MIT repo weights, WebFace4M lineage).
    pub const ADAFACE_IR18: FaceModelFile = FaceModelFile {
        name: "adaface_ir_18.onnx",
        bytes: 96_105_345,
        sha256: "6b6a35772fb636cdd4fa86520c1a259d0c41472a76f70f802b351837a00d9870",
        url: "https://huggingface.co/yakhyo/uniface-weights/resolve/main/adaface_ir_18.onnx",
    };
    /// AdaFace IR-50 (MIT repo weights, WebFace600K lineage).
    pub const ADAFACE_IR50: FaceModelFile = FaceModelFile {
        name: "adaface_ir_50.onnx",
        bytes: 174_396_180,
        sha256: "9c0ae385d7362323c92d218de598d32e52a9130b78faac6a8a924091aca62c0b",
        url: "https://huggingface.co/yakhyo/uniface-weights/resolve/main/adaface_ir_50.onnx",
    };
    /// AdaFace IR-101 — the accuracy tier (FACES.md §3: beats Immich's
    /// `w600k_r50` on cross-pose/low-quality; WebFace12M lineage).
    pub const ADAFACE_IR101: FaceModelFile = FaceModelFile {
        name: "adaface_ir_101.onnx",
        bytes: 260_704_652,
        sha256: "f2eb07d03de0af560a82e1214df799fec5e09375d43521e2868f9dc387e5a43e",
        url: "https://huggingface.co/yakhyo/uniface-weights/resolve/main/adaface_ir_101.onnx",
    };
    /// In download order: the detector first (a scan needs it before any embed).
    pub const ALL: [FaceModelFile; 6] = [
        Self::DET,
        Self::W600K_MBF,
        Self::W600K_R50,
        Self::ADAFACE_IR18,
        Self::ADAFACE_IR50,
        Self::ADAFACE_IR101,
    ];

    /// The files that aren't in `folder` yet (the same law as `ModelFiles`:
    /// only a checksum-verified file ever gets its final name).
    pub fn missing(folder: &Path) -> Vec<&'static FaceModelFile> {
        Self::ALL
            .iter()
            .filter(|file| !folder.join(file.name).exists())
            .collect()
    }

    /// One pinned pack by the name the record and the UIs speak (`w600k_mbf.onnx`), None for any
    /// other string. The names are the pins, so an unknown name is a refusal, never a guess.
    pub fn by_name(name: &str) -> Option<&'static FaceModelFile> {
        Self::ALL.iter().find(|file| file.name == name)
    }

    /// What a tier download fetches: the detector **plus that embedder** — a scan needs the
    /// detector before any embed (`ALL`'s own order says so), and the store's law is ONE embedder
    /// per face store (FACES.md §3), so the six packs are never the price of turning People on.
    /// The detector is not a tier: naming it is a refusal. So is any name that is not a pin.
    pub fn set_for_tier(tier: &str) -> Result<Vec<&'static FaceModelFile>, String> {
        match Self::by_name(tier) {
            None => Err(format!(
                "no face model by that name: {tier} (the pins are {})",
                Self::ALL
                    .iter()
                    .map(|file| file.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            Some(file) if file.name == Self::DET.name => {
                Err("the detector is not a tier — name an embedder".to_string())
            }
            Some(file) => Ok(vec![&Self::DET, file]),
        }
    }

    /// The chosen set's files that aren't in `folder` yet.
    pub fn missing_in(
        folder: &Path,
        set: &[&'static FaceModelFile],
    ) -> Vec<&'static FaceModelFile> {
        set.iter()
            .filter(|file| !folder.join(file.name).exists())
            .copied()
            .collect()
    }

    /// The bytes a set costs — the denominator of the download's own progress (`all_total`).
    pub fn bytes_of(set: &[&'static FaceModelFile]) -> i64 {
        set.iter().map(|file| file.bytes).sum()
    }

    /// `FaceModelFiles.totalBytes`.
    pub fn total_bytes() -> i64 {
        Self::ALL.iter().map(|file| file.bytes).sum()
    }
}

/// One pinned OCR weight (F-A): the name it keeps in the models folder, its exact size, its
/// sha256, and the URL it is fetched from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrModelFile {
    pub name: &'static str,
    pub bytes: i64,
    pub sha256: &'static str,
    pub url: &'static str,
}

/// `OcrModelFiles`: the two ocrs weights (F-A). **They ship in no payload tile** — the code is
/// Apache-2.0 and the models train exclusively on HierText (CC-BY-SA 4.0), so the weights enter a
/// machine the way the face packs do: a user-initiated `download-model --ocr`, hash-gated. The
/// hashes are measured on this box 2026-11-28 (the download's own checksums); the URLs answer 200 with
/// these exact content-lengths (measured 2026-11-29), and the S3 bucket is the ocrs project's own
/// model host, not a mirror.
pub struct OcrModelFiles;

impl OcrModelFiles {
    /// The text-detector: classifies each pixel of the greyscale input as text/not-text, so the
    /// words get their boxes.
    pub const DET: OcrModelFile = OcrModelFile {
        name: "text-detection.onnx",
        bytes: 2_499_479,
        sha256: "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
        url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx",
    };
    /// The line recognizer: a CRNN over one greyscale text line, returning its characters.
    pub const REC: OcrModelFile = OcrModelFile {
        name: "text-recognition.onnx",
        bytes: 9_713_177,
        sha256: "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
        url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx",
    };
    /// In download order: the detector first (words are found before any is read).
    pub const ALL: [OcrModelFile; 2] = [Self::DET, Self::REC];

    /// The files that aren't in `folder` yet (the same law as `ModelFiles`: only a
    /// checksum-verified file ever gets its final name).
    pub fn missing(folder: &Path) -> Vec<&'static OcrModelFile> {
        Self::ALL
            .iter()
            .filter(|file| !folder.join(file.name).exists())
            .collect()
    }

    /// `OcrModelFiles.totalBytes`.
    pub fn total_bytes() -> i64 {
        Self::ALL.iter().map(|file| file.bytes).sum()
    }

    /// The first of the engine's model folders that can read text (both weights present). The
    /// folder list is `LlamaModels::folders()`'s law — `$DIGUP_MODELS` first, the app's Models
    /// folder after — so OCR rides the same home the embedder and the face packs ride, and the
    /// server publishes one variable for all three.
    pub fn locate() -> Option<PathBuf> {
        LlamaModels::folders().into_iter().find(|folder| {
            Self::ALL
                .iter()
                .all(|file| folder.join(file.name).is_file())
        })
    }
}

/// Where the EmbeddingGemma 2 files for llama.cpp are (`LlamaModels`, LlamaModels.swift).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamaModels {
    pub text: PathBuf,
    /// None while only the text part is there.
    pub media: Option<PathBuf>,
}

/// `DIGUP_MODELS`: the environment name that pins the model folder — the ONE home for the
/// string. The server publishes it on every helper spawn (`EngineConfig::env` in
/// `server/src/config.rs`), the shell sets it for its helpers, and `folders()` below is the
/// only reader.
pub const MODELS_ENV: &str = "DIGUP_MODELS";

impl LlamaModels {
    pub const REPOSITORY: &'static str = ModelFiles::REPOSITORY;
    pub const REVISION: &'static str = ModelFiles::REVISION;
    pub const TEXT_FILE: &'static str = ModelFiles::TEXT.name;
    pub const MEDIA_FILE: &'static str = ModelFiles::MEDIA.name;

    /// The folders to look in, first match wins. `$DIGUP_MODELS` is the app's choice and the only
    /// place it looks then: the developer's Hugging Face cache mustn't hide a missing download.
    /// Without it (the CLI): Application Support, then the Hugging Face cache.
    pub fn folders() -> Vec<PathBuf> {
        if let Some(chosen) = env_dir(MODELS_ENV) {
            return vec![chosen];
        }
        vec![ModelFiles::installed(), ModelFiles::hugging_face_snapshot()]
            .into_iter()
            .flatten()
            .collect()
    }

    /// The first folder with the text part. Missing files are an error, so an indexing run stops
    /// and its files stay pending.
    pub fn locate() -> crate::Result<Self> {
        let folders = Self::folders();
        for folder in &folders {
            let text = folder.join(Self::TEXT_FILE);
            if !text.is_file() {
                continue;
            }
            let media = folder.join(Self::MEDIA_FILE);
            return Ok(Self {
                text,
                media: media.is_file().then_some(media),
            });
        }
        Err(crate::Error::NotFound(format!(
            "no {} in {}; get it with: hf download {} {} {} --revision {}",
            Self::TEXT_FILE,
            folders
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            Self::REPOSITORY,
            Self::TEXT_FILE,
            Self::MEDIA_FILE,
            Self::REVISION,
        )))
    }

    /// Both files are there, so indexing can run (checked without loading anything).
    pub fn complete() -> bool {
        Self::locate()
            .ok()
            .and_then(|models| models.media)
            .is_some()
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The device's home — the core's ONE lookup (`digup_core::paths::home`: HOME →
/// USERPROFILE → None; slashes on Windows, the identity on unix). The review's
/// §2.1 unified the three divergent fallbacks here; `None` means "no home",
/// and each caller answers it in its own shape.
fn home() -> Option<PathBuf> {
    digup_core::paths::home()
}

/// `AppPaths.applicationSupport` (Portable.swift:44-63): macOS `~/Library/Application Support/DigUp`,
/// Windows `%LOCALAPPDATA%\DigUp`, Linux `$XDG_DATA_HOME/digup` or `~/.local/share/digup`.
fn application_support() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        home().map(|home| home.join("Library/Application Support/DigUp"))
    }
    #[cfg(windows)]
    {
        env_dir("LOCALAPPDATA")
            .map(|dir| dir.join("DigUp"))
            .or_else(|| home().map(|home| home.join("AppData/Local/DigUp")))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_dir("XDG_DATA_HOME")
            .map(|dir| dir.join("digup"))
            .or_else(|| home().map(|home| home.join(".local/share/digup")))
    }
}

#[cfg(test)]
mod tests {
    use super::ModelFiles;

    /// The download URL is a wire contract: `ModelFiles.swift:23` builds
    /// `https://huggingface.co/<repo>/resolve/<rev>/<name>`, and the SHA is a
    /// hex-only block (`[0-9a-f]{40}`, ModelFiles.swift) — the one spelling the
    /// Hugging Face CDN serves. Measured on this box 2026-11-13:
    ///
    ///   /<repo>/<rev>/embeddinggemma-2-Q8_0.gguf ......... 404, 52,885 B text/html
    ///   /<repo>/resolve/<rev>/embeddinggemma-2-Q8_0.gguf  200, application/
    ///                                                        octet-stream, 309,855,456 B
    ///
    /// Without `resolve` the verb downloads the web UI's not-found page into the
    /// models folder, the sha256 gate rejects it, and `download-model` dies on a
    /// model it never fetched. Pinned at the source, byte for byte, for both files.
    #[test]
    fn the_download_url_is_the_resolve_route() {
        for file in &ModelFiles::ALL {
            let url = ModelFiles::url(file);
            let expected = format!(
                "https://huggingface.co/{}/resolve/{}/{}",
                ModelFiles::REPOSITORY,
                ModelFiles::REVISION,
                file.name
            );
            assert_eq!(url, expected, "the download URL is Swift's URL: {url}");
            assert!(
                url.contains("/resolve/"),
                "the CDN serves files only on the resolve route: {url}"
            );
            // The revision is the pinned commit hash: hex, 40 characters, no ref name.
            let rev = ModelFiles::REVISION;
            assert_eq!(rev.len(), 40);
            assert!(rev.chars().all(|c| c.is_ascii_hexdigit()));
        }
        // Both models, exact — the strings the `download-model` verb puts on curl's argv
        // (crates/cli/src/main.rs: `ModelFiles::url(file)`).
        assert_eq!(
            ModelFiles::url(&ModelFiles::TEXT),
            "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/\
bfcd298762cc34d0357ece5ebdd31791a3a374d8/embeddinggemma-2-Q8_0.gguf"
        );
        assert_eq!(
            ModelFiles::url(&ModelFiles::MEDIA),
            "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/\
bfcd298762cc34d0357ece5ebdd31791a3a374d8/mmproj-embeddinggemma-2-Q8_0.gguf"
        );
    }
}

#[cfg(test)]
mod face_tier_set_tests {
    use super::{FaceModelFiles as Faces, ModelFiles};
    use std::path::Path;

    /// `by_name` is the pins, exactly: the six names answer, and anything else is a refusal,
    /// never a guess (the record, the tier picker and the download verb all speak these strings).
    #[test]
    fn the_pinned_names_answer_and_nothing_else_does() {
        for file in &Faces::ALL {
            assert_eq!(Faces::by_name(file.name).map(|f| f.name), Some(file.name));
        }
        assert_eq!(Faces::by_name("embeddinggemma-2-Q8_0.gguf"), None);
        assert_eq!(Faces::by_name(""), None);
        assert_eq!(
            Faces::by_name("W600K_MBF.onnx"),
            None,
            "names are case-exact"
        );
    }

    /// A tier download is the detector + that embedder, in that order: a scan needs the detector
    /// before any embed, and one face store rides ONE embedder (FACES.md §3). The six packs are
    /// never the price of turning People on.
    #[test]
    fn a_tier_is_the_detector_plus_that_one_embedder() {
        for file in &Faces::ALL {
            if file.name == Faces::DET.name {
                continue; // the detector alone is a refusal, asserted below
            }
            let set = Faces::set_for_tier(file.name).unwrap();
            assert_eq!(
                set.iter().map(|f| f.name).collect::<Vec<_>>(),
                vec![Faces::DET.name, file.name],
                "{file:?}'s set"
            );
            assert_eq!(
                Faces::bytes_of(&set),
                Faces::DET.bytes + file.bytes,
                "the set's bytes are the download's own total"
            );
        }
        assert!(
            Faces::set_for_tier(Faces::DET.name)
                .unwrap_err()
                .contains("not a tier"),
            "the detector is not a tier"
        );
        let refusal = Faces::set_for_tier("buffalo_l.onnx").unwrap_err();
        assert!(refusal.contains("no face model by that name"), "{refusal}");
        for name in Faces::ALL.iter().map(|f| f.name) {
            assert!(
                refusal.contains(name),
                "the refusal names the pins: {refusal}"
            );
        }
        // The old, unfiltered price: the whole set is the six packs.
        assert_eq!(
            Faces::bytes_of(&Faces::ALL.iter().collect::<Vec<_>>()),
            Faces::total_bytes()
        );
        assert!(
            Faces::bytes_of(&Faces::set_for_tier(Faces::W600K_MBF.name).unwrap())
                < Faces::total_bytes() / 4,
            "the smallest tier is a fraction of the six"
        );
    }

    /// `missing_in` is the set ∩ not-yet-installed: an already-fetched pack costs no bytes and no
    /// event, and a set that is fully installed downloads nothing.
    #[test]
    fn missing_in_is_the_set_minus_what_is_already_there() {
        let folder = Path::new("/nonexistent-digup-tier-test");
        let set = Faces::set_for_tier(Faces::W600K_R50.name).unwrap();
        assert_eq!(
            Faces::missing_in(folder, &set)
                .iter()
                .map(|f| f.name)
                .collect::<Vec<_>>(),
            vec![Faces::DET.name, Faces::W600K_R50.name]
        );
        let real = std::env::temp_dir();
        std::fs::create_dir_all(&real).unwrap();
        let held = real.join(format!("digup-tier-{}", ModelFiles::REVISION));
        std::fs::create_dir_all(&held).unwrap();
        for name in [Faces::DET.name, Faces::W600K_R50.name] {
            std::fs::write(held.join(name), b"x").unwrap();
        }
        assert!(
            Faces::missing_in(&held, &set).is_empty(),
            "both packs are in: nothing to fetch"
        );
        std::fs::remove_dir_all(&held).ok();
    }
}
