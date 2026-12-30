//! The versioned part document: what a `.cadrs` file holds.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sketch::{Sketch, SketchData};

pub const PART_VERSION: u32 = 1;

/// A named number on the part that dimensions can bind to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: f64,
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
}

impl fmt::Display for PartFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PartFileError::Io(e) => write!(f, "part file I/O error: {e}"),
            PartFileError::Json(e) => write!(f, "part file is not valid JSON: {e}"),
            PartFileError::UnsupportedVersion(v) => {
                write!(f, "unsupported part file version {v} (this build reads {PART_VERSION})")
            }
        }
    }
}

impl std::error::Error for PartFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PartFileError::Io(e) => Some(e),
            PartFileError::Json(e) => Some(e),
            PartFileError::UnsupportedVersion(_) => None,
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

    /// Load and version-check; unknown fields are tolerated (serde default).
    pub fn load(path: &Path) -> Result<Part, PartFileError> {
        let text = std::fs::read_to_string(path).map_err(PartFileError::Io)?;
        let part: Part = serde_json::from_str(&text).map_err(PartFileError::Json)?;
        if part.version != PART_VERSION {
            return Err(PartFileError::UnsupportedVersion(part.version));
        }
        Ok(part)
    }
}
