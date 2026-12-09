use eframe::egui::ColorImage;

pub fn color_image(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

pub fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    image::load_from_memory(bytes).map_err(|e| e.to_string())
}

pub fn max_side(ctx: &eframe::egui::Context) -> u32 {
    ctx.input(|i| i.max_texture_side) as u32
}

pub fn fit(img: image::DynamicImage, max_side: u32) -> image::DynamicImage {
    if img.width() <= max_side && img.height() <= max_side {
        return img;
    }
    img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
}

pub fn upright(img: image::DynamicImage, orientation: u16) -> image::DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

pub fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(rgba)).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn rgba(pixels: &[eframe::egui::Color32]) -> Vec<u8> {
    pixels.iter().flat_map(|c| c.to_array()).collect()
}

pub fn write_screenshot(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    write_png(path, img.size[0] as u32, img.size[1] as u32, &rgba(&img.pixels))
}

pub fn texture_image(bytes: &[u8], max_side: u32) -> Result<ColorImage, String> {
    decode(bytes).map(|i| color_image(&fit(i, max_side).to_rgba8()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_pictures_fit_a_texture() {
        let big = image::DynamicImage::new_rgb8(12000, 6000);
        let f = fit(big, 8192);
        assert_eq!((f.width(), f.height()), (8192, 4096));
        let small = image::DynamicImage::new_rgb8(4000, 3000);
        assert_eq!(fit(small, 8192).width(), 4000);
        assert_eq!(upright(image::DynamicImage::new_rgb8(4, 3), 6).width(), 3);
    }
}
