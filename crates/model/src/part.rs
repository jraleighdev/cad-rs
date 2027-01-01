//! The versioned part document: what a `.cadrs` file holds.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sketch::{Sketch, SketchData};
use crate::units::Unit;

pub const PART_VERSION: u32 = 1;

/// A named number on the part that dimensions can bind to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: f64,
    /// A unitless count ("4 ul") rather than a length in the part's
    /// unit; the equations slice consumes this.
    #[serde(default)]
    pub unitless: bool,
    /// The row's own unit; `None` follows the part's default. Kept
    /// alongside `unitless` (which keeps winning as "ul") so old files
    /// load untouched.
    #[serde(default)]
    pub unit: Option<crate::units::Unit>,
}

/// The single view of a variable's unit the app (and later the
/// equations slice) matches on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VarUnit {
    /// Follows the part's default unit.
    Default,
    /// Pinned to one length unit.
    Length(crate::units::Unit),
    /// A unitless count.
    Count,
}

impl Variable {
    pub fn resolved_unit(&self) -> VarUnit {
        if self.unitless {
            VarUnit::Count
        } else {
            match self.unit {
                Some(u) => VarUnit::Length(u),
                None => VarUnit::Default,
            }
        }
    }
}

/// A saved part: version header, name, and its features' sketches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    #[serde(rename = "cadrs_version")]
    pub version: u32,
    pub name: String,
    pub features: Vec<PartFeature>,
    /// Named numbers dimensions bind to. Kept in declaration order;
    /// names are unique (enforced by the app's create/rename paths).
    #[serde(default)]
    pub variables: Vec<Variable>,
    /// The part's default measurement unit; values are stored in mm
    /// regardless — this scales entry and display only.
    #[serde(default)]
    pub unit: Unit,
}

/// One feature in the tree; a slice is one feature holding one sketch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartFeature {
    pub name: String,
    pub sketches: Vec<SketchData>,
}

#[derive(Debug)]
pub enum PartFileError {
    Io(std::io::Error),
    Json(serde_json::Error),
    UnsupportedVersion(u32),
    /// A reference in the file doesn't resolve (naming what).
    Invalid(String),
}

impl fmt::Display for PartFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PartFileError::Io(e) => write!(f, "part file I/O error: {e}"),
            PartFileError::Json(e) => write!(f, "part file is not valid JSON: {e}"),
            PartFileError::UnsupportedVersion(v) => {
                write!(f, "unsupported part file version {v} (this build reads {PART_VERSION})")
            }
            PartFileError::Invalid(msg) => write!(f, "invalid part file: {msg}"),
        }
    }
}

impl std::error::Error for PartFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PartFileError::Io(e) => Some(e),
            PartFileError::Json(e) => Some(e),
            PartFileError::UnsupportedVersion(_) | PartFileError::Invalid(_) => None,
        }
    }
}

impl Part {
    /// A part whose one feature holds `sketch`.
    pub fn from_sketch(name: &str, sketch: &Sketch) -> Part {
        Part {
            version: PART_VERSION,
            name: name.to_string(),
            features: vec![PartFeature {
                name: "Feature 1".to_string(),
                sketches: vec![SketchData::from(sketch)],
            }],
            variables: Vec::new(),
            unit: Unit::default(),
        }
    }

    /// The first sketch of the first feature, as a live `Sketch`.
    pub fn into_first_sketch(self) -> Option<Sketch> {
        let feature = self.features.into_iter().next()?;
        feature.sketches.into_iter().next().map(Sketch::from)
    }

    /// Pretty JSON, 2-space, fixed field order (struct order).
    pub fn save(&self, path: &Path) -> Result<(), PartFileError> {
        let json = serde_json::to_string_pretty(self).map_err(PartFileError::Json)?;
        std::fs::write(path, json).map_err(PartFileError::Io)
    }

    /// Load, version-check, then validate every reference at the
    /// boundary — a file that fails either returns an error, never a
    /// half-built part.
    pub fn load(path: &Path) -> Result<Part, PartFileError> {
        let text = std::fs::read_to_string(path).map_err(PartFileError::Io)?;
        // Peek the version before struct parse: a drifted newer file
        // reports its version, not a misleading field error. A missing
        // header reports version 0.
        let value: serde_json::Value = serde_json::from_str(&text).map_err(PartFileError::Json)?;
        let version = value.get("cadrs_version").and_then(|v| v.as_u64()).unwrap_or(0);
        if version != PART_VERSION as u64 {
            return Err(PartFileError::UnsupportedVersion(version as u32));
        }
        let part: Part = serde_json::from_value(value).map_err(PartFileError::Json)?;
        part.validate()?;
        Ok(part)
    }

    /// Reference-integrity check over every feature sketch; pure.
    pub fn validate(&self) -> Result<(), PartFileError> {
        let names: std::collections::HashSet<&str> =
            self.variables.iter().map(|v| v.name.as_str()).collect();
        for feature in &self.features {
            for sk in &feature.sketches {
                sk.validate().map_err(PartFileError::Invalid)?;
                for c in &sk.constraints {
                    let bound = match c {
                        crate::sketch::SketchConstraint::Distance { var: Some(n), .. }
                        | crate::sketch::SketchConstraint::Diameter { var: Some(n), .. } => n,
                        _ => continue,
                    };
                    if !names.contains(bound.as_str()) {
                        return Err(PartFileError::Invalid(format!(
                            "dimension bound to unknown variable '{bound}'"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}
