use std::fmt;

use ab_glyph::FontArc;

use crate::AssetId;

/// Inter, which is used unless a text has another font.
pub const DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.otf");
/// For names and headers in the editor.
pub const DEFAULT_FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.otf");

/// A TrueType or OpenType font.
pub struct FontAsset {
    pub id: AssetId,
    /// The file name without its extension.
    pub name: String,
    pub font: FontArc,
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
    pub(crate) fn new(id: AssetId, name: String, data: Vec<u8>) -> Result<Self, String> {
        let font = FontArc::try_from_vec(data).map_err(|error| error.to_string())?;
        Ok(Self { id, name, font })
    }

    pub(crate) fn builtin() -> Option<Self> {
        let font = FontArc::try_from_slice(DEFAULT_FONT).ok()?;
        Some(Self {
            id: 0,
            name: "Inter".to_owned(),
            font,
        })
    }
}
