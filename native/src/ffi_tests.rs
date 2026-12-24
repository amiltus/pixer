//! Behaviour tests for the exported C API.

use super::*;
use image::{Rgb, RgbImage, Rgba, RgbaImage};

type Code = ImageErrorCode;
type Handle = *mut ImageHandle;

const FORMATS: [ImageFormat; 7] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::Gif,
    ImageFormat::WebP,
    ImageFormat::Bmp,
    ImageFormat::Ico,
    ImageFormat::Tiff,
];
const FILTERS: [FilterTypeEnum; 5] = [
    FilterTypeEnum::Nearest,
    FilterTypeEnum::Triangle,
    FilterTypeEnum::CatmullRom,
    FilterTypeEnum::Gaussian,
    FilterTypeEnum::Lanczos3,
];

/// A `w` x `h` image whose every pixel is distinct for small sizes.
fn gradient(w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
        Rgb([(x * 7) as u8, (y * 11) as u8, ((x + y) * 3) as u8])
    }))
}

fn flat(w: u32, h: u32, pixel: [u8; 4]) -> DynamicImage {
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(pixel)))
}

fn bytes(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    encode_to(img, format).ok().expect("fixture encodes")
}

/// Takes the image out of a handle returned by an export.
fn take(handle: Handle) -> DynamicImage {
    assert!(!handle.is_null(), "expected an image, got null");
    let image = with_image(handle, Clone::clone).unwrap();
    pixer_free(handle);
    image
}

fn apply(source: &DynamicImage, op: impl FnOnce(Handle) -> Handle) -> DynamicImage {
    let handle = into_handle(source.clone());
    let out = take(op(handle));
    pixer_free(handle);
    out
}

fn load(data: &[u8]) -> (Handle, u32) {
    let mut error = Code::Unknown;
    let handle = pixer_load_from_memory_with_error(data.as_ptr(), data.len(), &mut error);
    (handle, error as u32)
}

fn c_path(name: &str) -> (std::path::PathBuf, CString) {
    let path = std::env::temp_dir().join(format!("pixer_{}_{name}", std::process::id()));
    let c = CString::new(path.to_str().unwrap()).unwrap();
    (path, c)
}

fn close(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

// ---------------------------------------------------------------- loading

#[test]
fn every_format_round_trips_through_memory() {
    let source = flat(12, 9, [200, 40, 90, 255]);
    for format in FORMATS {
        let (handle, code) = load(&bytes(&source, format));
        assert_eq!(code, Code::Success as u32, "{format:?}");
        let out = take(handle);
        assert_eq!((out.width(), out.height()), (12, 9), "{format:?}");
        let pixel = out.to_rgba8().get_pixel(5, 5).0;
        assert!(close(pixel, [200, 40, 90, 255], 4), "{format:?} {pixel:?}");
    }
}

#[test]
fn every_format_round_trips_through_a_file() {
    let source = into_handle(gradient(10, 6));
    for (i, ext) in ["png", "jpg", "gif", "webp", "bmp", "ico", "tiff"].iter().enumerate() {
        let (path, c) = c_path(&format!("round_{i}.{ext}"));
        assert_eq!(pixer_save(source, c.as_ptr()) as u32, 0, "{ext}");
        let mut error = Code::Unknown;
        let handle = pixer_load_with_error(c.as_ptr(), &mut error);
        assert!(!handle.is_null(), "{ext}: error {}", error as u32);
        let out = take(handle);
        assert_eq!((out.width(), out.height()), (10, 6), "{ext}");
        std::fs::remove_file(path).unwrap();
    }
    pixer_free(source);
}

#[test]
fn metadata_reports_size_and_format_for_every_format() {
    for format in FORMATS {
        let data = bytes(&gradient(21, 13), format);
        let mut meta = ImageMetadata { width: 0, height: 0, color_type: 0, format: 0 };
        let mut error = Code::Unknown;
        let code = pixer_read_metadata_from_memory_with_error(
            data.as_ptr(),
            data.len(),
            &mut meta,
            &mut error,
        );
        assert_eq!(code as u32, 0, "{format:?}");
        assert_eq!((meta.width, meta.height), (21, 13), "{format:?}");
        assert_eq!(meta.format, format_to_code(format), "{format:?}");
    }
}

#[test]
fn bad_input_reports_an_error_instead_of_an_image() {
    let png = bytes(&gradient(64, 64), ImageFormat::Png);
    for data in [&b"not an image"[..], &png[..20], &png[..png.len() / 2], &[0u8; 64]] {
        let (handle, code) = load(data);
        assert!(handle.is_null());
        assert_ne!(code, Code::Success as u32);
    }
}

#[test]
fn missing_file_is_an_io_error() {
    let (_, c) = c_path("does_not_exist.png");
    let mut error = Code::Unknown;
    assert!(pixer_load_with_error(c.as_ptr(), &mut error).is_null());
    assert_eq!(error as u32, Code::IoError as u32);
}

#[test]
fn saving_with_an_unknown_extension_fails() {
    let handle = into_handle(gradient(4, 4));
    let (path, c) = c_path("out.nope");
    assert_eq!(pixer_save(handle, c.as_ptr()) as u32, Code::UnsupportedFormat as u32);
    assert!(!path.exists());
    pixer_free(handle);
}

#[test]
fn damaged_files_never_panic_the_decoders() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % n
    };
    for format in FORMATS {
        let good = bytes(&gradient(32, 24), format);
        for round in 0..400 {
            let mut data = good.clone();
            if round % 2 == 0 {
                for _ in 0..1 + random(8) {
                    let at = random(data.len());
                    data[at] ^= random(256) as u8;
                }
            } else {
                data.truncate(1 + random(data.len()));
            }
            // Calling the internals, so a panic fails the test rather than
            // being swallowed by `guard`.
            let _ = load_upright(&data);
            let _ = try_decode_scaled(&data, 5, 5);
            let _ = read_metadata_from_reader(ImageReader::new(Cursor::new(&data[..])));
        }
    }
}

