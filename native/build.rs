use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::FilterType,
};
use std::{fs::File, path::PathBuf};

fn main() {
    // Draw the icon from simple shapes so the source build needs no artwork.
    let image = image::RgbaImage::from_fn(512, 512, |x, y| {
        let x = x as i32;
        let y = y as i32;
        let dark = image::Rgba([10, 15, 18, 255]);
        let mint = image::Rgba([95, 248, 193, 255]);
        let dx = ((x - 256).abs() - 138).max(0);
        let dy = ((y - 256).abs() - 138).max(0);
        if dx * dx + dy * dy > 112 * 112 {
            return image::Rgba([0, 0, 0, 0]);
        }
        // Rounded wind trails curling above and below the wordmark baseline.
        for (left, cx, cy, sign) in [(100, 260, 132, 1), (68, 380, 205, 1), (122, 282, 379, -1)] {
            let dy = (y - cy) * sign;
            let dx = x - cx;
            let radius2 = dx * dx + dy * dy;
            let tail = (x.clamp(left, cx) - x).pow(2) + (dy - 50).pow(2);
            if tail <= 15 * 15 || ((35 * 35..=65 * 65).contains(&radius2) && (dx >= 0 || dy <= 0)) {
                return mint;
            }
        }
        dark
    });
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let sizes = [16, 24, 32, 48, 64, 128, 256];
    let frames: Vec<_> = sizes
        .into_iter()
        .map(|size| {
            let scaled = image::imageops::resize(&image, size, size, FilterType::Lanczos3);
            if size == 256 {
                scaled
                    .save(output.join("airwind-window-icon.png"))
                    .expect("Write window icon");
            }
            IcoFrame::as_png(scaled.as_raw(), size, size, ExtendedColorType::Rgba8)
                .expect("Encode icon size")
        })
        .collect();
    let icon_path = output.join("airwind.ico");
    IcoEncoder::new(File::create(&icon_path).expect("Create ICO"))
        .encode_images(&frames)
        .expect("Write ICO frames");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(icon_path.to_str().unwrap())
            .set("ProductName", "AirWind")
            .set("FileDescription", "AirWind — Windows to Apple TV")
            .set("OriginalFilename", "AirWind.exe")
            .compile()
            .expect("Embed Windows icon and version resources");
    }
}
