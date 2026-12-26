//! Pure-Rust `.safetensors` MiniMax H3 LoRA Surgeon, Inspector & Multi-LoRA Composer.
//!
//! Ported and adapted to pure `MIT OR Apache-2.0` Rust (zero Python, zero PyTorch, zero external
//! tensor crates) from `ComfyUI-MiniMaxH3-Experiment/sampling/{selective_lora,selective_lora_export}.py`
//! (`Copyright (c) 2026 kentskooking`, MIT License).
//!
//! MiniMax H3 adapts **208 canonical linear projections**:
//! - 50 main DiT blocks (`diffusion_model.blocks.0..=49`) × 4 projections = 200 targets
//! - 2 token-refiner blocks (`diffusion_model.token_refiner.blocks.0..=1`) × 4 projections = 8 targets
//! - Projections: `attn.qkv_proj`, `attn.out_proj`, `mlp.fc1`, `mlp.fc2`
//!
//! Exported and composed `.safetensors` checkpoints load natively in `vLLM-Omni 0.34+`
//! (`-F 'lora=[...]'` on both `FastVideo/FastH3-Omni-NVFP4-QAD` and `MiniMaxAI/MiniMax-H3`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::config::MinimaxOmniConfig;
use crate::error::{Error, Result};

/// Number of main 3D DiT transformer blocks in MiniMax H3 (`blocks.0..=49`).
pub const H3_MAIN_BLOCKS: usize = 50;
/// Number of upstream Qwen conditioning token-refiner blocks (`token_refiner.blocks.0..=1`).
pub const H3_REFINER_BLOCKS: usize = 2;
/// Canonical adapted linear projection suffixes inside every H3 transformer block.
pub const H3_LINEAR_SUFFIXES: [&str; 4] = ["attn.qkv_proj", "attn.out_proj", "mlp.fc1", "mlp.fc2"];
/// Total canonical linear LoRA target count (`50 * 4 + 2 * 4 = 208`).
pub const H3_CANONICAL_MODULE_COUNT: usize =
    (H3_MAIN_BLOCKS + H3_REFINER_BLOCKS) * H3_LINEAR_SUFFIXES.len();

/// Maximum `.safetensors` JSON header size accepted (`16 MiB` safety cap).
const MAX_SAFETENSORS_HEADER_BYTES: usize = 16 * 1024 * 1024;

/// Ordered `(up_suffix, down_suffix)` pairs (`lora_B` = `[out, r]`, `lora_A` = `[r, in]`).
const PAIR_SUFFIXES: [(&str, &str); 7] = [
    (".lora_B.weight", ".lora_A.weight"),
    (".lora_up.weight", ".lora_down.weight"),
    ("_lora.up.weight", "_lora.down.weight"),
    (".lora.up.weight", ".lora.down.weight"),
    (".lora_B", ".lora_A"),
    (
        ".lora_linear_layer.up.weight",
        ".lora_linear_layer.down.weight",
    ),
    (".lora_B.default.weight", ".lora_A.default.weight"),
];

/// Supported floating-point tensor dtypes in `.safetensors` LoRA checkpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SafetensorsDtype {
    #[serde(rename = "BF16", alias = "bf16", alias = "bfloat16")]
    BF16,
    #[serde(
        rename = "F16",
        alias = "f16",
        alias = "fp16",
        alias = "FP16",
        alias = "float16"
    )]
    F16,
    #[serde(
        rename = "F32",
        alias = "f32",
        alias = "fp32",
        alias = "FP32",
        alias = "float32"
    )]
    F32,
}

impl SafetensorsDtype {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim() {
            "BF16" | "bf16" | "bfloat16" => Ok(Self::BF16),
            "F16" | "f16" | "FP16" | "fp16" | "float16" => Ok(Self::F16),
            "F32" | "f32" | "FP32" | "fp32" | "float32" => Ok(Self::F32),
            other => Err(Error::invalid_mode(format!(
                "unsupported safetensors LoRA dtype '{other}' (expected BF16, F16, or F32)"
            ))),
        }
    }

    pub const fn as_safetensors_str(self) -> &'static str {
        match self {
            Self::BF16 => "BF16",
            Self::F16 => "F16",
            Self::F32 => "F32",
        }
    }

    pub const fn byte_width(self) -> usize {
        match self {
            Self::BF16 | Self::F16 => 2,
            Self::F32 => 4,
        }
    }

    /// Exact match to `torch.promote_types` across `(BF16, F16, F32)`:
    /// `BF16 ⊔ BF16 = BF16`, `F16 ⊔ F16 = F16`, **`BF16 ⊔ F16 = F32`**, `F32 ⊔ _ = F32`.
    pub const fn promote(self, other: Self) -> Self {
        match (self, other) {
            (Self::BF16, Self::BF16) => Self::BF16,
            (Self::F16, Self::F16) => Self::F16,
            _ => Self::F32,
        }
    }
}

/// Alpha convention summary across a LoRA checkpoint's modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3AlphaConvention {
    Absent,
    Present,
    Mixed,
}

impl H3AlphaConvention {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Present => "present",
            Self::Mixed => "mixed",
        }
    }

    fn from_counts(present: usize, absent: usize) -> Self {
        match (present, absent) {
            (0, _) => Self::Absent,
            (_, 0) => Self::Present,
            _ => Self::Mixed,
        }
    }
}

/// Curated MiniMax H3 functional block recipes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3LoraPreset {
    /// All present H3 modules (`default_multiplier = 1.0`).
    Full,
    /// Blocks `25..=49` MLP (`fc1`, `fc2`) only — sharpens late micro-texture (e.g. 2K refiner)
    /// without fighting early-block anatomy or mid-block motion.
    LateMlpRefiner,
    /// Main DiT blocks `0..=49` at `1.0`, `token_refiner.blocks.0..=1` zeroed (`0.0`).
    MainBlocksOnly,
    /// Blocks `34..=37` attention (`qkv_proj`, `out_proj`) — AnimateDiff V2 motion attention peak.
    MotionPeak34To37,
    /// Blocks `12..=32` all projections — mid-network style, lighting, and surface grain basin.
    MidStyle12To32,
    /// Attention projections (`attn.qkv_proj`, `attn.out_proj`) across all present blocks.
    AttnOnly,
    /// MLP projections (`mlp.fc1`, `mlp.fc2`) across all present blocks.
    MlpOnly,
}

impl H3LoraPreset {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "all" | "default" => Ok(Self::Full),
            "late_mlp_refiner" | "late-mlp-refiner" | "late_mlp" | "refiner_25_49" => {
                Ok(Self::LateMlpRefiner)
            }
            "main_blocks_only" | "main-blocks-only" | "no_refiner" => Ok(Self::MainBlocksOnly),
            "motion_peak_34_37" | "motion-peak-34-37" | "motion_peak" => Ok(Self::MotionPeak34To37),
            "mid_style_12_32" | "mid-style-12-32" | "mid_style" => Ok(Self::MidStyle12To32),
            "attn_only" | "attn-only" | "attention" => Ok(Self::AttnOnly),
            "mlp_only" | "mlp-only" | "mlp" => Ok(Self::MlpOnly),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 LoRA preset '{other}' (expected full, late_mlp_refiner, main_blocks_only, motion_peak_34_37, mid_style_12_32, attn_only, or mlp_only)"
            ))),
        }
    }

    /// Compile this preset into a canonical `version: 1` [`H3LoraRecipe`] filtered to `present_keys`.
    pub fn compile_for_present_keys(self, present_keys: &BTreeSet<String>) -> H3LoraRecipe {
        let mut overrides = BTreeMap::new();
        let default_multiplier = match self {
            Self::Full => 1.0,
            Self::MainBlocksOnly => {
                for key in present_keys {
                    if key.starts_with("diffusion_model.token_refiner.") {
                        overrides.insert(key.clone(), 0.0);
                    }
                }
                1.0
            }
            Self::LateMlpRefiner => {
                for block in 25..=49 {
                    for suffix in ["mlp.fc1", "mlp.fc2"] {
                        let k = format!("diffusion_model.blocks.{block}.{suffix}");
                        if present_keys.contains(&k) {
                            overrides.insert(k, 1.0);
                        }
                    }
                }
                0.0
            }
            Self::MotionPeak34To37 => {
                for block in 34..=37 {
                    for suffix in ["attn.qkv_proj", "attn.out_proj"] {
                        let k = format!("diffusion_model.blocks.{block}.{suffix}");
                        if present_keys.contains(&k) {
                            overrides.insert(k, 1.0);
                        }
                    }
                }
                0.0
            }
            Self::MidStyle12To32 => {
                for block in 12..=32 {
                    for suffix in H3_LINEAR_SUFFIXES {
                        let k = format!("diffusion_model.blocks.{block}.{suffix}");
                        if present_keys.contains(&k) {
                            overrides.insert(k, 1.0);
                        }
                    }
                }
                0.0
            }
            Self::AttnOnly => {
                for key in present_keys {
                    if key.ends_with(".attn.qkv_proj") || key.ends_with(".attn.out_proj") {
                        overrides.insert(key.clone(), 1.0);
                    }
                }
                0.0
            }
            Self::MlpOnly => {
                for key in present_keys {
                    if key.ends_with(".mlp.fc1") || key.ends_with(".mlp.fc2") {
                        overrides.insert(key.clone(), 1.0);
                    }
                }
                0.0
            }
        };
        H3LoraRecipe {
            version: 1,
            default_multiplier,
            overrides,
        }
    }
}

/// Canonical `version: 1` per-module LoRA recipe contract (`selective_lora.py`-compatible).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct H3LoraRecipe {
    pub version: u32,
    #[serde(default = "default_one_f64")]
    pub default_multiplier: f64,
    #[serde(default)]
    pub overrides: BTreeMap<String, f64>,
}

fn default_one_f64() -> f64 {
    1.0
}

impl Default for H3LoraRecipe {
    fn default() -> Self {
        Self {
            version: 1,
            default_multiplier: 1.0,
            overrides: BTreeMap::new(),
        }
    }
}