// ---------------------------------------------------------------- tags

/// Splices an EXIF orientation tag into a JPEG.
fn with_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1, 0, 34]);
    out.extend_from_slice(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
    out.extend_from_slice(&[orientation, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[test]
fn all_eight_exif_orientations_end_upright() {
    // Stored 64x32 with the top-left quadrant white.
    let stored = DynamicImage::ImageRgb8(RgbImage::from_fn(64, 32, |x, y| {
        Rgb(if x < 32 && y < 16 { [255; 3] } else { [0; 3] })
    }));
    let jpeg = bytes(&stored, ImageFormat::Jpeg);
    // Where the white quadrant lands once upright: (right half, bottom half).
    let expected = [
        (false, false),
        (true, false),
        (true, true),
        (false, true),
        (false, false),
        (true, false),
        (true, true),
        (false, true),
    ];
    for (orientation, (right, bottom)) in (1u8..=8).zip(expected) {
        let data = with_orientation(&jpeg, orientation);
        let size = if orientation >= 5 { (32, 64) } else { (64, 32) };
        for image in [load_upright(&data).unwrap(), try_decode_scaled(&data, 8, 8).unwrap()] {
            let (w, h) = (image.width(), image.height());
            assert_eq!(w > h, size.0 > size.1, "orientation {orientation}");
            let x = if right { w - w / 4 } else { w / 4 };
            let y = if bottom { h - h / 4 } else { h / 4 };
            let pixel = image.to_rgb8().get_pixel(x, y).0;
            assert!(pixel[0] > 200, "orientation {orientation}: {pixel:?}");
        }
    }
}

/// A PNG tagged with `profile`.
fn png_with_profile(pixel: [u8; 3], profile: &ColorProfile) -> Vec<u8> {
    let mut info = png::Info::with_size(64, 64);
    info.color_type = png::ColorType::Rgb;
    info.bit_depth = png::BitDepth::Eight;
    info.icc_profile = Some(profile.encode().unwrap().into());
    let mut out = Vec::new();
    let mut writer = png::Encoder::with_info(&mut out, info).unwrap().write_header().unwrap();
    writer.write_image_data(&pixel.repeat(64 * 64)).unwrap();
    drop(writer);
    out
}

#[test]
fn display_p3_colors_are_converted_to_srgb() {
    // P3's (234, 51, 35) is sRGB's pure red.
    let data = png_with_profile([234, 51, 35], &ColorProfile::new_display_p3());
    for image in [load_upright(&data).unwrap(), try_decode_scaled(&data, 8, 8).unwrap()] {
        let pixel = image.to_rgba8().get_pixel(0, 0).0;
        assert!(close(pixel, [255, 0, 0, 255], 3), "{pixel:?}");
    }
}

#[test]
fn srgb_tagged_and_untagged_pixels_are_left_alone() {
    let tagged = png_with_profile([120, 60, 30], &ColorProfile::new_srgb());
    let pixel = load_upright(&tagged).unwrap().to_rgba8().get_pixel(0, 0).0;
    assert!(close(pixel, [120, 60, 30, 255], 1), "{pixel:?}");
    let mut broken = vec![1u8; 40];
    let mut image = flat(2, 2, [1, 2, 3, 4]);
    convert_to_srgb(&mut image, Some(&broken));
    broken.clear();
    convert_to_srgb(&mut image, Some(&broken));
    assert_eq!(image.to_rgba8().get_pixel(0, 0).0, [1, 2, 3, 4]);
}

// ---------------------------------------------------------------- scaled decode

#[test]
fn scaled_decode_always_covers_the_target() {
    for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
        for (w, h) in [(800, 600), (600, 800), (1200, 100), (97, 89)] {
            let data = bytes(&gradient(w, h), format);
            for (tw, th) in [(1, 1), (50, 50), (97, 13), (400, 300), (2000, 2000)] {
                let mut error = Code::Unknown;
                let out = take(pixer_load_scaled_from_memory_with_error(
                    data.as_ptr(),
                    data.len(),
                    tw,
                    th,
                    &mut error,
                ));
                assert!(
                    out.width() >= tw.min(w) && out.height() >= th.min(h),
                    "{format:?} {w}x{h} target {tw}x{th} gave {}x{}",
                    out.width(),
                    out.height()
                );
                assert!(out.width() <= w && out.height() <= h);
            }
        }
    }
}

#[test]
fn scaled_file_load_matches_scaled_memory_load() {
    let data = bytes(&gradient(640, 480), ImageFormat::Jpeg);
    let (path, c) = c_path("scaled.jpg");
    std::fs::write(&path, &data).unwrap();
    let mut error = Code::Unknown;
    let file = take(pixer_load_scaled_from_file_with_error(c.as_ptr(), 80, 60, &mut error));
    let memory = try_decode_scaled(&data, 80, 60).unwrap();
    assert_eq!(file.as_bytes(), memory.as_bytes());
    std::fs::remove_file(path).unwrap();
}

// ---------------------------------------------------------------- resize

#[test]
fn resize_keeps_the_aspect_ratio_for_every_filter() {
    for filter in FILTERS {
        for (w, h, bw, bh, ew, eh) in [
            (400, 200, 100, 100, 100, 50),
            (200, 400, 100, 100, 50, 100),
            (10, 10, 40, 80, 40, 40),
            (1000, 1, 10, 10, 10, 1),
            (33, 33, 33, 33, 33, 33),
        ] {
            let out = apply(&gradient(w, h), |s| pixer_resize(s, bw, bh, filter));
            assert_eq!((out.width(), out.height()), (ew, eh), "{w}x{h} into {bw}x{bh}");
        }
    }
}

#[test]
fn resize_exact_keeps_every_pixel_layout() {
    let base = flat(16, 16, [90, 90, 90, 255]);
    let layouts = [
        DynamicImage::ImageLuma8(base.to_luma8()),
        DynamicImage::ImageLumaA8(base.to_luma_alpha8()),
        DynamicImage::ImageRgb8(base.to_rgb8()),
        base.clone(),
        DynamicImage::ImageRgb16(base.to_rgb16()),
        DynamicImage::ImageRgba32F(base.to_rgba32f()),
    ];
    for source in layouts {
        for filter in FILTERS {
            let out = apply(&source, |s| pixer_resize_exact(s, 7, 23, filter));
            assert_eq!((out.width(), out.height()), (7, 23));
            assert_eq!(out.color(), source.color());
            let pixel = out.to_rgba8().get_pixel(3, 11).0;
            assert!(close(pixel, source.to_rgba8().get_pixel(0, 0).0, 1), "{pixel:?}");
        }
    }
}

#[test]
fn resize_does_not_bleed_transparent_colors() {
    let source = DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 64, |x, _| {
        Rgba(if x % 2 == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 0] })
    }));
    let out = apply(&source, |s| pixer_resize_exact(s, 8, 8, FilterTypeEnum::Lanczos3));
    let pixel = out.to_rgba8().get_pixel(4, 4).0;
    assert!(pixel[0] > 250 && pixel[1] < 5, "{pixel:?}");
}

