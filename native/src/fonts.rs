//! Load installed fonts at runtime. No font files ship with AirWind.
use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;

const BODY: &[&str] = &["malgun.ttf", "segoeui.ttf", "arial.ttf", "tahoma.ttf"];

fn directory() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

pub fn overlay_path() -> Result<String, String> {
    let dir = directory();
    let path = BODY
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
        .ok_or_else(|| "No supported Windows font found".to_owned())?;
    Ok(path
        .to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:"))
}

pub fn definitions() -> FontDefinitions {
    let dir = directory();
    let mut fonts = FontDefinitions::empty();
    for (family, first) in [
        (FontFamily::Proportional, None),
        (FontFamily::Monospace, Some("consola.ttf")),
        (FontFamily::Name("bold".into()), Some("malgunbd.ttf")),
    ] {
        let mut names = Vec::new();
        for name in first
            .into_iter()
            .chain(BODY.iter().copied())
            .chain(["seguisym.ttf", "seguiemj.ttf"])
        {
            if !fonts.font_data.contains_key(name) {
                let Ok(bytes) = std::fs::read(dir.join(name)) else {
                    continue;
                };
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
            }
            names.push(name.to_owned());
        }
        fonts.families.insert(family, names);
    }
    fonts
}
