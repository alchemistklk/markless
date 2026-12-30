//! Resolve local faces once. The terminal still owns the text grid and point size.
use std::path::PathBuf;
use std::sync::OnceLock;
use typst::foundations::Bytes;
use typst::text::Font;

fn pingfang() -> Option<(PathBuf, u32)> {
    // macOS moves PingFang between versioned MobileAsset folders.
    let tool = ["/opt/homebrew/bin/fc-match", "/usr/local/bin/fc-match"]
        .into_iter()
        .find(|p| std::path::Path::new(p).is_file())?;
    // The braces are part of fontconfig’s pattern language.
    #[allow(clippy::literal_string_with_formatting_args)]
    let output = std::process::Command::new(tool)
        .args([
            "-f",
            "%{file}\\n%{index}\\n%{family[0]}",
            "PingFang SC:style=Regular",
        ])
        .output()
        .ok()?;
    let data = std::str::from_utf8(&output.stdout).ok()?;
    let mut lines = data.lines();
    let file = PathBuf::from(lines.next()?);
    let index = lines.next()?.parse().ok()?;
    (output.status.success() && file.is_absolute() && lines.next()? == "PingFang SC")
        .then_some((file, index))
}

pub fn cjk() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        let (path, index) = if let Some(path) = std::env::var_os("MARKLESS_CJK_FONT") {
            (
                PathBuf::from(path),
                std::env::var("MARKLESS_CJK_INDEX")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0),
            )
        } else if cfg!(target_os = "macos") {
            pingfang().unwrap_or_else(|| {
                (
                    PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
                    0,
                )
            })
        } else {
            return None;
        };
        let face = Font::new(Bytes::new(std::fs::read(path).ok()?), index)?;
        face.ttf().glyph_index('中')?;
        Some(face)
    })
    .as_ref()
}

pub fn mono() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        let path = std::env::var_os("MARKLESS_MONO_FONT")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::home_dir()
                    .map(|home| home.join("Library/Fonts/JetBrainsMonoNerdFontMono-Regular.ttf"))
            })?;
        Font::new(Bytes::new(std::fs::read(path).ok()?), 0)
    })
    .as_ref()
}