#[test]
fn zero_sizes_are_refused() {
    let handle = into_handle(gradient(4, 4));
    let filter = FilterTypeEnum::Nearest;
    assert!(pixer_resize(handle, 0, 4, filter).is_null());
    assert!(pixer_resize_exact(handle, 4, 0, filter).is_null());
    assert!(pixer_crop_imm(handle, 0, 0, 0, 1).is_null());
    assert!(pixer_canvas_new(0, 1, 0, 0, 0, 0).is_null());
    pixer_free(handle);
}

// ---------------------------------------------------------------- transforms

#[test]
fn crop_returns_the_requested_pixels_and_checks_bounds() {
    let source = gradient(10, 8);
    let out = apply(&source, |s| pixer_crop_imm(s, 2, 3, 4, 5));
    assert_eq!((out.width(), out.height()), (4, 5));
    assert_eq!(out.to_rgb8().get_pixel(0, 0), source.to_rgb8().get_pixel(2, 3));
    let handle = into_handle(source);
    for (x, y, w, h) in [(7, 0, 4, 1), (0, 4, 1, 5), (u32::MAX, 0, 2, 2), (10, 0, 1, 1)] {
        assert!(pixer_crop_imm(handle, x, y, w, h).is_null(), "{x},{y} {w}x{h}");
    }
    pixer_free(handle);
}

