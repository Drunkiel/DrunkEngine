use std::{
    fmt,
    path::{Path, PathBuf},
};

use ab_glyph::FontArc;
use serde::{Deserialize, Serialize};

use crate::AssetId;

/// The fonts of the engine.
pub const INTER: AssetId = 0;
pub const INTER_BOLD: AssetId = 1;

/// Inter, which is used unless a text has another font.
pub const DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.otf");
/// For names and headers in the editor.
pub const DEFAULT_FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.otf");

/// Import settings of a font. Fonts are referred to by their ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    /// For bold text. Without one, letters are made thicker.
    pub bold: Option<AssetId>,
    /// For italic text. Without one, letters are tilted.
    pub italic: Option<AssetId>,
    /// Fonts for letters that this one lacks, in this order.
    pub fallbacks: Vec<AssetId>,
}

/// A TrueType or OpenType font.
#[derive(Clone)]
pub struct FontAsset {
    pub id: AssetId,
    /// The file name without its extension.
    pub name: String,
    pub font: FontArc,
    pub settings: FontSettings,
    path: Option<PathBuf>,
}

impl fmt::Debug for FontAsset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontAsset")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl FontAsset {
    pub(crate) fn new(
        id: AssetId,
        path: &Path,
        data: Vec<u8>,
        settings: FontSettings,
    ) -> Result<Self, String> {
        let font = FontArc::try_from_vec(data).map_err(|error| error.to_string())?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        Ok(Self {
            id,
            name: name.into_owned(),
            font,
            settings,
            path: Some(path.to_owned()),
        })
    }

    /// The file. `None` for fonts of the engine.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn builtin() -> impl Iterator<Item = Self> {
        let fonts = [
            (INTER, "Inter", DEFAULT_FONT, Some(INTER_BOLD)),
            (INTER_BOLD, "Inter SemiBold", DEFAULT_FONT_BOLD, None),
        ];
        fonts.into_iter().filter_map(|(id, name, data, bold)| {
            Some(Self {
                id,
                name: name.to_owned(),
                font: FontArc::try_from_slice(data).ok()?,
                settings: FontSettings {
                    bold,
                    ..Default::default()
                },
                path: None,
            })
        })
    }
}
