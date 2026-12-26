//! Pure-Rust MiniMax H3 & Open-Video `Video-Forge` subsystem.
//!
//! Zero ComfyUI, zero Python:
//! - [`h3_lora`]: Pure-Rust `.safetensors` H3 LoRA inspector, 208-target block/projection
//!   surgeon (`export_selective_lora`), and additive rank-growing multi-LoRA composer
//!   (`compose_h3_loras`) with confined `{IMAGINARIUM_HOME}/loras/` storage.
//!
//! Attribution:
//! Portions of the MiniMax H3 208-target LoRA key canonicalization, per-module recipe contract,
//! and alpha-absent additive rank composition algorithms are clean-room Rust ports adapted from
//! `ComfyUI-MiniMaxH3-Experiment` (`Copyright (c) 2026 kentskooking`, MIT License).

pub mod h3_lora;

pub use h3_lora::{
    canonical_h3_keys, compose_h3_loras, export_selective_lora, inspect_h3_lora,
    list_confined_loras, parse_h3_lora_recipe_json, resolve_confined_lora_path,
    resolve_remote_vllm_lora_path, validate_safe_lora_filename, H3AlphaConvention,
    H3BlockSelection, H3LoraComposeInput, H3LoraComposeReport, H3LoraComposeRequest,
    H3LoraExportReport, H3LoraExportRequest, H3LoraFileEntry, H3LoraInspection, H3LoraModuleInfo,
    H3LoraPreset, H3LoraRecipe, SafetensorsDtype, H3_CANONICAL_MODULE_COUNT, H3_LINEAR_SUFFIXES,
    H3_MAIN_BLOCKS, H3_REFINER_BLOCKS,
};