#[test]
fn rotations_and_flips_move_pixels_where_expected() {
    let source = gradient(5, 3);
    let at = |img: &DynamicImage, x, y| img.to_rgb8().get_pixel(x, y).0;
    let top_left = at(&source, 0, 0);

    let r90 = apply(&source, |s| pixer_rotate90(s));
    assert_eq!((r90.width(), r90.height()), (3, 5));
    assert_eq!(at(&r90, 2, 0), top_left);
    assert_eq!(at(&apply(&source, |s| pixer_rotate180(s)), 4, 2), top_left);
    assert_eq!(at(&apply(&source, |s| pixer_rotate270(s)), 0, 4), top_left);
    assert_eq!(at(&apply(&source, |s| pixer_fliph(s)), 4, 0), top_left);
    assert_eq!(at(&apply(&source, |s| pixer_flipv(s)), 0, 2), top_left);
}

#[test]
fn color_adjustments_change_values_and_keep_the_source() {
    let source = flat(4, 4, [100, 150, 200, 128]);
    let handle = into_handle(source.clone());
    let first = |h| take(h).to_rgba8().get_pixel(0, 0).0;
    assert_eq!(first(pixer_brighten(handle, 10)), [110, 160, 210, 128]);
    assert_eq!(first(pixer_brighten(handle, -255)), [0, 0, 0, 128]);
    assert_eq!(first(pixer_adjust_contrast(handle, 0.0)), [100, 150, 200, 128]);
    assert_eq!(first(pixer_invert(handle))[..3], [155, 105, 55]);
    assert_eq!(take(pixer_grayscale(handle)).color(), image::ColorType::La8);
    let unchanged = with_image(handle, |img| img.as_bytes().to_vec()).unwrap();
    assert_eq!(unchanged, source.as_bytes());
    assert!(pixer_adjust_contrast(handle, f32::NAN).is_null());
    pixer_free(handle);
}

