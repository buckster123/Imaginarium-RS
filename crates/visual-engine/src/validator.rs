//! Self-healing `naga 30` WGSL parser & validator with line/column diagnostics
//! mapped cleanly back onto agent-authored shader line numbers.

use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde::{Deserialize, Serialize};
use visual_core::{extract_wgsl_manifest, VisualManifest};

use crate::uniforms::assemble_wgsl;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgslDiagnostic {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WgslValidationResult {
    pub compiled: bool,
    pub entry_point: String,
    pub manifest: VisualManifest,
    pub diagnostics: Vec<WgslDiagnostic>,
}

/// Validate agent-authored WGSL via `naga 30` (both parse and semantic validation)
/// and verify that the requested fragment `entry_point` exists.
pub fn validate_wgsl(user_code: &str, entry_point: &str) -> WgslValidationResult {
    let manifest = extract_wgsl_manifest(user_code);
    let (full_src, prelude_lines) = assemble_wgsl(user_code);

    let module = match naga::front::wgsl::parse_str(&full_src) {
        Ok(m) => m,
        Err(err) => {
            let (line, col) = err
                .location(&full_src)
                .map(|loc| {
                    let raw_line = loc.line_number as usize;
                    let adj_line = raw_line.saturating_sub(prelude_lines).max(1);
                    (adj_line, loc.line_position as usize)
                })
                .unwrap_or((1, 1));
            return WgslValidationResult {
                compiled: false,
                entry_point: entry_point.to_string(),
                manifest,
                diagnostics: vec![WgslDiagnostic {
                    line,
                    col,
                    message: err.message().to_string(),
                }],
            };
        }
    };

    // Semantic validation via naga Validator
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::default());
    if let Err(err) = validator.validate(&module) {
        let mut line = 1usize;
        let mut col = 1usize;
        if let Some((span, _)) = err.spans().next() {
            let loc = span.location(&full_src);
            line = (loc.line_number as usize)
                .saturating_sub(prelude_lines)
                .max(1);
            col = loc.line_position as usize;
        }
        return WgslValidationResult {
            compiled: false,
            entry_point: entry_point.to_string(),
            manifest,
            diagnostics: vec![WgslDiagnostic {
                line,
                col,
                message: err.emit_to_string(&full_src),
            }],
        };
    }

    // Confirm fragment entry point exists
    let has_fs = module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Fragment && ep.name == entry_point);
    if !has_fs {
        return WgslValidationResult {
            compiled: false,
            entry_point: entry_point.to_string(),
            manifest,
            diagnostics: vec![WgslDiagnostic {
                line: 1,
                col: 1,
                message: format!(
                    "missing @fragment entry point '{entry_point}' (declare `@fragment fn {entry_point}(in: VsOut) -> @location(0) vec4<f32>`)"
                ),
            }],
        };
    }

    WgslValidationResult {
        compiled: true,
        entry_point: entry_point.to_string(),
        manifest,
        diagnostics: Vec::new(),
    }
}