impl H3LoraRecipe {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(Error::invalid_mode(format!(
                "unsupported H3 LoRA recipe version {} (expected exact integer 1)",
                self.version
            )));
        }
        if !self.default_multiplier.is_finite() {
            return Err(Error::invalid_mode(
                "H3 LoRA recipe default_multiplier must be a finite number",
            ));
        }
        let valid_targets: BTreeSet<String> = canonical_h3_keys().into_iter().collect();
        for (k, &v) in &self.overrides {
            if !v.is_finite() {
                return Err(Error::invalid_mode(format!(
                    "H3 LoRA recipe override for '{k}' must be a finite number"
                )));
            }
            if !valid_targets.contains(k) {
                return Err(Error::invalid_mode(format!(
                    "unknown canonical H3 LoRA override key '{k}' (must be one of the 208 diffusion_model.blocks.* / token_refiner.blocks.* targets without .weight)"
                )));
            }
        }
        Ok(())
    }

    pub fn to_compact_json(&self) -> Result<String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|e| Error::other(format!("serialize recipe_json: {e}")))
    }

    /// Resolve per-module effective strengths `normalize_zero(global_strength * mult)` across `present_keys`.
    pub fn resolve_effective(
        &self,
        global_strength: f64,
        present_keys: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, f64>> {
        self.validate()?;
        if !global_strength.is_finite() {
            return Err(Error::invalid_mode(
                "H3 LoRA global strength must be a finite number",
            ));
        }
        for k in self.overrides.keys() {
            if !present_keys.contains(k) {
                return Err(Error::invalid_mode(format!(
                    "recipe override key '{k}' is not present in the loaded LoRA checkpoint"
                )));
            }
        }
        let mut out = BTreeMap::new();
        for k in present_keys {
            let mult = self
                .overrides
                .get(k)
                .copied()
                .unwrap_or(self.default_multiplier);
            out.insert(k.clone(), normalize_zero(global_strength * mult));
        }
        Ok(out)
    }
}

/// Structured block-range and projection multiplier builder that compiles to [`H3LoraRecipe`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3BlockSelection {
    /// Optional block range string like `"25-49"` or `"0-11,34-37"`. `None` selects all `0..=49`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks_spec: Option<String>,
    /// Whether `token_refiner.blocks.0..=1` receive the projection multipliers (else `base`).
    #[serde(default)]
    pub include_token_refiner: bool,
    /// Multiplier for unselected blocks (default `0.0`).
    #[serde(default)]
    pub base: f64,
    /// Multiplier for `attn.qkv_proj` on selected blocks (default `1.0`).
    #[serde(default = "default_one_f64")]
    pub qkv: f64,
    /// Multiplier for `attn.out_proj` on selected blocks (default `1.0`).
    #[serde(default = "default_one_f64")]
    pub out: f64,
    /// Multiplier for `mlp.fc1` on selected blocks (default `1.0`).
    #[serde(default = "default_one_f64")]
    pub fc1: f64,
    /// Multiplier for `mlp.fc2` on selected blocks (default `1.0`).
    #[serde(default = "default_one_f64")]
    pub fc2: f64,
}

impl Default for H3BlockSelection {
    fn default() -> Self {
        Self {
            blocks_spec: None,
            include_token_refiner: true,
            base: 0.0,
            qkv: 1.0,
            out: 1.0,
            fc1: 1.0,
            fc2: 1.0,
        }
    }
}

impl H3BlockSelection {
    pub fn compile_for_present_keys(
        &self,
        present_keys: &BTreeSet<String>,
    ) -> Result<H3LoraRecipe> {
        for (label, v) in [
            ("base", self.base),
            ("qkv", self.qkv),
            ("out", self.out),
            ("fc1", self.fc1),
            ("fc2", self.fc2),
        ] {
            if !v.is_finite() {
                return Err(Error::invalid_mode(format!(
                    "H3BlockSelection.{label} must be finite"
                )));
            }
        }
        let selected_blocks: BTreeSet<usize> = match self
            .blocks_spec
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(spec) => parse_block_range_spec(spec, H3_MAIN_BLOCKS - 1)?,
            None => (0..H3_MAIN_BLOCKS).collect(),
        };

        let base = normalize_zero(self.base);
        let mut overrides = BTreeMap::new();
        let proj_mult = |suffix: &str| -> f64 {
            normalize_zero(match suffix {
                "attn.qkv_proj" => self.qkv,
                "attn.out_proj" => self.out,
                "mlp.fc1" => self.fc1,
                "mlp.fc2" => self.fc2,
                _ => self.base,
            })
        };

        for block in 0..H3_MAIN_BLOCKS {
            let active = selected_blocks.contains(&block);
            for suffix in H3_LINEAR_SUFFIXES {
                let key = format!("diffusion_model.blocks.{block}.{suffix}");
                if !present_keys.contains(&key) {
                    continue;
                }
                let val = if active { proj_mult(suffix) } else { base };
                if (val - base).abs() > f64::EPSILON {
                    overrides.insert(key, val);
                }
            }
        }
        for r_block in 0..H3_REFINER_BLOCKS {
            for suffix in H3_LINEAR_SUFFIXES {
                let key = format!("diffusion_model.token_refiner.blocks.{r_block}.{suffix}");
                if !present_keys.contains(&key) {
                    continue;
                }
                let val = if self.include_token_refiner {
                    proj_mult(suffix)
                } else {
                    base
                };
                if (val - base).abs() > f64::EPSILON {
                    overrides.insert(key, val);
                }
            }
        }

        let recipe = H3LoraRecipe {
            version: 1,
            default_multiplier: base,
            overrides,
        };
        recipe.validate()?;
        Ok(recipe)
    }
}

/// Strictly parse an upstream `version: 1` `recipe_json` string (rejecting unknown top-level fields,
/// boolean/float `version`, or non-finite multipliers).
pub fn parse_h3_lora_recipe_json(raw: &str) -> Result<H3LoraRecipe> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| Error::invalid_mode(format!("invalid H3 LoRA recipe_json: {e}")))?;
    let Some(obj) = val.as_object() else {
        return Err(Error::invalid_mode(
            "H3 LoRA recipe_json must be a JSON object",
        ));
    };
    for key in obj.keys() {
        if !matches!(key.as_str(), "version" | "default_multiplier" | "overrides") {
            return Err(Error::invalid_mode(format!(
                "unexpected top-level field '{key}' in H3 LoRA recipe_json (allowed: version, default_multiplier, overrides)"
            )));
        }
    }
    let Some(ver_val) = obj.get("version") else {
        return Err(Error::invalid_mode(
            "H3 LoRA recipe_json is missing required integer field 'version'",
        ));
    };
    // Reject `1.0` float or booleans: require exact JSON integer `1`.
    if ver_val.as_u64() != Some(1) || !ver_val.is_u64() {
        return Err(Error::invalid_mode(format!(
            "H3 LoRA recipe_json 'version' must be exact integer 1 (got {ver_val})"
        )));
    }
    let default_multiplier = match obj.get("default_multiplier") {
        None => 1.0,
        Some(v) => v.as_f64().ok_or_else(|| {
            Error::invalid_mode("H3 LoRA recipe_json 'default_multiplier' must be a finite number")
        })?,
    };
    let mut overrides = BTreeMap::new();
    if let Some(ov_val) = obj.get("overrides") {
        let Some(ov_map) = ov_val.as_object() else {
            return Err(Error::invalid_mode(
                "H3 LoRA recipe_json 'overrides' must be a JSON object",
            ));
        };
        for (k, v) in ov_map {
            let mult = v.as_f64().ok_or_else(|| {
                Error::invalid_mode(format!(
                    "H3 LoRA recipe_json override '{k}' must be a finite number"
                ))
            })?;
            overrides.insert(k.clone(), normalize_zero(mult));
        }
    }
    let recipe = H3LoraRecipe {
        version: 1,
        default_multiplier: normalize_zero(default_multiplier),
        overrides,
    };
    recipe.validate()?;
    Ok(recipe)
}

/// Return all 208 canonical MiniMax H3 linear module keys in deterministic order.
pub fn canonical_h3_keys() -> Vec<String> {
    let mut keys = Vec::with_capacity(H3_CANONICAL_MODULE_COUNT);
    for block in 0..H3_MAIN_BLOCKS {
        for suffix in H3_LINEAR_SUFFIXES {
            keys.push(format!("diffusion_model.blocks.{block}.{suffix}"));
        }
    }
    for block in 0..H3_REFINER_BLOCKS {
        for suffix in H3_LINEAR_SUFFIXES {
            keys.push(format!(
                "diffusion_model.token_refiner.blocks.{block}.{suffix}"
            ));
        }
    }
    keys
}

/// Build the 624-entry alias prefix lookup (`prefix -> canonical_key`).
fn build_h3_prefix_map() -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(H3_CANONICAL_MODULE_COUNT * 3);
    for canonical in canonical_h3_keys() {
        let bare = canonical
            .strip_prefix("diffusion_model.")
            .unwrap_or(&canonical);
        let kohya = format!("lora_unet_{}", bare.replace('.', "_"));
        map.insert(canonical.clone(), canonical.clone());
        map.insert(bare.to_string(), canonical.clone());
        map.insert(kohya, canonical);
    }
    map
}

/// Per-module metadata reported by [`inspect_h3_lora`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraModuleInfo {
    pub canonical_key: String,
    pub rank: usize,
    pub out_features: usize,
    pub in_features: usize,
    pub up_dtype: SafetensorsDtype,
    pub down_dtype: SafetensorsDtype,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
}

/// Complete inspection report for an H3 `.safetensors` LoRA checkpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraInspection {
    pub path: String,
    pub file_name: String,
    pub sha256: String,
    pub file_bytes: u64,
    pub module_count: usize,
    pub main_block_modules: usize,
    pub refiner_modules: usize,
    pub ranks: Vec<usize>,
    pub dtypes: Vec<SafetensorsDtype>,
    pub alpha_convention: H3AlphaConvention,
    pub alpha_present_modules: usize,
    pub alpha_absent_modules: usize,
    pub metadata: BTreeMap<String, String>,
    pub modules: Vec<H3LoraModuleInfo>,
}

