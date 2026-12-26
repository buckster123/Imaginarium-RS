//! Pure-Rust WGSL `@param(...)` annotation extractor.
//!
//! Agents annotate live WGSL shaders with lightweight comment directives:
//! ```wgsl
//! // @param(fold_scale, 0.2, 4.0, 1.4, "Fold Scale")
//! // @param(glow_intensity, 0.0, 3.0, 1.2)
//! ```
//! This parser extracts those annotations into a `VisualManifest` with zero GPU
//! dependencies so MCP schemas, CLI docs, and Vue slider racks stay synchronized.

use crate::model::{VisualManifest, VisualParamKind, VisualParamSpec};

/// Parse `// @param(name, min, max, default [, "Label"])` directives from WGSL source.
pub fn extract_wgsl_manifest(wgsl_source: &str) -> VisualManifest {
    let mut params = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    for raw_line in wgsl_source.lines() {
        let trimmed = raw_line.trim();
        let Some(after_comment) = trimmed.strip_prefix("//") else {
            continue;
        };
        let rest = after_comment.trim();
        let Some(inner) = rest
            .strip_prefix("@param(")
            .and_then(|s| s.strip_suffix(')'))
        else {
            continue;
        };
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() < 4 {
            continue;
        }
        let name = parts[0].trim_matches('"').trim_matches('\'');
        if name.is_empty()
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || !seen.insert(name.to_string())
        {
            continue;
        }
        let Ok(min) = parts[1].parse::<f32>() else {
            continue;
        };
        let Ok(max) = parts[2].parse::<f32>() else {
            continue;
        };
        let Ok(default) = parts[3].parse::<f32>() else {
            continue;
        };
        if !min.is_finite() || !max.is_finite() || !default.is_finite() {
            seen.remove(name);
            continue;
        }
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        let label = parts
            .get(4)
            .map(|s| s.trim_matches('"').trim_matches('\'').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| title_case_ident(name));

        params.push(VisualParamSpec {
            name: name.to_string(),
            label,
            kind: VisualParamKind::Float,
            min: lo,
            max: hi,
            default: default.clamp(lo, hi),
        });
    }

    VisualManifest { params }
}

fn title_case_ident(s: &str) -> String {
    s.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