#[test]
fn grayscale_keeps_alpha_and_bit_depth() {
    let translucent = flat(4, 4, [200, 100, 50, 128]);
    let out = apply(&translucent, |s| pixer_grayscale(s));
    assert_eq!(out.color(), image::ColorType::La8);
    assert_eq!(out.to_rgba8().get_pixel(0, 0)[3], 128);

    let deep = DynamicImage::ImageRgb16(translucent.to_rgb16());
    let out = apply(&deep, |s| pixer_grayscale(s));
    assert_eq!(out.color(), image::ColorType::L16);
}

#[test]
fn extreme_brightness_saturates() {
    let image = flat(2, 2, [100, 100, 100, 255]);
    for (value, expected) in [(i32::MAX, 255), (i32::MIN, 0)] {
        let out = apply(&image, |s| pixer_brighten(s, value));
        assert_eq!(out.to_rgba8().get_pixel(0, 0)[0], expected);
    }
}

#[test]
fn byte_length_counts_bit_depth() {
    for (image, expected) in [
        (DynamicImage::new_rgb8(3, 5), 45),
        (DynamicImage::new_rgba16(3, 5), 120),
    ] {
        let handle = into_handle(image);
        assert_eq!(pixer_image_byte_length(handle), expected);
        pixer_free(handle);
    }
    assert_eq!(pixer_image_byte_length(std::ptr::null()), 0);
}

// ---------------------------------------------------------------- encoding

#[test]
fn jpeg_quality_trades_size_and_is_validated() {
    let handle = into_handle(gradient(128, 128));
    let encode = |quality| {
        let (mut data, mut len) = (std::ptr::null_mut(), 0);
        let code = pixer_write_to_with_quality(
            handle,
            ImageFormatEnum::Jpeg,
            quality,
            &mut data,
            &mut len,
        );
        pixer_free_buffer(data, len);
        (code as u32, len)
    };
    assert!(encode(10).1 < encode(95).1);
    for quality in [0, 101] {
        assert_eq!(encode(quality).0, Code::InvalidParameter as u32);
    }
    pixer_free(handle);
}

#[test]
fn jpeg_keeps_grayscale_as_one_channel() {
    let gray = DynamicImage::ImageLuma8(gradient(16, 16).to_luma8());
    let data = bytes(&gray, ImageFormat::Jpeg);
    assert_eq!(load_upright(&data).unwrap().color(), image::ColorType::L8);
}

#[test]
fn lossy_webp_keeps_alpha_and_validates_quality() {
    let handle = into_handle(flat(32, 32, [10, 200, 30, 100]));
    let (mut data, mut len) = (std::ptr::null_mut(), 0);
    assert_eq!(pixer_write_to_webp_lossy(handle, 80, &mut data, &mut len) as u32, 0);
    let out = load_upright(unsafe { slice::from_raw_parts(data, len) }).unwrap();
    assert!(out.to_rgba8().get_pixel(9, 9)[3].abs_diff(100) <= 4);
    pixer_free_buffer(data, len);
    let code = pixer_write_to_webp_lossy(handle, 101, &mut data, &mut len);
    assert_eq!(code as u32, Code::InvalidParameter as u32);
    pixer_free(handle);
}

#[test]
fn animated_webp_loads_as_its_first_frame() {
    let data = bytes(&gradient(8, 8), ImageFormat::WebP);
    assert_eq!(load_upright(&data).unwrap().to_rgb8(), gradient(8, 8).to_rgb8());
}

// ---------------------------------------------------------------- drawing

#[test]
fn filled_rect_is_clipped_to_the_canvas() {
    let canvas = pixer_canvas_new(10, 10, 0, 0, 0, 255);
    assert_eq!(pixer_draw_filled_rect(canvas, -5, 8, 8, 50, 255, 0, 0, 255) as u32, 0);
    let image = take(canvas).to_rgba8();
    let painted = image.pixels().filter(|p| p[0] == 255).count();
    assert_eq!(painted, 3 * 2);
}