/// Request to export a selectively scaled / block-pruned H3 LoRA `.safetensors` file.
#[derive(Debug, Clone)]
pub struct H3LoraExportRequest {
    pub source_path: PathBuf,
    pub output_path: PathBuf,
    pub strength: f64,
    pub preset: Option<H3LoraPreset>,
    pub selection: Option<H3BlockSelection>,
    pub recipe: Option<H3LoraRecipe>,
    /// Optional `DMD2SigmaSchedule` comma-separated base schedule embedded into `__metadata__`.
    pub base_schedule: Option<String>,
    pub overwrite: bool,
}

/// Audit report returned by [`export_selective_lora`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraExportReport {
    pub source_path: String,
    pub source_sha256: String,
    pub output_path: String,
    pub output_sha256: String,
    pub strength: f64,
    pub recipe: H3LoraRecipe,
    pub exported_modules: usize,
    pub omitted_modules: usize,
    pub alpha_present_modules: usize,
    pub alpha_absent_modules: usize,
    pub exported: BTreeMap<String, f64>,
    pub omitted: Vec<String>,
}

/// Single contributor in an additive multi-LoRA composition request.
#[derive(Debug, Clone)]
pub struct H3LoraComposeInput {
    pub source_path: PathBuf,
    pub strength: f64,
    pub preset: Option<H3LoraPreset>,
    pub selection: Option<H3BlockSelection>,
    pub recipe: Option<H3LoraRecipe>,
}

/// Request to additively compose $K \ge 1$ H3 LoRAs into one rank-concatenated `.safetensors` file.
#[derive(Debug, Clone)]
pub struct H3LoraComposeRequest {
    pub inputs: Vec<H3LoraComposeInput>,
    pub output_path: PathBuf,
    /// Optional explicit output dtype (`None` uses per-module `SafetensorsDtype::promote`).
    pub output_dtype: Option<SafetensorsDtype>,
    pub overwrite: bool,
}

/// Per-source summary inside [`H3LoraComposeReport`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraComposeSourceSummary {
    pub index: usize,
    pub path: String,
    pub file: String,
    pub sha256: String,
    pub strength: f64,
    pub recipe: H3LoraRecipe,
    pub lora_modules: usize,
    pub active_modules: usize,
}

/// Audit report returned by [`compose_h3_loras`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraComposeReport {
    pub output_path: String,
    pub output_sha256: String,
    pub exported_modules: usize,
    pub omitted_modules: usize,
    pub max_composed_rank: usize,
    pub module_ranks: BTreeMap<String, usize>,
    pub sources: Vec<H3LoraComposeSourceSummary>,
    pub omitted: Vec<String>,
}

/// Entry returned by [`list_confined_loras`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoraFileEntry {
    pub file_name: String,
    pub file_bytes: u64,
}

/// Validate a safe single-component `.safetensors` filename (`D6` confinement).
pub fn validate_safe_lora_filename(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::invalid_mode("LoRA filename cannot be empty"));
    }
    if trimmed.len() > 200 {
        return Err(Error::invalid_mode(
            "LoRA filename exceeds 200-character limit",
        ));
    }
    if trimmed.starts_with('.')
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(Error::invalid_mode(format!(
            "LoRA filename '{trimmed}' must be a single confined filename without path separators or '..'"
        )));
    }
    if !trimmed.to_ascii_lowercase().ends_with(".safetensors") {
        return Err(Error::invalid_mode(format!(
            "LoRA filename '{trimmed}' must end with '.safetensors'"
        )));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
    {
        return Err(Error::invalid_mode(format!(
            "LoRA filename '{trimmed}' contains unsupported characters (allowed: ASCII alphanumeric, '.', '_', '-', '+')"
        )));
    }
    Ok(trimmed.to_string())
}

/// Resolve a confined `.safetensors` path strictly inside `loras_dir` (`{IMAGINARIUM_HOME}/loras/`).
pub fn resolve_confined_lora_path(loras_dir: &Path, filename: &str) -> Result<PathBuf> {
    let safe_name = validate_safe_lora_filename(filename)?;
    fs::create_dir_all(loras_dir)?;
    let canon_root = fs::canonicalize(loras_dir).map_err(|e| {
        Error::other(format!(
            "canonicalize confined loras root {}: {e}",
            loras_dir.display()
        ))
    })?;
    let candidate = canon_root.join(&safe_name);
    if candidate.exists() {
        let canon_target = fs::canonicalize(&candidate).map_err(|e| {
            Error::other(format!(
                "canonicalize LoRA file {}: {e}",
                candidate.display()
            ))
        })?;
        if !canon_target.starts_with(&canon_root) {
            return Err(Error::invalid_mode(format!(
                "LoRA file '{}' escapes confined loras directory",
                safe_name
            )));
        }
        return Ok(canon_target);
    }
    Ok(candidate)
}

/// Map a validated leaf `.safetensors` filename to the path `vLLM-Omni` should load:
/// - When `cfg.remote_lora_dir` is set (e.g. `"/workspace/models/loras"` on a Vast.ai tunnel),
///   returns `"{remote_lora_dir}/{safe_name}"`.
/// - Otherwise resolves and verifies existence inside `local_loras_dir`.
pub fn resolve_remote_vllm_lora_path(
    cfg: &MinimaxOmniConfig,
    local_loras_dir: &Path,
    filename: &str,
) -> Result<String> {
    let safe_name = validate_safe_lora_filename(filename)?;
    if let Some(remote_dir) = cfg
        .remote_lora_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let clean_dir = remote_dir.trim_end_matches(['/', '\\']);
        return Ok(format!("{clean_dir}/{safe_name}"));
    }
    let local = resolve_confined_lora_path(local_loras_dir, &safe_name)?;
    if !local.is_file() {
        return Err(Error::invalid_mode(format!(
            "LoRA file '{safe_name}' not found in {} (or set [minimax_omni] remote_lora_dir for remote GPU workers)",
            local_loras_dir.display()
        )));
    }
    Ok(local.display().to_string())
}

/// List confined `.safetensors` files currently present in `loras_dir`.
pub fn list_confined_loras(loras_dir: &Path) -> Result<Vec<H3LoraFileEntry>> {
    if !loras_dir.exists() {
        return Ok(Vec::new());
    }
    let canon_root = fs::canonicalize(loras_dir)?;
    let mut entries = Vec::new();
    for ent in fs::read_dir(&canon_root)? {
        let ent = ent?;
        let name = ent.file_name().to_string_lossy().to_string();
        if validate_safe_lora_filename(&name).is_err() {
            continue;
        }
        let path = ent.path();
        if let Ok(canon_file) = fs::canonicalize(&path) {
            if canon_file.starts_with(&canon_root) && canon_file.is_file() {
                let file_bytes = fs::metadata(&canon_file).map(|m| m.len()).unwrap_or(0);
                entries.push(H3LoraFileEntry {
                    file_name: name,
                    file_bytes,
                });
            }
        }
    }
    entries.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(entries)
}

/// Inspect an H3 `.safetensors` LoRA checkpoint, validating all 208 canonical linear targets.
pub fn inspect_h3_lora(path: &Path) -> Result<H3LoraInspection> {
    let loaded = load_h3_lora_file(path)?;
    let mut ranks_set = BTreeSet::new();
    let mut dtypes_set = BTreeSet::new();
    let mut main_block_modules = 0usize;
    let mut refiner_modules = 0usize;
    let mut alpha_present = 0usize;
    let mut alpha_absent = 0usize;
    let mut modules = Vec::with_capacity(loaded.adapters.len());

    for canonical_key in canonical_h3_keys() {
        let Some(ad) = loaded.adapters.get(&canonical_key) else {
            continue;
        };
        if canonical_key.starts_with("diffusion_model.token_refiner.") {
            refiner_modules += 1;
        } else {
            main_block_modules += 1;
        }
        ranks_set.insert(ad.rank);
        dtypes_set.insert(ad.up_dtype);
        dtypes_set.insert(ad.down_dtype);
        if ad.alpha.is_some() {
            alpha_present += 1;
        } else {
            alpha_absent += 1;
        }
        modules.push(H3LoraModuleInfo {
            canonical_key,
            rank: ad.rank,
            out_features: ad.out_features,
            in_features: ad.in_features,
            up_dtype: ad.up_dtype,
            down_dtype: ad.down_dtype,
            alpha: ad.alpha.map(|(v, _)| v),
        });
    }

    Ok(H3LoraInspection {
        path: path.display().to_string(),
        file_name: loaded.file_name,
        sha256: loaded.sha256,
        file_bytes: loaded.file_bytes,
        module_count: modules.len(),
        main_block_modules,
        refiner_modules,
        ranks: ranks_set.into_iter().collect(),
        dtypes: dtypes_set.into_iter().collect(),
        alpha_convention: H3AlphaConvention::from_counts(alpha_present, alpha_absent),
        alpha_present_modules: alpha_present,
        alpha_absent_modules: alpha_absent,
        metadata: loaded.metadata,
        modules,
    })
}

