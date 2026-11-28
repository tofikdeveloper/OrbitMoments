//! Builds assets/icon.png (512 px), assets/icon.ico (16..256 px) and ui/icon.png + ui/icon.svg
//! from the vector source assets/icon.svg.
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::ExtendedColorType;

fn render(tree: &resvg::usvg::Tree, size: u32) -> image::RgbaImage {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    resvg::render(tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia stores premultiplied RGBA; image wants straight alpha
    let mut img = image::RgbaImage::new(size, size);
    for (i, px) in pixmap.pixels().iter().enumerate() {
        let c = px.demultiply();
        img.put_pixel(i as u32 % size, i as u32 / size, image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]));
    }
    img
}

fn main() {
    let svg = std::fs::read("assets/icon.svg").expect("assets/icon.svg");
    let tree = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).expect("valid SVG");
    let mut frames = Vec::new();
    for size in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let img = render(&tree, size);
        frames.push(IcoFrame::as_png(img.as_raw(), size, size, ExtendedColorType::Rgba8).unwrap());
    }
    IcoEncoder::new(std::fs::File::create("assets/icon.ico").unwrap()).encode_images(&frames).unwrap();
    render(&tree, 512).save("assets/icon.png").unwrap();
    render(&tree, 128).save("ui/icon.png").unwrap();
    std::fs::write("ui/icon.svg", &svg).unwrap();
    println!("ok");
}