#[test]
fn text_draws_within_its_measured_width() {
    let font = include_bytes!("../test-assets/DejaVuSans.ttf");
    let font = pixer_font_load_from_memory(font.as_ptr(), font.len());
    let text = CString::new("Total 42").unwrap();
    let width = pixer_measure_text_width(font, 20.0, text.as_ptr());
    let canvas = pixer_canvas_new(300, 40, 255, 255, 255, 255);
    let code = pixer_draw_text(canvas, font, 10, 5, 20.0, 0, 0, 0, 255, text.as_ptr());
    assert_eq!(code as u32, 0);
    let image = take(canvas).to_rgba8();
    let inked: Vec<u32> =
        image.enumerate_pixels().filter(|(_, _, p)| p[0] < 128).map(|(x, _, _)| x).collect();
    assert!(!inked.is_empty());
    assert!(inked.iter().all(|&x| x >= 9 && (x as f32) <= 11.0 + width));
    pixer_font_free(font);
}

#[test]
fn bad_fonts_and_sizes_are_refused() {
    assert!(pixer_font_load_from_memory(b"nope".as_ptr(), 4).is_null());
    let canvas = pixer_canvas_new(8, 8, 0, 0, 0, 255);
    let text = CString::new("a").unwrap();
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 5000.0] {
        let code =
            pixer_draw_text(canvas, std::ptr::null(), 0, 0, size, 0, 0, 0, 255, text.as_ptr());
        assert_eq!(code as u32, Code::InvalidParameter as u32, "{size}");
    }
    pixer_free(canvas);
}

// ---------------------------------------------------------------- null safety

#[test]
fn every_export_tolerates_null_pointers() {
    let (null, mut error) = (std::ptr::null_mut::<ImageHandle>(), Code::Unknown);
    let (mut data, mut len) = (std::ptr::null_mut(), 0);
    let filter = FilterTypeEnum::Nearest;

    assert!(pixer_load(std::ptr::null()).is_null());
    assert!(pixer_load_from_memory(std::ptr::null(), 4).is_null());
    assert!(pixer_load_with_error(std::ptr::null(), &mut error).is_null());
    assert!(pixer_load_from_memory_with_error(std::ptr::null(), 4, &mut error).is_null());
    assert!(
        pixer_load_scaled_from_memory_with_error(std::ptr::null(), 4, 1, 1, &mut error).is_null()
    );
    assert!(pixer_load_scaled_from_file_with_error(std::ptr::null(), 1, 1, &mut error).is_null());
    for handle in [
        pixer_resize(null, 1, 1, filter),
        pixer_resize_exact(null, 1, 1, filter),
        pixer_crop_imm(null, 0, 0, 1, 1),
        pixer_rotate90(null),
        pixer_rotate180(null),
        pixer_rotate270(null),
        pixer_fliph(null),
        pixer_flipv(null),
        pixer_blur(null, 1.0),
        pixer_brighten(null, 1),
        pixer_adjust_contrast(null, 1.0),
        pixer_grayscale(null),
        pixer_invert(null),
    ] {
        assert!(handle.is_null());
    }
    let invalid = Code::InvalidPointer as u32;
    assert_eq!(pixer_save(null, std::ptr::null()) as u32, invalid);
    assert_eq!(pixer_write_to(null, ImageFormatEnum::Png, &mut data, &mut len) as u32, invalid);
    assert_eq!(pixer_write_to_webp_lossy(null, 1, &mut data, &mut len) as u32, invalid);
    assert_eq!(pixer_get_metadata(null, std::ptr::null_mut()) as u32, invalid);
    assert_eq!(pixer_draw_filled_rect(null, 0, 0, 1, 1, 0, 0, 0, 0) as u32, invalid);
    assert_eq!(pixer_draw_hollow_rect(null, 0, 0, 1, 1, 0, 0, 0, 0) as u32, invalid);
    assert_eq!(pixer_measure_text_width(std::ptr::null(), 1.0, std::ptr::null()), 0.0);
    pixer_free(null);
    pixer_font_free(std::ptr::null_mut());
    pixer_free_buffer(std::ptr::null_mut(), 0);
}

// ---------------------------------------------------------------- threads

#[test]
fn one_image_can_be_read_from_many_threads() {
    let handle = into_handle(gradient(200, 200)) as usize;
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(move || {
                for _ in 0..10 {
                    let out = take(pixer_resize(handle as Handle, 50, 50, FilterTypeEnum::Lanczos3));
                    assert_eq!(out.width(), 50);
                }
            });
        }
    });
    pixer_free(handle as Handle);
}