/// Export a selectively scaled / block-pruned H3 `.safetensors` LoRA checkpoint.
pub fn export_selective_lora(req: &H3LoraExportRequest) -> Result<H3LoraExportReport> {
    if !req.strength.is_finite() {
        return Err(Error::invalid_mode("LoRA export strength must be finite"));
    }
    ensure_distinct_output_path(
        std::slice::from_ref(&req.source_path),
        &req.output_path,
        req.overwrite,
    )?;

    let loaded = load_h3_lora_file(&req.source_path)?;
    let present_keys: BTreeSet<String> = loaded.adapters.keys().cloned().collect();
    let recipe = resolve_requested_recipe(
        req.preset,
        req.selection.as_ref(),
        req.recipe.as_ref(),
        &present_keys,
    )?;
    let effective = recipe.resolve_effective(req.strength, &present_keys)?;

    let mut out_tensors: Vec<OutTensor> = Vec::new();
    let mut exported = BTreeMap::new();
    let mut omitted = Vec::new();
    let mut alpha_present = 0usize;
    let mut alpha_absent = 0usize;

    for key in canonical_h3_keys() {
        let Some(ad) = loaded.adapters.get(&key) else {
            continue;
        };
        let eff = effective.get(&key).copied().unwrap_or(0.0);
        if eff == 0.0 {
            omitted.push(key);
            continue;
        }
        exported.insert(key.clone(), eff);

        // 1. Keep `lora_A` (`down`, `[rank, in_features]`) bit-identical.
        out_tensors.push(OutTensor {
            name: format!("{key}.lora_A.weight"),
            dtype: ad.down_dtype,
            shape: vec![ad.rank, ad.in_features],
            bytes: ad.down_bytes.clone(),
        });

        // 2. Scale `lora_B` (`up`, `[out_features, rank]`) in f32 (bit-identical when eff == 1.0).
        let up_bytes = if (eff - 1.0).abs() <= f64::EPSILON {
            ad.up_bytes.clone()
        } else {
            let mut vals = decode_tensor_to_f32(&ad.up_bytes, ad.up_dtype)?;
            let scale = eff as f32;
            for v in &mut vals {
                *v *= scale;
            }
            encode_f32_to_tensor(&vals, ad.up_dtype)
        };
        out_tensors.push(OutTensor {
            name: format!("{key}.lora_B.weight"),
            dtype: ad.up_dtype,
            shape: vec![ad.out_features, ad.rank],
            bytes: up_bytes,
        });

        // 3. Preserve native `.alpha` convention without folding alpha into `lora_B`.
        if let Some((alpha_val, alpha_dtype)) = ad.alpha {
            alpha_present += 1;
            out_tensors.push(OutTensor {
                name: format!("{key}.alpha"),
                dtype: alpha_dtype,
                shape: Vec::new(),
                bytes: encode_f32_to_tensor(&[alpha_val as f32], alpha_dtype),
            });
        } else {
            alpha_absent += 1;
        }
    }

    if exported.is_empty() {
        return Err(Error::invalid_mode(
            "exported H3 LoRA has 0 nonzero modules (adjust strength, preset, or block recipe)",
        ));
    }

    let alpha_conv = H3AlphaConvention::from_counts(alpha_present, alpha_absent);
    let mut meta = BTreeMap::new();
    meta.insert("h3_selective_lora_format".into(), "static_export_v1".into());
    meta.insert("source_file".into(), loaded.file_name);
    meta.insert("source_sha256".into(), loaded.sha256.clone());
    meta.insert("strength".into(), format_clean_f64(req.strength));
    meta.insert("recipe_json".into(), recipe.to_compact_json()?);
    meta.insert("exported_modules".into(), exported.len().to_string());
    meta.insert("omitted_modules".into(), omitted.len().to_string());
    meta.insert("alpha_convention".into(), alpha_conv.as_str().into());
    if !loaded.metadata.is_empty() {
        meta.insert(
            "source_metadata_json".into(),
            serde_json::to_string(&loaded.metadata)
                .map_err(|e| Error::other(format!("serialize source_metadata_json: {e}")))?,
        );
    }
    if let Some(sched) = req
        .base_schedule
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        meta.insert("key_format".into(), "minimax-h3-native".into());
        meta.insert("base_schedule".into(), sched.to_string());
    }

    let output_sha256 = write_safetensors_atomic(&req.output_path, &meta, &out_tensors)?;

    Ok(H3LoraExportReport {
        source_path: req.source_path.display().to_string(),
        source_sha256: loaded.sha256,
        output_path: req.output_path.display().to_string(),
        output_sha256,
        strength: normalize_zero(req.strength),
        recipe,
        exported_modules: exported.len(),
        omitted_modules: omitted.len(),
        alpha_present_modules: alpha_present,
        alpha_absent_modules: alpha_absent,
        exported,
        omitted,
    })
}

/// Additively compose $K \ge 1$ H3 LoRAs via exact rank-growing concatenation ($B_{\text{comp}}, A_{\text{comp}}$)
/// with alpha-absent normalization ($s_k = \alpha_k / r_k$ when `.alpha` is present, else $1.0$).
pub fn compose_h3_loras(req: &H3LoraComposeRequest) -> Result<H3LoraComposeReport> {
    if req.inputs.is_empty() {
        return Err(Error::invalid_mode(
            "compose_h3_loras requires at least 1 input LoRA",
        ));
    }
    let source_paths: Vec<PathBuf> = req.inputs.iter().map(|i| i.source_path.clone()).collect();
    ensure_distinct_output_path(&source_paths, &req.output_path, req.overwrite)?;

    struct PreparedInput {
        loaded: LoadedH3Lora,
        strength: f64,
        recipe: H3LoraRecipe,
        effective: BTreeMap<String, f64>,
        active_count: usize,
    }

    let mut prepared = Vec::with_capacity(req.inputs.len());
    let mut seen_modules = BTreeSet::new();
    for inp in &req.inputs {
        if !inp.strength.is_finite() {
            return Err(Error::invalid_mode("compose input strength must be finite"));
        }
        let loaded = load_h3_lora_file(&inp.source_path)?;
        let present_keys: BTreeSet<String> = loaded.adapters.keys().cloned().collect();
        for k in &present_keys {
            seen_modules.insert(k.clone());
        }
        let recipe = resolve_requested_recipe(
            inp.preset,
            inp.selection.as_ref(),
            inp.recipe.as_ref(),
            &present_keys,
        )?;
        let effective = recipe.resolve_effective(inp.strength, &present_keys)?;
        let active_count = effective.values().filter(|&&v| v != 0.0).count();
        prepared.push(PreparedInput {
            loaded,
            strength: normalize_zero(inp.strength),
            recipe,
            effective,
            active_count,
        });
    }

    let mut out_tensors: Vec<OutTensor> = Vec::new();
    let mut module_ranks = BTreeMap::new();
    let mut omitted = Vec::new();
    let mut max_composed_rank = 0usize;

    struct ActiveContrib<'a> {
        adapter: &'a LoadedModuleAdapter,
        total_scale: f64,
    }

    for key in canonical_h3_keys() {
        if !seen_modules.contains(&key) {
            continue;
        }
        let mut active: Vec<ActiveContrib<'_>> = Vec::new();
        for p in &prepared {
            let Some(ad) = p.loaded.adapters.get(&key) else {
                continue;
            };
            let eff = p.effective.get(&key).copied().unwrap_or(0.0);
            if eff == 0.0 {
                continue;
            }
            let native_scale = match ad.alpha {
                Some((alpha_val, _)) => alpha_val / (ad.rank as f64),
                None => 1.0,
            };
            active.push(ActiveContrib {
                adapter: ad,
                total_scale: eff * native_scale,
            });
        }

        if active.is_empty() {
            omitted.push(key);
            continue;
        }

        let out_features = active[0].adapter.out_features;
        let in_features = active[0].adapter.in_features;
        let mut total_rank = 0usize;
        let mut promoted = active[0]
            .adapter
            .up_dtype
            .promote(active[0].adapter.down_dtype);

        for c in &active {
            if c.adapter.out_features != out_features || c.adapter.in_features != in_features {
                return Err(Error::invalid_mode(format!(
                    "incompatible matrix dimensions while composing '{key}': expected [{out_features}, r] x [r, {in_features}], got [{}, {}] x [{}, {}]",
                    c.adapter.out_features,
                    c.adapter.rank,
                    c.adapter.rank,
                    c.adapter.in_features,
                )));
            }
            total_rank += c.adapter.rank;
            promoted = promoted
                .promote(c.adapter.up_dtype)
                .promote(c.adapter.down_dtype);
        }

        let out_dtype = req.output_dtype.unwrap_or(promoted);
        max_composed_rank = max_composed_rank.max(total_rank);
        module_ranks.insert(key.clone(), total_rank);

        // Decode & scale each contributor's `B_k` (`[out_features, r_k]`) and `A_k` (`[r_k, in_features]`).
        let mut decoded_b: Vec<(usize, Vec<f32>)> = Vec::with_capacity(active.len());
        let mut comp_a_f32: Vec<f32> = Vec::with_capacity(total_rank * in_features);

        for c in &active {
            let mut b_vals = decode_tensor_to_f32(&c.adapter.up_bytes, c.adapter.up_dtype)?;
            let scale = c.total_scale as f32;
            for v in &mut b_vals {
                *v *= scale;
            }
            decoded_b.push((c.adapter.rank, b_vals));

            let a_vals = decode_tensor_to_f32(&c.adapter.down_bytes, c.adapter.down_dtype)?;
            comp_a_f32.extend_from_slice(&a_vals);
        }

        // Concatenate `B_k` horizontally (`dim = 1`) in row-major order: `[out_features, total_rank]`.
        let mut comp_b_f32: Vec<f32> = Vec::with_capacity(out_features * total_rank);
        for row in 0..out_features {
            for (r_k, b_vals) in &decoded_b {
                let row_start = row * r_k;
                comp_b_f32.extend_from_slice(&b_vals[row_start..row_start + r_k]);
            }
        }

        out_tensors.push(OutTensor {
            name: format!("{key}.lora_A.weight"),
            dtype: out_dtype,
            shape: vec![total_rank, in_features],
            bytes: encode_f32_to_tensor(&comp_a_f32, out_dtype),
        });
        out_tensors.push(OutTensor {
            name: format!("{key}.lora_B.weight"),
            dtype: out_dtype,
            shape: vec![out_features, total_rank],
            bytes: encode_f32_to_tensor(&comp_b_f32, out_dtype),
        });
    }

    if module_ranks.is_empty() {
        return Err(Error::invalid_mode(
            "composed H3 LoRA has 0 nonzero modules across all inputs",
        ));
    }

    let sources: Vec<H3LoraComposeSourceSummary> = prepared
        .iter()
        .enumerate()
        .map(|(idx, p)| H3LoraComposeSourceSummary {
            index: idx,
            path: req.inputs[idx].source_path.display().to_string(),
            file: p.loaded.file_name.clone(),
            sha256: p.loaded.sha256.clone(),
            strength: p.strength,
            recipe: p.recipe.clone(),
            lora_modules: p.loaded.adapters.len(),
            active_modules: p.active_count,
        })
        .collect();

    let sources_json_val: Vec<Value> = sources
        .iter()
        .map(|s| {
            json!({
                "index": s.index,
                "path": s.path,
                "file": s.file,
                "sha256": s.sha256,
                "strength": s.strength,
                "recipe": s.recipe,
                "lora_modules": s.lora_modules,
                "active_modules": s.active_modules,
            })
        })
        .collect();

    let mut meta = BTreeMap::new();
    meta.insert(
        "h3_selective_lora_format".into(),
        "additive_compose_v1".into(),
    );
    meta.insert(
        "sources_json".into(),
        serde_json::to_string(&sources_json_val)
            .map_err(|e| Error::other(format!("serialize sources_json: {e}")))?,
    );
    meta.insert("exported_modules".into(), module_ranks.len().to_string());
    meta.insert("omitted_modules".into(), omitted.len().to_string());
    meta.insert("alpha_convention".into(), "absent".into());

    let output_sha256 = write_safetensors_atomic(&req.output_path, &meta, &out_tensors)?;

    Ok(H3LoraComposeReport {
        output_path: req.output_path.display().to_string(),
        output_sha256,
        exported_modules: module_ranks.len(),
        omitted_modules: omitted.len(),
        max_composed_rank,
        module_ranks,
        sources,
        omitted,
    })
}

