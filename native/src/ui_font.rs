//! Shared desktop UI font source. Font files are resolved once, never in a frame.
use ab_glyph::Font;
use std::sync::OnceLock;
pub fn bytes() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| {
        [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
            "C:/Windows/Fonts/arial.ttf",
        ]
        .into_iter()
        .find_map(|p| {
            let bytes = std::fs::read(p).ok()?;
            let font = ab_glyph::FontArc::try_from_vec(bytes.clone()).ok()?;
            (font.glyph_id('Я').0 != 0 && font.glyph_id('ж').0 != 0).then_some(bytes)
        })
        .unwrap_or_else(|| include_bytes!("../../engine-data/ui/Cantarell-Regular.ttf").to_vec())
    })
}