fn resolve_requested_recipe(
    preset: Option<H3LoraPreset>,
    selection: Option<&H3BlockSelection>,
    explicit_recipe: Option<&H3LoraRecipe>,
    present_keys: &BTreeSet<String>,
) -> Result<H3LoraRecipe> {
    let specified = usize::from(preset.is_some())
        + usize::from(selection.is_some())
        + usize::from(explicit_recipe.is_some());
    if specified > 1 {
        return Err(Error::invalid_mode(
            "specify at most one of preset, block selection, or explicit recipe_json",
        ));
    }
    if let Some(r) = explicit_recipe {
        r.validate()?;
        return Ok(r.clone());
    }
    if let Some(sel) = selection {
        return sel.compile_for_present_keys(present_keys);
    }
    if let Some(p) = preset {
        return Ok(p.compile_for_present_keys(present_keys));
    }
    Ok(H3LoraRecipe::default())
}

fn parse_block_range_spec(spec: &str, max_block: usize) -> Result<BTreeSet<usize>> {
    let mut out = BTreeSet::new();
    for part in spec.split(',') {
        let tok = part.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((a_s, b_s)) = tok.split_once('-') {
            let start: usize = a_s.trim().parse().map_err(|_| {
                Error::invalid_mode(format!("invalid block start '{a_s}' in range '{tok}'"))
            })?;
            let end: usize = b_s.trim().parse().map_err(|_| {
                Error::invalid_mode(format!("invalid block end '{b_s}' in range '{tok}'"))
            })?;
            if start > end || end > max_block {
                return Err(Error::invalid_mode(format!(
                    "block range '{tok}' out of bounds (valid: 0..={max_block}, start <= end)"
                )));
            }
            for b in start..=end {
                out.insert(b);
            }
        } else {
            let b: usize = tok
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid block index '{tok}'")))?;
            if b > max_block {
                return Err(Error::invalid_mode(format!(
                    "block index {b} exceeds H3 maximum block {max_block}"
                )));
            }
            out.insert(b);
        }
    }
    if out.is_empty() {
        return Err(Error::invalid_mode(
            "block range specification selected 0 blocks",
        ));
    }
    Ok(out)
}

fn ensure_distinct_output_path(
    sources: &[PathBuf],
    output_path: &Path,
    overwrite: bool,
) -> Result<()> {
    if output_path.exists() && !overwrite {
        return Err(Error::invalid_mode(format!(
            "output LoRA '{}' already exists (pass overwrite=true to replace)",
            output_path.display()
        )));
    }
    let out_canon = if output_path.exists() {
        Some(fs::canonicalize(output_path)?)
    } else {
        None
    };
    for src in sources {
        if !src.is_file() {
            return Err(Error::invalid_mode(format!(
                "source LoRA file does not exist: {}",
                src.display()
            )));
        }
        let src_canon = fs::canonicalize(src)?;
        if out_canon.as_ref() == Some(&src_canon) || output_path == src.as_path() {
            return Err(Error::invalid_mode(format!(
                "refusing to overwrite source LoRA '{}' in-place; choose a distinct output filename",
                src.display()
            )));
        }
    }
    Ok(())
}

fn normalize_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn format_clean_f64(v: f64) -> String {
    let n = normalize_zero(v);
    if n.fract() == 0.0 {
        format!("{n:.1}")
    } else {
        format!("{n}")
    }
}

// ============================================================================
// Pure-Rust `.safetensors` Reader / Writer & IEEE-754 BF16 / F16 / F32 Codec
// ============================================================================

struct RawTensorEntry {
    dtype: SafetensorsDtype,
    shape: Vec<usize>,
    start: usize,
    end: usize,
}

struct LoadedModuleAdapter {
    rank: usize,
    out_features: usize,
    in_features: usize,
    up_dtype: SafetensorsDtype,
    down_dtype: SafetensorsDtype,
    up_bytes: Vec<u8>,
    down_bytes: Vec<u8>,
    alpha: Option<(f64, SafetensorsDtype)>,
}

struct LoadedH3Lora {
    file_name: String,
    sha256: String,
    file_bytes: u64,
    metadata: BTreeMap<String, String>,
    adapters: BTreeMap<String, LoadedModuleAdapter>,
}

struct OutTensor {
    name: String,
    dtype: SafetensorsDtype,
    shape: Vec<usize>,
    bytes: Vec<u8>,
}

fn strip_outer_lora_wrapper(raw_key: &str) -> String {
    let mut k = raw_key;
    for wrapper in ["base_model.model.", "model.", "transformer."] {
        if let Some(rest) = k.strip_prefix(wrapper) {
            k = rest;
            break;
        }
    }
    if let Some(rest) = k.strip_prefix("lora_transformer_") {
        return format!("lora_unet_{rest}");
    }
    k.to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TensorRole {
    Up(usize),
    Down(usize),
    Alpha,
}

fn classify_h3_lora_key(
    raw_key: &str,
    prefix_map: &HashMap<String, String>,
) -> Option<(String, String, TensorRole)> {
    let normalized = strip_outer_lora_wrapper(raw_key);
    for (pair_idx, (up_suf, down_suf)) in PAIR_SUFFIXES.iter().enumerate() {
        if let Some(prefix) = normalized.strip_suffix(up_suf) {
            if let Some(canonical) = prefix_map.get(prefix) {
                return Some((
                    canonical.clone(),
                    prefix.to_string(),
                    TensorRole::Up(pair_idx),
                ));
            }
        }
        if let Some(prefix) = normalized.strip_suffix(down_suf) {
            if let Some(canonical) = prefix_map.get(prefix) {
                return Some((
                    canonical.clone(),
                    prefix.to_string(),
                    TensorRole::Down(pair_idx),
                ));
            }
        }
    }
    for alpha_suf in [".alpha", ".lora_alpha"] {
        if let Some(prefix) = normalized.strip_suffix(alpha_suf) {
            if let Some(canonical) = prefix_map.get(prefix) {
                return Some((canonical.clone(), prefix.to_string(), TensorRole::Alpha));
            }
        }
    }
    None
}

fn load_h3_lora_file(path: &Path) -> Result<LoadedH3Lora> {
    let bytes = fs::read(path)
        .map_err(|e| Error::other(format!("read LoRA safetensors {}: {e}", path.display())))?;
    let file_bytes = bytes.len() as u64;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("lora.safetensors")
        .to_string();

    let parsed_hdr = parse_safetensors_header(&bytes)?;
    let metadata = parsed_hdr.metadata;
    let entries = parsed_hdr.entries;
    let data_base = parsed_hdr.data_base;
    if entries.is_empty() {
        return Err(Error::invalid_mode(format!(
            "safetensors file '{}' contains 0 tensors",
            path.display()
        )));
    }
    let data_buf = &bytes[data_base..];
    let prefix_map = build_h3_prefix_map();

    #[derive(Default)]
    struct PartialSlot {
        alias_prefix: Option<String>,
        up: Option<(usize, RawTensorEntry)>,
        down: Option<(usize, RawTensorEntry)>,
        alpha: Option<RawTensorEntry>,
    }

    let mut slots: BTreeMap<String, PartialSlot> = BTreeMap::new();
    let mut unmapped: Vec<String> = Vec::new();

    for (raw_key, entry) in entries {
        let Some((canonical, alias_prefix, role)) = classify_h3_lora_key(&raw_key, &prefix_map)
        else {
            unmapped.push(raw_key);
            continue;
        };
        let slot = slots.entry(canonical.clone()).or_default();
        if let Some(existing_prefix) = &slot.alias_prefix {
            if existing_prefix != &alias_prefix {
                return Err(Error::invalid_mode(format!(
                    "duplicate alias definitions for H3 module '{canonical}' ('{existing_prefix}' vs '{alias_prefix}')"
                )));
            }
        } else {
            slot.alias_prefix = Some(alias_prefix);
        }

        match role {
            TensorRole::Up(pair_idx) => {
                if slot.up.is_some() {
                    return Err(Error::invalid_mode(format!(
                        "duplicate lora_B/up tensor for H3 module '{canonical}'"
                    )));
                }
                slot.up = Some((pair_idx, entry));
            }
            TensorRole::Down(pair_idx) => {
                if slot.down.is_some() {
                    return Err(Error::invalid_mode(format!(
                        "duplicate lora_A/down tensor for H3 module '{canonical}'"
                    )));
                }
                slot.down = Some((pair_idx, entry));
            }
            TensorRole::Alpha => {
                if slot.alpha.is_some() {
                    return Err(Error::invalid_mode(format!(
                        "duplicate alpha tensor for H3 module '{canonical}'"
                    )));
                }
                slot.alpha = Some(entry);
            }
        }
    }

    if !unmapped.is_empty() {
        let preview: Vec<&str> = unmapped.iter().take(5).map(String::as_str).collect();
        return Err(Error::invalid_mode(format!(
            "rejected LoRA '{}': {} unmapped/unsupported tensor key(s) outside MiniMax H3's 208 canonical linear targets (e.g. {})",
            file_name,
            unmapped.len(),
            preview.join(", ")
        )));
    }

    if slots.is_empty() {
        return Err(Error::invalid_mode(format!(
            "rejected LoRA '{}': matched 0 MiniMax H3 modules",
            file_name
        )));
    }

    let mut adapters = BTreeMap::new();
    for (canonical, slot) in slots {
        let (Some((up_pair, up_ent)), Some((down_pair, down_ent))) = (slot.up, slot.down) else {
            return Err(Error::invalid_mode(format!(
                "incomplete LoRA factor pair on '{canonical}' (missing lora_A/down or lora_B/up, or orphan alpha)"
            )));
        };
        if up_pair != down_pair {
            return Err(Error::invalid_mode(format!(
                "mismatched LoRA naming convention between up and down tensors on '{canonical}'"
            )));
        }
        if up_ent.shape.len() != 2 || down_ent.shape.len() != 2 {
            return Err(Error::invalid_mode(format!(
                "H3 LoRA tensors on '{canonical}' must be 2-D matrices (got up {:?}, down {:?})",
                up_ent.shape, down_ent.shape
            )));
        }
        let out_features = up_ent.shape[0];
        let rank_b = up_ent.shape[1];
        let rank_a = down_ent.shape[0];
        let in_features = down_ent.shape[1];
        if rank_a == 0 || out_features == 0 || in_features == 0 || rank_a != rank_b {
            return Err(Error::invalid_mode(format!(
                "invalid LoRA matrix shapes on '{canonical}': up [{out_features}, {rank_b}] vs down [{rank_a}, {in_features}]"
            )));
        }

        let up_bytes = data_buf[up_ent.start..up_ent.end].to_vec();
        let down_bytes = data_buf[down_ent.start..down_ent.end].to_vec();
        ensure_all_finite(&up_bytes, up_ent.dtype, &canonical, "lora_B")?;
        ensure_all_finite(&down_bytes, down_ent.dtype, &canonical, "lora_A")?;

        let alpha = if let Some(a_ent) = slot.alpha {
            if !(a_ent.shape.is_empty() || a_ent.shape == [1]) {
                return Err(Error::invalid_mode(format!(
                    "alpha tensor on '{canonical}' must be scalar [] or [1] (got {:?})",
                    a_ent.shape
                )));
            }
            let a_vals = decode_tensor_to_f32(&data_buf[a_ent.start..a_ent.end], a_ent.dtype)?;
            let a_val = f64::from(a_vals[0]);
            if !a_val.is_finite() {
                return Err(Error::invalid_mode(format!(
                    "alpha scalar on '{canonical}' is non-finite"
                )));
            }
            Some((a_val, a_ent.dtype))
        } else {
            None
        };

        adapters.insert(
            canonical,
            LoadedModuleAdapter {
                rank: rank_a,
                out_features,
                in_features,
                up_dtype: up_ent.dtype,
                down_dtype: down_ent.dtype,
                up_bytes,
                down_bytes,
                alpha,
            },
        );
    }

    Ok(LoadedH3Lora {
        file_name,
        sha256,
        file_bytes,
        metadata,
        adapters,
    })
}

struct ParsedSafetensorsHeader {
    metadata: BTreeMap<String, String>,
    entries: BTreeMap<String, RawTensorEntry>,
    data_base: usize,
}

fn parse_safetensors_header(bytes: &[u8]) -> Result<ParsedSafetensorsHeader> {
    if bytes.len() < 8 {
        return Err(Error::invalid_mode(
            "invalid safetensors file: shorter than 8-byte header prefix",
        ));
    }
    let header_len_u64 = u64::from_le_bytes(
        bytes[0..8]
            .try_into()
            .map_err(|_| Error::invalid_mode("invalid safetensors header length"))?,
    );
    let header_len = usize::try_from(header_len_u64)
        .map_err(|_| Error::invalid_mode("safetensors header length overflow"))?;
    if header_len == 0 || header_len > MAX_SAFETENSORS_HEADER_BYTES {
        return Err(Error::invalid_mode(format!(
            "safetensors header size {header_len} out of allowed bounds (1..={MAX_SAFETENSORS_HEADER_BYTES})"
        )));
    }
    let data_base = 8usize
        .checked_add(header_len)
        .ok_or_else(|| Error::invalid_mode("safetensors header offset overflow"))?;
    if data_base > bytes.len() {
        return Err(Error::invalid_mode(
            "truncated safetensors file: header extends past EOF",
        ));
    }
    let data_len = bytes.len() - data_base;

    let header_json: Map<String, Value> = serde_json::from_slice(&bytes[8..data_base])
        .map_err(|e| Error::invalid_mode(format!("malformed safetensors JSON header: {e}")))?;

    let mut metadata = BTreeMap::new();
    let mut entries = BTreeMap::new();

    for (key, val) in header_json {
        if key == "__metadata__" {
            let Some(meta_obj) = val.as_object() else {
                return Err(Error::invalid_mode(
                    "safetensors '__metadata__' must be a JSON object of string values",
                ));
            };
            for (mk, mv) in meta_obj {
                let Some(ms) = mv.as_str() else {
                    return Err(Error::invalid_mode(format!(
                        "safetensors '__metadata__.{mk}' must be a string"
                    )));
                };
                metadata.insert(mk.clone(), ms.to_string());
            }
            continue;
        }

        let Some(obj) = val.as_object() else {
            return Err(Error::invalid_mode(format!(
                "safetensors tensor descriptor '{key}' must be an object"
            )));
        };
        let dtype_str = obj
            .get("dtype")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid_mode(format!("tensor '{key}' missing string dtype")))?;
        let dtype = SafetensorsDtype::parse(dtype_str)?;

        let shape_arr = obj
            .get("shape")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::invalid_mode(format!("tensor '{key}' missing shape array")))?;
        let mut shape = Vec::with_capacity(shape_arr.len());
        let mut expected_bytes = dtype.byte_width();
        for dim_v in shape_arr {
            let dim_u64 = dim_v.as_u64().ok_or_else(|| {
                Error::invalid_mode(format!("tensor '{key}' has non-integer shape dimension"))
            })?;
            let dim = usize::try_from(dim_u64)
                .map_err(|_| Error::invalid_mode(format!("tensor '{key}' shape overflow")))?;
            expected_bytes = expected_bytes
                .checked_mul(dim)
                .ok_or_else(|| Error::invalid_mode(format!("tensor '{key}' byte size overflow")))?;
            shape.push(dim);
        }

        let offs = obj
            .get("data_offsets")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::invalid_mode(format!("tensor '{key}' missing data_offsets")))?;
        if offs.len() != 2 {
            return Err(Error::invalid_mode(format!(
                "tensor '{key}' data_offsets must have exact length 2"
            )));
        }
        let start =
            usize::try_from(offs[0].as_u64().ok_or_else(|| {
                Error::invalid_mode(format!("tensor '{key}' invalid start offset"))
            })?)
            .map_err(|_| Error::invalid_mode("tensor start offset overflow"))?;
        let end =
            usize::try_from(offs[1].as_u64().ok_or_else(|| {
                Error::invalid_mode(format!("tensor '{key}' invalid end offset"))
            })?)
            .map_err(|_| Error::invalid_mode("tensor end offset overflow"))?;

        if start > end || end > data_len || (end - start) != expected_bytes {
            return Err(Error::invalid_mode(format!(
                "tensor '{key}' byte span [{start}, {end}) does not match shape {:?} ({:?}, expected {expected_bytes} bytes within {data_len})",
                shape, dtype
            )));
        }

        entries.insert(
            key,
            RawTensorEntry {
                dtype,
                shape,
                start,
                end,
            },
        );
    }

    Ok(ParsedSafetensorsHeader {
        metadata,
        entries,
        data_base,
    })
}

fn write_safetensors_atomic(
    output_path: &Path,
    metadata: &BTreeMap<String, String>,
    tensors: &[OutTensor],
) -> Result<String> {
    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let mut header_map = Map::new();
    if !metadata.is_empty() {
        let mut meta_obj = Map::new();
        for (k, v) in metadata {
            meta_obj.insert(k.clone(), Value::String(v.clone()));
        }
        header_map.insert("__metadata__".into(), Value::Object(meta_obj));
    }

    let mut cursor = 0usize;
    for t in tensors {
        let start = cursor;
        cursor = cursor
            .checked_add(t.bytes.len())
            .ok_or_else(|| Error::other("safetensors output buffer size overflow"))?;
        header_map.insert(
            t.name.clone(),
            json!({
                "dtype": t.dtype.as_safetensors_str(),
                "shape": t.shape,
                "data_offsets": [start, cursor],
            }),
        );
    }

    let mut header_bytes = serde_json::to_vec(&Value::Object(header_map))
        .map_err(|e| Error::other(format!("serialize safetensors header: {e}")))?;
    // Pad header with spaces (`0x20`) to 8-byte alignment per HuggingFace safetensors convention.
    let pad = (8 - (header_bytes.len() % 8)) % 8;
    header_bytes.resize(header_bytes.len() + pad, b' ');

    let header_len_le = (header_bytes.len() as u64).to_le_bytes();
    let mut hasher = Sha256::new();
    hasher.update(header_len_le);
    hasher.update(&header_bytes);
    for t in tensors {
        hasher.update(&t.bytes);
    }
    let sha256 = hex::encode(hasher.finalize());

    let parent = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("lora");
    let tmp_path = parent.join(format!(".{stem}.{}.tmp", ulid::Ulid::new()));

    let write_res: Result<()> = (|| {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(&header_len_le)?;
        f.write_all(&header_bytes)?;
        for t in tensors {
            f.write_all(&t.bytes)?;
        }
        f.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_path, output_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(Error::other(format!(
            "atomic rename to {}: {e}",
            output_path.display()
        )));
    }

    Ok(sha256)
}

fn ensure_all_finite(
    bytes: &[u8],
    dtype: SafetensorsDtype,
    module_key: &str,
    role: &str,
) -> Result<()> {
    match dtype {
        SafetensorsDtype::BF16 => {
            for &[lo, hi] in bytes.as_chunks::<2>().0 {
                let v = bf16_to_f32(u16::from_le_bytes([lo, hi]));
                if !v.is_finite() {
                    return Err(Error::invalid_mode(format!(
                        "non-finite BF16 value in '{module_key}.{role}'"
                    )));
                }
            }
        }
        SafetensorsDtype::F16 => {
            for &[lo, hi] in bytes.as_chunks::<2>().0 {
                let v = f16_to_f32(u16::from_le_bytes([lo, hi]));
                if !v.is_finite() {
                    return Err(Error::invalid_mode(format!(
                        "non-finite F16 value in '{module_key}.{role}'"
                    )));
                }
            }
        }
        SafetensorsDtype::F32 => {
            for &[b0, b1, b2, b3] in bytes.as_chunks::<4>().0 {
                let v = f32::from_le_bytes([b0, b1, b2, b3]);
                if !v.is_finite() {
                    return Err(Error::invalid_mode(format!(
                        "non-finite F32 value in '{module_key}.{role}'"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn decode_tensor_to_f32(bytes: &[u8], dtype: SafetensorsDtype) -> Result<Vec<f32>> {
    match dtype {
        SafetensorsDtype::BF16 => {
            let (chunks, rem) = bytes.as_chunks::<2>();
            if !rem.is_empty() {
                return Err(Error::invalid_mode("unaligned BF16 tensor buffer"));
            }
            Ok(chunks
                .iter()
                .map(|&[lo, hi]| bf16_to_f32(u16::from_le_bytes([lo, hi])))
                .collect())
        }
        SafetensorsDtype::F16 => {
            let (chunks, rem) = bytes.as_chunks::<2>();
            if !rem.is_empty() {
                return Err(Error::invalid_mode("unaligned F16 tensor buffer"));
            }
            Ok(chunks
                .iter()
                .map(|&[lo, hi]| f16_to_f32(u16::from_le_bytes([lo, hi])))
                .collect())
        }
        SafetensorsDtype::F32 => {
            let (chunks, rem) = bytes.as_chunks::<4>();
            if !rem.is_empty() {
                return Err(Error::invalid_mode("unaligned F32 tensor buffer"));
            }
            Ok(chunks
                .iter()
                .map(|&[b0, b1, b2, b3]| f32::from_le_bytes([b0, b1, b2, b3]))
                .collect())
        }
    }
}

fn encode_f32_to_tensor(vals: &[f32], dtype: SafetensorsDtype) -> Vec<u8> {
    match dtype {
        SafetensorsDtype::BF16 => {
            let mut out = Vec::with_capacity(vals.len() * 2);
            for &v in vals {
                out.extend_from_slice(&f32_to_bf16(v).to_le_bytes());
            }
            out
        }
        SafetensorsDtype::F16 => {
            let mut out = Vec::with_capacity(vals.len() * 2);
            for &v in vals {
                out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
            }
            out
        }
        SafetensorsDtype::F32 => {
            let mut out = Vec::with_capacity(vals.len() * 4);
            for &v in vals {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out
        }
    }
}

/// Exact IEEE-754 `bfloat16` -> `f32`.
#[inline]
pub fn bf16_to_f32(bits: u16) -> f32 {
    f32::from_bits(u32::from(bits) << 16)
}

/// Exact IEEE-754 `f32` -> `bfloat16` with round-to-nearest-even (matching PyTorch `to(torch.bfloat16)`).
#[inline]
pub fn f32_to_bf16(val: f32) -> u16 {
    let b = val.to_bits();
    if val.is_nan() {
        return ((b >> 16) as u16) | 0x0040;
    }
    let lsb = (b >> 16) & 1;
    let rounding_bias = 0x7fff_u32.wrapping_add(lsb);
    (b.wrapping_add(rounding_bias) >> 16) as u16
}

/// Exact IEEE-754 `binary16` (`FP16`) -> `f32` (handles zero, subnormals, normals, Inf, NaN).
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1f);
    let mant = u32::from(bits & 0x03ff);

    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        // Normalize FP16 subnormal: value = (-1)^s * 2^-14 * (mant / 1024)
        let mut m = mant;
        let mut e = 127_i32 - 14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        let m_norm = (m & 0x03ff) << 13;
        return f32::from_bits(sign | ((e as u32) << 23) | m_norm);
    }
    if exp == 0x1f {
        // Inf or quiet NaN
        let m_out = if mant == 0 {
            0
        } else {
            (mant << 13) | 0x0040_0000
        };
        return f32::from_bits(sign | 0x7f80_0000 | m_out);
    }
    let e_out = (exp + (127 - 15)) << 23;
    f32::from_bits(sign | e_out | (mant << 13))
}

/// Exact IEEE-754 `f32` -> `binary16` (`FP16`) with round-to-nearest-even and subnormal support.
#[inline]
pub fn f32_to_f16(val: f32) -> u16 {
    let b = val.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let mant = b & 0x007f_ffff;

    if exp == 0xff {
        if mant == 0 {
            return sign | 0x7c00;
        }
        return sign | 0x7e00 | ((mant >> 13) as u16 & 0x03ff);
    }

    let unbiased = exp - 127 + 15;
    if unbiased >= 0x1f {
        // Overflow -> signed Inf
        return sign | 0x7c00;
    }
    if unbiased <= 0 {
        if unbiased < -10 {
            return sign;
        }
        // Subnormal FP16 with round-to-nearest-even
        let full_mant = mant | 0x0080_0000;
        let shift = (14 - unbiased) as u32; // 14..=24
        let half_way = 1_u32 << (shift - 1);
        let mask = (1_u32 << shift) - 1;
        let rem = full_mant & mask;
        let mut sub = full_mant >> shift;
        if rem > half_way || (rem == half_way && (sub & 1) == 1) {
            sub += 1;
        }
        return sign | (sub as u16);
    }

    // Normal FP16: round lower 13 bits of 23-bit mantissa via RTNE
    let lsb = (mant >> 13) & 1;
    let rounded = mant + 0x0fff + lsb;
    if rounded >= 0x0080_0000 {
        // Mantissa carry into exponent
        let next_exp = unbiased + 1;
        if next_exp >= 0x1f {
            return sign | 0x7c00;
        }
        return sign | ((next_exp as u16) << 10);
    }
    sign | ((unbiased as u16) << 10) | ((rounded >> 13) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_safetensors(
        path: &Path,
        meta: &BTreeMap<String, String>,
        tensors: &[(&str, SafetensorsDtype, Vec<usize>, Vec<f32>)],
    ) {
        let out: Vec<OutTensor> = tensors
            .iter()
            .map(|(name, dtype, shape, vals)| OutTensor {
                name: (*name).to_string(),
                dtype: *dtype,
                shape: shape.clone(),
                bytes: encode_f32_to_tensor(vals, *dtype),
            })
            .collect();
        write_safetensors_atomic(path, meta, &out).expect("write test safetensors");
    }

    #[test]
    fn canonical_inventory_has_exact_208_h3_targets() {
        let keys = canonical_h3_keys();
        assert_eq!(keys.len(), 208);
        assert_eq!(keys[0], "diffusion_model.blocks.0.attn.qkv_proj");
        assert_eq!(keys[199], "diffusion_model.blocks.49.mlp.fc2");
        assert_eq!(
            keys[200],
            "diffusion_model.token_refiner.blocks.0.attn.qkv_proj"
        );
        assert_eq!(keys[207], "diffusion_model.token_refiner.blocks.1.mlp.fc2");
    }

    #[test]
    fn bf16_and_f16_round_to_nearest_even_invariants() {
        assert_eq!(bf16_to_f32(f32_to_bf16(0.0)), 0.0);
        assert!((bf16_to_f32(f32_to_bf16(-1.5)) - (-1.5)).abs() < 1e-6);
        assert!(bf16_to_f32(f32_to_bf16(f32::NAN)).is_nan());

        // Exact tie-breaking on BF16: 1.0 (0x3f80_0000, even lsb=0) + half-ulp (0x0000_8000) rounds to even 0x3f80
        let even_tie = f32::from_bits(0x3f80_8000);
        assert_eq!(f32_to_bf16(even_tie), 0x3f80);
        // Odd lsb=1 (0x3f81_0000) + half-ulp (0x0000_8000) rounds up to even 0x3f82
        let odd_tie = f32::from_bits(0x3f81_8000);
        assert_eq!(f32_to_bf16(odd_tie), 0x3f82);

        // FP16 normals, subnormals, overflow
        assert_eq!(f16_to_f32(f32_to_f16(1.0)), 1.0);
        assert_eq!(f16_to_f32(f32_to_f16(-2.5)), -2.5);
        let sub = 2.0_f32.powi(-16);
        assert!((f16_to_f32(f32_to_f16(sub)) - sub).abs() < 1e-7);
        assert!(f16_to_f32(f32_to_f16(100_000.0)).is_infinite());
    }

    #[test]
    fn canonicalizes_comfy_kohya_and_peft_aliases_and_rejects_unmapped_keys() {
        let dir = tempfile::tempdir().unwrap();
        let valid_path = dir.path().join("mixed_aliases.safetensors");
        write_test_safetensors(
            &valid_path,
            &BTreeMap::new(),
            &[
                // Bare H3 key
                (
                    "blocks.0.attn.qkv_proj.lora_B.weight",
                    SafetensorsDtype::BF16,
                    vec![4, 2],
                    vec![1.0; 8],
                ),
                (
                    "blocks.0.attn.qkv_proj.lora_A.weight",
                    SafetensorsDtype::BF16,
                    vec![2, 3],
                    vec![0.5; 6],
                ),
                // Kohya underscore key
                (
                    "lora_unet_blocks_25_mlp_fc1.lora_up.weight",
                    SafetensorsDtype::F16,
                    vec![4, 2],
                    vec![1.0; 8],
                ),
                (
                    "lora_unet_blocks_25_mlp_fc1.lora_down.weight",
                    SafetensorsDtype::F16,
                    vec![2, 3],
                    vec![0.25; 6],
                ),
                (
                    "lora_unet_blocks_25_mlp_fc1.alpha",
                    SafetensorsDtype::F32,
                    vec![],
                    vec![4.0],
                ),
                // PEFT wrapped token_refiner key
                (
                    "base_model.model.token_refiner.blocks.1.mlp.fc2.lora_B.default.weight",
                    SafetensorsDtype::F32,
                    vec![4, 1],
                    vec![2.0; 4],
                ),
                (
                    "base_model.model.token_refiner.blocks.1.mlp.fc2.lora_A.default.weight",
                    SafetensorsDtype::F32,
                    vec![1, 3],
                    vec![0.5; 3],
                ),
            ],
        );

        let info = inspect_h3_lora(&valid_path).expect("inspect mixed aliases");
        assert_eq!(info.module_count, 3);
        assert_eq!(info.main_block_modules, 2);
        assert_eq!(info.refiner_modules, 1);
        assert_eq!(info.alpha_convention, H3AlphaConvention::Mixed);
        assert_eq!(info.ranks, vec![1, 2]);

        // Unmapped non-linear norm tensor MUST be rejected
        let bad_path = dir.path().join("unmapped.safetensors");
        write_test_safetensors(
            &bad_path,
            &BTreeMap::new(),
            &[
                (
                    "blocks.0.attn.qkv_proj.lora_B.weight",
                    SafetensorsDtype::F32,
                    vec![4, 2],
                    vec![1.0; 8],
                ),
                (
                    "blocks.0.attn.qkv_proj.lora_A.weight",
                    SafetensorsDtype::F32,
                    vec![2, 3],
                    vec![1.0; 6],
                ),
                (
                    "blocks.0.norm1.weight",
                    SafetensorsDtype::F32,
                    vec![4],
                    vec![1.0; 4],
                ),
            ],
        );
        let err = inspect_h3_lora(&bad_path).unwrap_err().to_string();
        assert!(err.contains("unmapped"), "unexpected error: {err}");
    }

    #[test]
    fn selective_export_scales_lora_b_drops_zeros_and_preserves_alpha_convention() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.safetensors");
        let dst = dir.path().join("late_mlp.safetensors");

        write_test_safetensors(
            &src,
            &BTreeMap::from([("author".into(), "castor".into())]),
            &[
                // Early block 0 (should be pruned by LateMlpRefiner!)
                (
                    "diffusion_model.blocks.0.attn.qkv_proj.lora_B.weight",
                    SafetensorsDtype::F32,
                    vec![2, 2],
                    vec![1.0, 2.0, 3.0, 4.0],
                ),
                (
                    "diffusion_model.blocks.0.attn.qkv_proj.lora_A.weight",
                    SafetensorsDtype::F32,
                    vec![2, 2],
                    vec![0.5, 0.25, -0.5, 0.75],
                ),
                // Late MLP block 30 (should be kept and scaled by 0.6!)
                (
                    "diffusion_model.blocks.30.mlp.fc1.lora_B.weight",
                    SafetensorsDtype::F32,
                    vec![2, 2],
                    vec![10.0, -5.0, 2.0, 4.0],
                ),
                (
                    "diffusion_model.blocks.30.mlp.fc1.lora_A.weight",
                    SafetensorsDtype::F32,
                    vec![2, 2],
                    vec![1.0, 0.0, 0.0, 1.0],
                ),
                (
                    "diffusion_model.blocks.30.mlp.fc1.alpha",
                    SafetensorsDtype::F32,
                    vec![],
                    vec![8.0],
                ),
            ],
        );

        let report = export_selective_lora(&H3LoraExportRequest {
            source_path: src.clone(),
            output_path: dst.clone(),
            strength: 0.6,
            preset: Some(H3LoraPreset::LateMlpRefiner),
            selection: None,
            recipe: None,
            base_schedule: None,
            overwrite: false,
        })
        .expect("export_selective_lora");

        assert_eq!(report.exported_modules, 1);
        assert_eq!(report.omitted_modules, 1);
        assert_eq!(report.alpha_present_modules, 1);
        assert_eq!(report.alpha_absent_modules, 0);

        let loaded = load_h3_lora_file(&dst).expect("reload exported");
        assert_eq!(loaded.adapters.len(), 1);
        assert_eq!(
            loaded
                .metadata
                .get("h3_selective_lora_format")
                .map(String::as_str),
            Some("static_export_v1")
        );
        let ad = loaded
            .adapters
            .get("diffusion_model.blocks.30.mlp.fc1")
            .unwrap();
        let up = decode_tensor_to_f32(&ad.up_bytes, ad.up_dtype).unwrap();
        assert!((up[0] - 6.0).abs() < 1e-5);
        assert!((up[1] - (-3.0)).abs() < 1e-5);
        // Alpha preserved intact (not folded!)
        assert_eq!(ad.alpha.unwrap().0, 8.0);
    }

    #[test]
    fn additive_compose_matches_exact_sequential_delta_across_mixed_alpha_and_dtypes() {
        let dir = tempfile::tempdir().unwrap();
        let lora1 = dir.path().join("alpha_absent_bf16.safetensors");
        let lora2 = dir.path().join("alpha_present_f16.safetensors");
        let out = dir.path().join("composed.safetensors");

        // Module: out=2, in=3
        // LoRA 1: rank=2, BF16, NO alpha (native scale s_1 = 1.0), strength c_1 = 0.5
        let b1 = vec![1.0_f32, -2.0, 0.5, 1.5]; // [2, 2]
        let a1 = vec![1.0_f32, 0.0, -1.0, 0.5, 2.0, 0.25]; // [2, 3]
        write_test_safetensors(
            &lora1,
            &BTreeMap::new(),
            &[
                (
                    "blocks.10.attn.out_proj.lora_B.weight",
                    SafetensorsDtype::BF16,
                    vec![2, 2],
                    b1.clone(),
                ),
                (
                    "blocks.10.attn.out_proj.lora_A.weight",
                    SafetensorsDtype::BF16,
                    vec![2, 3],
                    a1.clone(),
                ),
            ],
        );

        // LoRA 2: rank=1, F16, WITH alpha=0.5 -> s_2 = 0.5 / 1 = 0.5, strength c_2 = 0.8 -> total_scale = 0.4
        let b2 = vec![2.0_f32, -1.0]; // [2, 1]
        let a2 = vec![-0.5_f32, 1.0, 1.5]; // [1, 3]
        write_test_safetensors(
            &lora2,
            &BTreeMap::new(),
            &[
                (
                    "blocks.10.attn.out_proj.lora_B.weight",
                    SafetensorsDtype::F16,
                    vec![2, 1],
                    b2.clone(),
                ),
                (
                    "blocks.10.attn.out_proj.lora_A.weight",
                    SafetensorsDtype::F16,
                    vec![1, 3],
                    a2.clone(),
                ),
                (
                    "blocks.10.attn.out_proj.alpha",
                    SafetensorsDtype::F32,
                    vec![],
                    vec![0.5],
                ),
            ],
        );

        let rep = compose_h3_loras(&H3LoraComposeRequest {
            inputs: vec![
                H3LoraComposeInput {
                    source_path: lora1,
                    strength: 0.5,
                    preset: None,
                    selection: None,
                    recipe: None,
                },
                H3LoraComposeInput {
                    source_path: lora2,
                    strength: 0.8,
                    preset: None,
                    selection: None,
                    recipe: None,
                },
            ],
            output_path: out.clone(),
            output_dtype: None,
            overwrite: false,
        })
        .expect("compose_h3_loras");

        assert_eq!(rep.exported_modules, 1);
        assert_eq!(rep.max_composed_rank, 3);

        let loaded = load_h3_lora_file(&out).expect("load composed");
        let ad = loaded
            .adapters
            .get("diffusion_model.blocks.10.attn.out_proj")
            .unwrap();
        // BF16 ⊔ F16 promotes to F32!
        assert_eq!(ad.up_dtype, SafetensorsDtype::F32);
        assert_eq!(ad.down_dtype, SafetensorsDtype::F32);
        assert!(ad.alpha.is_none(), "composed LoRA must omit .alpha");

        let b_comp = decode_tensor_to_f32(&ad.up_bytes, ad.up_dtype).unwrap(); // [2, 3]
        let a_comp = decode_tensor_to_f32(&ad.down_bytes, ad.down_dtype).unwrap(); // [3, 3]

        let matmul = |b: &[f32], a: &[f32], out_f: usize, r: usize, in_f: usize| -> Vec<f32> {
            let mut m = vec![0.0_f32; out_f * in_f];
            for i in 0..out_f {
                for j in 0..in_f {
                    let mut sum = 0.0_f32;
                    for k in 0..r {
                        sum += b[i * r + k] * a[k * in_f + j];
                    }
                    m[i * in_f + j] = sum;
                }
            }
            m
        };

        let d1 = matmul(&b1, &a1, 2, 2, 3);
        let d2 = matmul(&b2, &a2, 2, 1, 3);
        let d_comp = matmul(&b_comp, &a_comp, 2, 3, 3);

        for idx in 0..6 {
            let expected = 0.5 * 1.0 * d1[idx] + 0.8 * 0.5 * d2[idx];
            assert!(
                (d_comp[idx] - expected).abs() < 1e-5,
                "mismatch at {idx}: got {} vs expected {expected}",
                d_comp[idx]
            );
        }
    }

    #[test]
    fn recipe_json_strict_parser_and_confined_filename_guards() {
        assert!(parse_h3_lora_recipe_json(r#"{"version": 1, "default_multiplier": 0.5}"#).is_ok());
        // Reject float version 1.0, boolean version, and unknown top-level keys
        assert!(parse_h3_lora_recipe_json(r#"{"version": 1.0}"#).is_err());
        assert!(parse_h3_lora_recipe_json(r#"{"version": 1, "extra": 1}"#).is_err());

        assert!(validate_safe_lora_filename("late_mlp_2k.safetensors").is_ok());
        assert!(validate_safe_lora_filename("../escape.safetensors").is_err());
        assert!(validate_safe_lora_filename("/etc/passwd.safetensors").is_err());
        assert!(validate_safe_lora_filename(".hidden.safetensors").is_err());
        assert!(validate_safe_lora_filename("not_safetensors.bin").is_err());
    }
}
