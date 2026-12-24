use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
    ExtendedColorType, ImageBuffer, Pixel, codecs::gif::GifEncoder, imageops::FilterType,
    metadata::Orientation,
};
use fast_image_resize as fir;
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use libwebp_sys::{VP8StatusCode, WEBP_CSP_MODE, WebPDecode, WebPFreeDecBuffer, WebPGetFeatures};
use turbojpeg::{Compressor, Decompressor, Image as TjImage, PixelFormat, ScalingFactor, Subsamp};
use std::{
    borrow::Cow,
    ffi::{CStr, CString},
    io::{BufRead, Cursor, Seek},
    os::raw::c_char,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    slice,
};

/// Error code returned through `out_error` pointers and as the result of
/// operations that don't return a handle.
#[allow(dead_code)]
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum ImageErrorCode {
    /// The operation succeeded.
    Success = 0,
    /// The provided path is empty, malformed, or refers to a non-existent file.
    InvalidPath = 1,
    /// The image format is not recognised or not supported by this build.
    UnsupportedFormat = 2,
    /// The image bytes are corrupt or do not match the expected format.
    DecodingError = 3,
    /// Encoding the image to the requested format failed.
    EncodingError = 4,
    /// An underlying I/O operation (read/write) failed.
    IoError = 5,
    /// Width, height, or crop bounds are zero or exceed the image.
    InvalidDimensions = 6,
    /// A handle or output pointer was null, or the image has been freed.
    InvalidPointer = 7,
    /// A scalar parameter (e.g. JPEG quality, blur sigma) is out of range.
    InvalidParameter = 8,
    /// An unclassified error occurred.
    Unknown = 99,
}

/// Image container format used for both decoding and encoding.
#[allow(dead_code)]
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum ImageFormatEnum {
    /// Portable Network Graphics — lossless, alpha supported.
    Png = 0,
    /// JPEG — lossy, no alpha. Quality is configurable on encode.
    Jpeg = 1,
    /// Graphics Interchange Format — palette-based, supports animation
    /// (single-frame only via this API).
    Gif = 2,
    /// WebP — lossy or lossless, alpha supported.
    WebP = 3,
    /// Windows Bitmap — uncompressed, large files.
    Bmp = 4,
    /// Windows Icon — multi-resolution container.
    Ico = 5,
    /// Tagged Image File Format — typically lossless.
    Tiff = 6,
}

impl ImageFormatEnum {
    fn to_image_format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::WebP => ImageFormat::WebP,
            Self::Bmp => ImageFormat::Bmp,
            Self::Ico => ImageFormat::Ico,
            Self::Tiff => ImageFormat::Tiff,
        }
    }
}

/// Sampling filter used when resizing.
///
/// Quality and cost roughly increase from top to bottom; `Lanczos3` is the
/// default and produces the sharpest results, `Nearest` is the fastest.
#[allow(dead_code)]
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum FilterTypeEnum {
    /// Nearest-neighbour. Fastest, blocky output. Good for pixel art.
    Nearest = 0,
    /// Linear (a.k.a. bilinear). Cheap, slightly blurry.
    Triangle = 1,
    /// Catmull-Rom cubic. Sharper than `Triangle`, can ring on edges.
    CatmullRom = 2,
    /// Gaussian. Soft output, useful for downscaling without aliasing.
    Gaussian = 3,
    /// Lanczos with `a = 3`. Highest quality, slowest. Default.
    Lanczos3 = 4,
}

impl FilterTypeEnum {
    fn to_resize_alg(self) -> fir::ResizeAlg {
        use fir::FilterType as F;
        match self {
            Self::Nearest => fir::ResizeAlg::Nearest,
            Self::Triangle => fir::ResizeAlg::Convolution(F::Bilinear),
            Self::CatmullRom => fir::ResizeAlg::Convolution(F::CatmullRom),
            Self::Gaussian => fir::ResizeAlg::Convolution(F::Gaussian),
            Self::Lanczos3 => fir::ResizeAlg::Convolution(F::Lanczos3),
        }
    }

    fn to_filter_type(self) -> FilterType {
        match self {
            Self::Nearest => FilterType::Nearest,
            Self::Triangle => FilterType::Triangle,
            Self::CatmullRom => FilterType::CatmullRom,
            Self::Gaussian => FilterType::Gaussian,
            Self::Lanczos3 => FilterType::Lanczos3,
        }
    }
}

#[repr(C)]
pub struct ImageHandle {
    _private: [u8; 0],
}

#[repr(C)]
pub struct ImageMetadata {
    pub width: u32,
    pub height: u32,
    pub color_type: u8,
    /// Matches [`ImageFormatEnum`]'s discriminants; `255` means the format
    /// is unknown or not applicable (e.g. metadata read from an already-
    /// decoded [`ImageHandle`], which no longer carries its source format).
    pub format: u8,
}

fn format_to_code(format: ImageFormat) -> u8 {
    match format {
        ImageFormat::Png => ImageFormatEnum::Png as u8,
        ImageFormat::Jpeg => ImageFormatEnum::Jpeg as u8,
        ImageFormat::Gif => ImageFormatEnum::Gif as u8,
        ImageFormat::WebP => ImageFormatEnum::WebP as u8,
        ImageFormat::Bmp => ImageFormatEnum::Bmp as u8,
        ImageFormat::Ico => ImageFormatEnum::Ico as u8,
        ImageFormat::Tiff => ImageFormatEnum::Tiff as u8,
        _ => 255,
    }
}

fn with_image<R>(handle: *const ImageHandle, f: impl FnOnce(&DynamicImage) -> R) -> Option<R> {
    if handle.is_null() {
        None
    } else {
        let img = unsafe { &*(handle as *const DynamicImage) };
        Some(f(img))
    }
}

fn into_handle(img: DynamicImage) -> *mut ImageHandle {
    Box::into_raw(Box::new(img)) as *mut ImageHandle
}

fn set_error(out_error: *mut ImageErrorCode, error: ImageErrorCode) {
    if !out_error.is_null() {
        unsafe {
            *out_error = error;
        }
    }
}

fn cstr_to_str(ptr: *const c_char) -> Result<String, ImageErrorCode> {
    if ptr.is_null() {
        return Err(ImageErrorCode::InvalidPointer);
    }
    unsafe {
        CStr::from_ptr(ptr)
            .to_str()
            .map(|s| s.to_owned())
            .map_err(|_| ImageErrorCode::InvalidPath)
    }
}

fn buffer_output(buffer: Vec<u8>, out_data: *mut *mut u8, out_len: *mut usize) {
    let mut boxed = buffer.into_boxed_slice();
    unsafe {
        *out_len = boxed.len();
        *out_data = boxed.as_mut_ptr();
    }
    std::mem::forget(boxed);
}

fn error_to_code(err: &ImageError) -> ImageErrorCode {
    match err {
        ImageError::Decoding(_) => ImageErrorCode::DecodingError,
        ImageError::Encoding(_) => ImageErrorCode::EncodingError,
        ImageError::IoError(_) => ImageErrorCode::IoError,
        ImageError::Limits(_) => ImageErrorCode::InvalidDimensions,
        ImageError::Unsupported(_) => ImageErrorCode::UnsupportedFormat,
        ImageError::Parameter(_) => ImageErrorCode::InvalidParameter,
    }
}

fn color_code(color: image::ColorType) -> u8 {
    match color {
        image::ColorType::L8 | image::ColorType::L16 => 0,
        image::ColorType::La8 | image::ColorType::La16 => 1,
        image::ColorType::Rgb8 | image::ColorType::Rgb16 | image::ColorType::Rgb32F => 2,
        image::ColorType::Rgba8 | image::ColorType::Rgba16 | image::ColorType::Rgba32F => 3,
        _ => 3,
    }
}

fn get_metadata(img: &DynamicImage) -> ImageMetadata {
    ImageMetadata {
        width: img.width(),
        height: img.height(),
        color_type: color_code(img.color()),
        // `DynamicImage` doesn't retain the format it was decoded from.
        format: 255,
    }
}

/// Largest pixel buffer a single operation may allocate (the same figure as the
/// `image` crate's default decode limit). Running out of memory kills the whole
/// host process, so oversized requests have to be refused up front.
const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

/// Largest text size in pixels; glyphs are rasterised into a `size`^2 buffer.
const MAX_TEXT_SIZE: f32 = 4096.0;

/// Blur cost grows with sigma: 1e5 takes seconds on a 64x64 image and 1e30
/// exhausts memory.
const MAX_BLUR_SIGMA: f32 = 1000.0;

/// Longest string one `drawText`/measure call accepts; every glyph is laid out
/// and rasterised even when it falls outside the canvas.
const MAX_TEXT_CHARS: usize = 4096;

/// Largest JPEG the scaled decoder opens. A progressive JPEG needs a
/// coefficient buffer for the *source* size however small the output is, and
/// libjpeg does not limit it.
const MAX_SCALED_JPEG_PIXELS: u64 = 250_000_000;

fn fits_in_memory(width: u64, height: u64, bytes_per_pixel: u64) -> bool {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
        .is_some_and(|bytes| bytes <= MAX_IMAGE_BYTES)
}

/// The resizer first builds a `source width x new height` buffer of four
/// `f32`s per pixel, which can dwarf both the source and the result.
fn resize_fits(source_width: u32, width: u64, height: u64, bytes_per_pixel: u64) -> bool {
    fits_in_memory(width, height, bytes_per_pixel)
        && fits_in_memory(source_width.into(), height, 16)
}

/// Converts pixels tagged with a color profile (Display P3 phone photos, say)
/// to sRGB. Profiles are not carried through to encoded output, so without this
/// wide-gamut colors come out washed out. Only 8-bit RGB(A) is converted; a
/// profile that cannot be used is ignored rather than failing the load.
fn convert_to_srgb(image: &mut DynamicImage, icc: Option<&[u8]>) {
    let Some(source) = icc.and_then(|icc| ColorProfile::new_from_slice(icc).ok()) else {
        return;
    };
    if source.color_space != DataColorSpace::Rgb {
        return;
    }
    let (layout, pixels): (Layout, &mut [u8]) = match image {
        DynamicImage::ImageRgb8(buffer) => (Layout::Rgb, buffer),
        DynamicImage::ImageRgba8(buffer) => (Layout::Rgba, buffer),
        _ => return,
    };
    let Ok(transform) = source.create_transform_8bit(
        layout,
        &ColorProfile::new_srgb(),
        layout,
        TransformOptions::default(),
    ) else {
        return;
    };
    let mut converted = vec![0u8; pixels.len()];
    if transform.transform(pixels, &mut converted).is_ok() {
        pixels.copy_from_slice(&converted);
    }
}

/// The parts of an image's header that change how its pixels must be read.
fn read_tags(bytes: &[u8]) -> (Orientation, Option<Vec<u8>>) {
    let decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_decoder().ok());
    let Some(mut decoder) = decoder else {
        return (Orientation::NoTransforms, None);
    };
    // Malformed metadata must not make otherwise valid pixels unreadable.
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    (orientation, icc)
}

/// Resizes 8-bit images with SIMD, premultiplying alpha so transparent pixels
/// do not tint edges; other layouts use the `image` crate.
fn resize_to(img: &DynamicImage, width: u32, height: u32, filter: FilterTypeEnum) -> DynamicImage {
    use fir::pixels::{U8, U8x2, U8x3, U8x4};
    let options = fir::ResizeOptions::new().resize_alg(filter.to_resize_alg());
    let resized = match img {
        DynamicImage::ImageLuma8(b) => {
            resize_buffer::<_, U8>(b, width, height, &options).map(DynamicImage::ImageLuma8)
        }
        DynamicImage::ImageLumaA8(b) => {
            resize_buffer::<_, U8x2>(b, width, height, &options).map(DynamicImage::ImageLumaA8)
        }
        DynamicImage::ImageRgb8(b) => {
            resize_buffer::<_, U8x3>(b, width, height, &options).map(DynamicImage::ImageRgb8)
        }
        DynamicImage::ImageRgba8(b) => {
            resize_buffer::<_, U8x4>(b, width, height, &options).map(DynamicImage::ImageRgba8)
        }
        _ => None,
    };
    resized.unwrap_or_else(|| img.resize_exact(width, height, filter.to_filter_type()))
}

fn resize_buffer<Px, P>(
    source: &ImageBuffer<Px, Vec<u8>>,
    width: u32,
    height: u32,
    options: &fir::ResizeOptions,
) -> Option<ImageBuffer<Px, Vec<u8>>>
where
    Px: Pixel<Subpixel = u8>,
    P: fir::PixelTrait,
{
    let view =
        fir::images::TypedImageRef::<P>::from_buffer(source.width(), source.height(), source)
            .ok()?;
    let mut resized = ImageBuffer::new(width, height);
    let mut target =
        fir::images::TypedImage::<P>::from_buffer(width, height, &mut resized).ok()?;
    fir::Resizer::new()
        .resize_typed(&view, &mut target, options)
        .ok()?;
    Some(resized)
}

/// Decodes under the default memory limits, converts to sRGB, then rotates or
/// flips the pixels upright according to the EXIF orientation.
fn decode_upright<R: BufRead + Seek>(reader: ImageReader<R>) -> Result<DynamicImage, ImageError> {
    let mut decoder = reader.into_decoder()?;
    Limits::default().reserve(decoder.total_bytes())?;
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    convert_to_srgb(&mut image, icc.as_deref());
    image.apply_orientation(orientation);
    Ok(image)
}

/// Opens an image file, identifying its format from the content and falling
/// back to the extension only when the content is not recognised.
fn open_upright(path: &str) -> Result<DynamicImage, ImageError> {
    let reader = ImageReader::open(Path::new(path))?.with_guessed_format()?;
    // WebP goes through libwebp, which needs the whole file in memory.
    if reader.format() == Some(ImageFormat::WebP) && is_bounded_file(path) {
        return load_upright(&std::fs::read(path)?);
    }
    decode_upright(reader)
}

/// Whether `path` can safely be read whole: a device never ends, and a huge
/// file would exhaust memory.
fn is_bounded_file(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_IMAGE_BYTES)
}

fn load_upright(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    // libwebp decodes much faster than the `image` crate. It declines
    // animations and damaged files, which then take the general path.
    if is_webp_magic(bytes)
        && let Some(mut image) = decode_webp(bytes, None)
    {
        let (orientation, icc) = read_tags(bytes);
        convert_to_srgb(&mut image, icc.as_deref());
        image.apply_orientation(orientation);
        return Ok(image);
    }
    decode_upright(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)
}

fn load_upright_with_format(
    bytes: &[u8],
    format: ImageFormat,
) -> Result<DynamicImage, ImageError> {
    decode_upright(ImageReader::with_format(Cursor::new(bytes), format))
}

/// Whether applying `orientation` exchanges width and height.
fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Reports the dimensions the image will have once loaded, i.e. upright.
fn read_metadata_from_reader<R: BufRead + Seek>(
    reader: ImageReader<R>,
) -> Result<ImageMetadata, ImageErrorCode> {
    let reader = reader.with_guessed_format().map_err(|_| ImageErrorCode::IoError)?;
    let format = reader.format().map(format_to_code).unwrap_or(255);
    let mut decoder = reader.into_decoder().map_err(|e| error_to_code(&e))?;
    let (mut width, mut height) = decoder.dimensions();
    let color = decoder.color_type();
    if swaps_axes(decoder.orientation().unwrap_or(Orientation::NoTransforms)) {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(ImageMetadata {
        width,
        height,
        color_type: color_code(color),
        format,
    })
}

/// Encodes JPEG with libjpeg-turbo, several times faster than the `image`
/// crate, keeping its full-resolution chroma. Alpha is dropped.
fn write_to_jpeg_with_quality(
    img: &DynamicImage,
    quality: u8,
) -> Result<Vec<u8>, ImageErrorCode> {
    let (width, height) = (img.width() as usize, img.height() as usize);
    let (pixels, format, subsamp): (Cow<'_, [u8]>, _, _) = match img {
        DynamicImage::ImageLuma8(b) => (b.as_raw().into(), PixelFormat::GRAY, Subsamp::Gray),
        DynamicImage::ImageRgb8(b) => (b.as_raw().into(), PixelFormat::RGB, Subsamp::None),
        _ if !img.color().has_color() => {
            (img.to_luma8().into_raw().into(), PixelFormat::GRAY, Subsamp::Gray)
        }
        _ => (img.to_rgb8().into_raw().into(), PixelFormat::RGB, Subsamp::None),
    };
    let encode = || -> turbojpeg::Result<Vec<u8>> {
        let mut compressor = Compressor::new()?;
        compressor.set_quality(quality.into())?;
        compressor.set_subsamp(subsamp)?;
        compressor.compress_to_vec(TjImage {
            pixels: &pixels[..],
            width,
            pitch: width * format.size(),
            height,
            format,
        })
    };
    encode().map_err(|_| ImageErrorCode::EncodingError)
}

/// Encodes to `format` with that format's default settings.
fn encode_to(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, ImageErrorCode> {
    if format == ImageFormat::Jpeg {
        return write_to_jpeg_with_quality(img, 75);
    }
    let img = encodable(img, format);
    let mut out = Cursor::new(Vec::new());
    if format == ImageFormat::Gif {
        // Speed 1, the default, is some 10x slower for a barely visible gain.
        let color = match img.color() {
            image::ColorType::Rgb8 => ExtendedColorType::Rgb8,
            _ => ExtendedColorType::Rgba8,
        };
        GifEncoder::new_with_speed(&mut out, 10)
            .encode(img.as_bytes(), img.width(), img.height(), color)
            .map_err(|e| error_to_code(&e))?;
    } else {
        img.write_to(&mut out, format).map_err(|e| error_to_code(&e))?;
    }
    Ok(out.into_inner())
}

/// Encodes `img` as *lossy* WebP via libwebp's own one-shot encoder
/// (`WebPEncodeRGB`/`WebPEncodeRGBA`), picking RGBA when the source has an
/// alpha channel and RGB otherwise.
///
/// This is a different code path from `pixer_write_to(..., WebP, ...)`,
/// which goes through the `image` crate's built-in `image-webp` codec and
/// only supports lossless encoding - `image-webp` has no lossy encoder at
/// all. `quality` is libwebp's own `quality_factor`, `0.0..=100.0`.
///
/// The buffer `WebPEncodeRGB`/`WebPEncodeRGBA` returns is allocated by
/// libwebp itself (not Rust's allocator), so it is copied into an owned
/// `Vec<u8>` and then freed via `WebPFree` before returning - the
/// libwebp-owned pointer itself must never cross the FFI boundary to Dart.
fn write_to_webp_lossy(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, ImageErrorCode> {
    let quality_factor = quality as f32;

    let mut out: *mut u8 = std::ptr::null_mut();
    let len = if img.color().has_alpha() {
        let buf = img.to_rgba8();
        let stride = buf.width() as i32 * 4;
        unsafe {
            libwebp_sys::WebPEncodeRGBA(
                buf.as_raw().as_ptr(),
                buf.width() as i32,
                buf.height() as i32,
                stride,
                quality_factor,
                &mut out,
            )
        }
    } else {
        let buf = img.to_rgb8();
        let stride = buf.width() as i32 * 3;
        unsafe {
            libwebp_sys::WebPEncodeRGB(
                buf.as_raw().as_ptr(),
                buf.width() as i32,
                buf.height() as i32,
                stride,
                quality_factor,
                &mut out,
            )
        }
    };

    if out.is_null() || len == 0 {
        // Guard against a partial success (non-null `out` with `len == 0`):
        // not something libwebp's documented contract produces today (it
        // sets `*output = NULL` and returns 0 together on failure), but if
        // it ever did, failing to free `out` here would leak the
        // libwebp-owned allocation.
        if !out.is_null() {
            unsafe {
                libwebp_sys::WebPFree(out as *mut _);
            }
        }
        return Err(ImageErrorCode::EncodingError);
    }

    // SAFETY: `out` was just returned by WebPEncodeRGB/RGBA together with
    // `len`, its valid byte length. libwebp owns this allocation - copy it
    // into owned Rust memory, then free the original with `WebPFree` (never
    // Rust's allocator, and never returned to the caller directly).
    let bytes = unsafe { slice::from_raw_parts(out, len) }.to_vec();
    unsafe {
        libwebp_sys::WebPFree(out as *mut _);
    }
    Ok(bytes)
}

/// Converts pixel layouts that `format`'s encoder rejects into one it takes.
fn encodable(img: &DynamicImage, format: ImageFormat) -> Cow<'_, DynamicImage> {
    use image::ColorType as C;
    let color = img.color();
    let float = matches!(color, C::Rgb32F | C::Rgba32F);
    match format {
        ImageFormat::Gif if !matches!(color, C::Rgb8 | C::Rgba8) => Cow::Owned(if color.has_alpha() {
            DynamicImage::ImageRgba8(img.to_rgba8())
        } else {
            DynamicImage::ImageRgb8(img.to_rgb8())
        }),
        // Readers require the PNG inside an ICO to be 8-bit RGBA.
        ImageFormat::Ico if color != C::Rgba8 => {
            Cow::Owned(DynamicImage::ImageRgba8(img.to_rgba8()))
        }
        ImageFormat::Png if float => Cow::Owned(if color.has_alpha() {
            DynamicImage::ImageRgba16(img.to_rgba16())
        } else {
            DynamicImage::ImageRgb16(img.to_rgb16())
        }),
        ImageFormat::Tiff if color == C::La8 => {
            Cow::Owned(DynamicImage::ImageRgba8(img.to_rgba8()))
        }
        ImageFormat::Tiff if color == C::La16 => {
            Cow::Owned(DynamicImage::ImageRgba16(img.to_rgba16()))
        }
        _ => Cow::Borrowed(img),
    }
}

/// Turns a panic into `fallback`. A panic that unwinds out of an `extern "C"`
/// function aborts the host process, so every fallible export runs inside this.
/// Running out of memory still aborts, hence `fits_in_memory`.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

// ============================================================================
// Memory Management
// ============================================================================

/// Version of the C API. Increment whenever an export is added or changed, so
/// an outdated binary is reported as such rather than failing on first use of
/// whatever it lacks. Must match `pixerAbiVersion` in Dart.
const ABI_VERSION: u32 = 2;

#[unsafe(no_mangle)]
pub extern "C" fn pixer_abi_version() -> u32 {
    ABI_VERSION
}

/// Size in bytes of the image's pixel buffer, or 0 for a null handle.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_image_byte_length(handle: *const ImageHandle) -> usize {
    guard(0, || {
        with_image(handle, |img| img.as_bytes().len()).unwrap_or(0)
    })
}

/// Free a string allocated by Rust
#[unsafe(no_mangle)]
pub extern "C" fn pixer_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

/// Free image data buffer
#[unsafe(no_mangle)]
pub extern "C" fn pixer_free_buffer(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len > 0 {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, len, len);
        }
    }
}

/// Free an image handle
#[unsafe(no_mangle)]
pub extern "C" fn pixer_free(handle: *mut ImageHandle) {
    if !handle.is_null() {
        unsafe {
            let _ = Box::from_raw(handle as *mut DynamicImage);
        }
    }
}

// ============================================================================
// Image Loading
// ============================================================================

/// Load an image from a file path
/// Returns null on error
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load(path: *const c_char) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if path.is_null() {
            return std::ptr::null_mut();
        }

        match cstr_to_str(path)
            .and_then(|p| open_upright(&p).map_err(|_| ImageErrorCode::InvalidPath))
        {
            Ok(img) => into_handle(img),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

/// Load an image from memory buffer
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_from_memory(data: *const u8, len: usize) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            return std::ptr::null_mut();
        }

        let buffer = unsafe { slice::from_raw_parts(data, len) };
        match load_upright(buffer) {
            Ok(img) => into_handle(img),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

/// Load an image from memory with specific format
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_from_memory_with_format(
    data: *const u8,
    len: usize,
    format: ImageFormatEnum,
) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            return std::ptr::null_mut();
        }

        let buffer = unsafe { slice::from_raw_parts(data, len) };

        match load_upright_with_format(buffer, format.to_image_format()) {
            Ok(img) => into_handle(img),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

/// Load an image from a file path with error code output
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_with_error(
    path: *const c_char,
    out_error: *mut ImageErrorCode,
) -> *mut ImageHandle {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(std::ptr::null_mut(), || {
        if path.is_null() {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return std::ptr::null_mut();
        }

        match cstr_to_str(path).and_then(|p| open_upright(&p).map_err(|e| error_to_code(&e)))
        {
            Ok(img) => {
                set_error(out_error, ImageErrorCode::Success);
                into_handle(img)
            }
            Err(code) => {
                set_error(out_error, code);
                std::ptr::null_mut()
            }
        }
    })
}

/// Load an image from memory buffer with error code output
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_from_memory_with_error(
    data: *const u8,
    len: usize,
    out_error: *mut ImageErrorCode,
) -> *mut ImageHandle {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return std::ptr::null_mut();
        }

        let buffer = unsafe { slice::from_raw_parts(data, len) };

        match load_upright(buffer) {
            Ok(img) => {
                set_error(out_error, ImageErrorCode::Success);
                into_handle(img)
            }
            Err(e) => {
                set_error(out_error, error_to_code(&e));
                std::ptr::null_mut()
            }
        }
    })
}

/// Load an image from memory with specific format and error code output
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_from_memory_with_format_and_error(
    data: *const u8,
    len: usize,
    format: ImageFormatEnum,
    out_error: *mut ImageErrorCode,
) -> *mut ImageHandle {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return std::ptr::null_mut();
        }

        let buffer = unsafe { slice::from_raw_parts(data, len) };

        match load_upright_with_format(buffer, format.to_image_format()) {
            Ok(img) => {
                set_error(out_error, ImageErrorCode::Success);
                into_handle(img)
            }
            Err(e) => {
                set_error(out_error, error_to_code(&e));
                std::ptr::null_mut()
            }
        }
    })
}

/// Picks the smallest TurboJPEG scaling factor whose output is still at
/// least as large as `(target_width, target_height)` in both dimensions
/// (i.e. "cover", not "contain" - callers that only need "contain" simply
/// downscale further afterwards, which is cheap once the buffer is small).
/// Falls back to 1/1 (no scaling) if no smaller factor covers the target,
/// or if the target is zero/degenerate.
fn pick_scaling_factor(src_width: usize, src_height: usize, target_width: u32, target_height: u32) -> ScalingFactor {
    let identity = ScalingFactor::new(1, 1);
    if target_width == 0 || target_height == 0 || src_width == 0 || src_height == 0 {
        return identity;
    }
    let needed = f64::max(
        target_width as f64 / src_width as f64,
        target_height as f64 / src_height as f64,
    );
    if needed >= 1.0 {
        return identity;
    }
    let mut factors = Decompressor::supported_scaling_factors();
    factors.sort_by(|a, b| {
        let ra = a.num() as f64 / a.denom() as f64;
        let rb = b.num() as f64 / b.denom() as f64;
        ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
    });
    factors
        .into_iter()
        .find(|f| (f.num() as f64 / f.denom() as f64) >= needed - 1e-9)
        .unwrap_or(identity)
}

/// Attempts a decode-time-downscaled JPEG load via TurboJPEG's DCT scaling
/// (dropping high-frequency coefficients during decode, never materialising
/// the full-resolution pixel buffer). Returns `None` for non-JPEG input or
/// on any TurboJPEG failure, so callers can fall back to the general-purpose
/// `image`-crate decode path transparently.
fn try_decode_scaled_jpeg(bytes: &[u8], target_width: u32, target_height: u32) -> Option<DynamicImage> {
    let mut decompressor = Decompressor::new().ok()?;
    let header = decompressor.read_header(bytes).ok()?;
    if header.width as u64 * header.height as u64 > MAX_SCALED_JPEG_PIXELS {
        return None;
    }
    let factor = pick_scaling_factor(header.width, header.height, target_width, target_height);
    decompressor.set_scaling_factor(factor).ok()?;

    let scaled = header.scaled(factor);
    if !fits_in_memory(scaled.width as u64, scaled.height as u64, 3) {
        // The full decode this falls back to rejects it with a proper error.
        return None;
    }
    let pitch = scaled.width * PixelFormat::RGB.size();
    let mut pixels = vec![0u8; pitch * scaled.height];
    let image = TjImage {
        pixels: &mut pixels[..],
        width: scaled.width,
        pitch,
        height: scaled.height,
        format: PixelFormat::RGB,
    };
    decompressor.decompress(bytes, image).ok()?;

    image::RgbImage::from_raw(scaled.width as u32, scaled.height as u32, pixels).map(DynamicImage::ImageRgb8)
}

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

fn is_jpeg_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8
}

fn is_png_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && bytes[..8] == PNG_SIGNATURE
}

fn is_webp_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

/// Attempts a decode-time-downscaled PNG load by streaming scanlines via
/// `png::Reader::next_row` and box-downsampling both axes on the fly,
/// discarding each source row immediately after - never materialising more
/// than one output row's worth of source data plus the (much smaller)
/// intermediate buffer, unlike a full decode which must hold every row of
/// the full-resolution image before returning.
///
/// Only handles 8-bit, non-interlaced RGB/RGBA PNGs (this covers real-world
/// photo/screenshot uploads overwhelmingly): paletted, 16-bit, grayscale
/// (with or without alpha), and Adam7-interlaced PNGs all return `None` so
/// callers fall back to the general-purpose full decode - interlaced PNGs in
/// particular deliver rows out of sequence across 7 passes and would
/// silently corrupt output if run through this row-by-row logic as-is.
///
/// The returned image is at least *twice* the requested target size in both
/// dimensions
/// (per libvips' own guidance: shrink-on-load to ~2x target, then let a
/// proper filter do the precise final resize) rather than exactly the
/// target - box-downsampling is a crude filter, and going straight to the
/// exact final size with it would visibly soften or alias the result versus
/// finishing with a proper resize afterward, same as the browser-side
/// implementation in `clientTransferWorker.pica.js`. Returns `None` (no
/// benefit over full decode) if the image doesn't need to shrink by at
/// least half in both dimensions.
fn try_decode_scaled_png<R: std::io::BufRead + std::io::Seek>(
    reader: R,
    target_width: u32,
    target_height: u32,
) -> Option<DynamicImage> {
    let decoder = png::Decoder::new(reader);
    let mut png_reader = decoder.read_info().ok()?;
    let info = png_reader.info();
    if info.bit_depth != png::BitDepth::Eight || info.interlaced {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Rgb => 3usize,
        png::ColorType::Rgba => 4usize,
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha | png::ColorType::Indexed => {
            return None;
        }
    };
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }

    // Transparency declared by a tRNS colour key only survives the full decode.
    if info.trns.is_some() || target_width == 0 || target_height == 0 {
        return None;
    }

    // The largest box that still leaves at least twice the target in *both*
    // dimensions, so callers can center-crop without upscaling.
    let group = (width as u64 / (2 * u64::from(target_width)))
        .min(height as u64 / (2 * u64::from(target_height))) as usize;
    if group <= 1 {
        // Wouldn't shrink enough to be worth a box-filtered intermediate;
        // let the general path do a single proper-quality decode instead.
        return None;
    }
    let out_width = width.div_ceil(group);
    let out_height = height.div_ceil(group);
    if !fits_in_memory(out_width as u64, out_height as u64, channels as u64) {
        return None;
    }

    // u64 because a box can cover millions of pixels, and RGBA sums are
    // weighted by alpha.
    let mut sum_row = vec![0u64; width * channels];
    let mut group_count = 0u64;
    let mut output = Vec::<u8>::with_capacity(out_width * channels * out_height);
    let mut output_rows = 0usize;

    let flush_row = |sum_row: &mut [u64], rows: u64, output: &mut Vec<u8>| {
        // Horizontal box-downsample: average `group` consecutive pixels per
        // output column, over the number of source rows summed.
        for chunk_start in (0..width).step_by(group) {
            let chunk_end = (chunk_start + group).min(width);
            let pixels = (chunk_end - chunk_start) as u64 * rows;
            let mut acc = [0u64; 4];
            for px in chunk_start..chunk_end {
                for c in 0..channels {
                    acc[c] += sum_row[px * channels + c];
                }
            }
            if channels == 4 {
                // Colour is averaged by alpha, so invisible pixels contribute
                // none of theirs.
                for c in 0..3 {
                    output.push(acc[c].checked_div(acc[3]).unwrap_or(0) as u8);
                }
                output.push((acc[3] / pixels) as u8);
            } else {
                for c in 0..3 {
                    output.push((acc[c] / pixels) as u8);
                }
            }
        }
        sum_row.iter_mut().for_each(|v| *v = 0);
    };

    while let Some(row) = png_reader.next_row().ok()? {
        let data = row.data();
        if channels == 4 {
            for (sum, px) in sum_row.chunks_exact_mut(4).zip(data.chunks_exact(4)) {
                let alpha = u64::from(px[3]);
                sum[0] += u64::from(px[0]) * alpha;
                sum[1] += u64::from(px[1]) * alpha;
                sum[2] += u64::from(px[2]) * alpha;
                sum[3] += alpha;
            }
        } else {
            for (sum, &b) in sum_row.iter_mut().zip(data) {
                *sum += u64::from(b);
            }
        }
        group_count += 1;
        if group_count as usize == group {
            flush_row(&mut sum_row, group_count, &mut output);
            group_count = 0;
            output_rows += 1;
        }
    }
    if group_count > 0 {
        flush_row(&mut sum_row, group_count, &mut output);
        output_rows += 1;
    }

    match channels {
        3 => image::RgbImage::from_raw(out_width as u32, output_rows as u32, output)
            .map(DynamicImage::ImageRgb8),
        4 => image::RgbaImage::from_raw(out_width as u32, output_rows as u32, output)
            .map(DynamicImage::ImageRgba8),
        _ => unreachable!("channels is only ever set to 3 or 4 above"),
    }
}

/// Attempts a decode-time-downscaled WebP load via libwebp's own
/// `WebPDecoderConfig.options.use_scaling`, which decodes directly to the
/// requested resolution rather than decoding at full resolution first (Phase
/// 5's validation spike measured 84x/19x peak-RSS wins and 6-7x speed wins
/// over full decode, decisively clearing the 2x kill criterion).
///
/// Returns `None` (falling back to the general-purpose full decode) for:
/// animated WebP (a single-frame scaled decode would silently drop the
/// animation, unlike the full-decode path's existing behavior), a target
/// that doesn't require shrinking below source resolution (no benefit over
/// the general path), or any libwebp failure (corrupt/truncated bitstream,
/// zero-sized source).
///
/// `config.output`'s buffer is freed via `WebPFreeDecBuffer` on every path
/// once `WebPDecode` has been called, success or failure - libwebp may
/// partially allocate the output buffer before failing partway through a
/// truncated bitstream, and freeing it with a bare `free()` instead (a bug
/// caught in an earlier third-party proposal) would corrupt libwebp's
/// internal allocator state since the buffer isn't necessarily a bare
/// `malloc` region.
fn try_decode_scaled_webp(bytes: &[u8], target_width: u32, target_height: u32) -> Option<DynamicImage> {
    decode_webp(bytes, Some((target_width, target_height)))
}

/// Decodes a still WebP, scaled down to cover `target` when one is given.
fn decode_webp(bytes: &[u8], target: Option<(u32, u32)>) -> Option<DynamicImage> {
    unsafe {
        let mut config = libwebp_sys::WebPDecoderConfig::new().ok()?;

        if WebPGetFeatures(bytes.as_ptr(), bytes.len(), &mut config.input)
            != VP8StatusCode::VP8_STATUS_OK
        {
            return None;
        }
        if config.input.has_animation != 0 {
            return None;
        }
        let src_width = config.input.width as u32;
        let src_height = config.input.height as u32;
        if src_width == 0 || src_height == 0 {
            return None;
        }

        let (mut out_w, mut out_h) = (src_width, src_height);
        if let Some((target_width, target_height)) = target {
            if target_width == 0 || target_height == 0 {
                return None;
            }
            let needed = f64::max(
                f64::from(target_width) / f64::from(src_width),
                f64::from(target_height) / f64::from(src_height),
            );
            if needed >= 1.0 {
                // Wouldn't shrink at all - the full decode handles it.
                return None;
            }
            out_w = ((f64::from(src_width) * needed).round() as u32).max(1);
            out_h = ((f64::from(src_height) * needed).round() as u32).max(1);
            config.options.use_scaling = 1;
            config.options.scaled_width = out_w as i32;
            config.options.scaled_height = out_h as i32;
        }
        if !fits_in_memory(out_w.into(), out_h.into(), 4) {
            return None;
        }

        let has_alpha = config.input.has_alpha != 0;
        config.output.colorspace = if has_alpha {
            WEBP_CSP_MODE::MODE_RGBA
        } else {
            WEBP_CSP_MODE::MODE_RGB
        };

        let status = WebPDecode(bytes.as_ptr(), bytes.len(), &mut config);
        let result = if status == VP8StatusCode::VP8_STATUS_OK {
            let width = config.output.width as usize;
            let height = config.output.height as usize;
            let rgba_buf = config.output.u.RGBA;
            let stride = rgba_buf.stride as usize;
            let channels = if has_alpha { 4usize } else { 3usize };

            // The output buffer's rows are `stride`-padded, not tightly
            // packed, so copy row-by-row into a tightly-packed buffer.
            let mut pixels = vec![0u8; width * height * channels];
            for y in 0..height {
                let src_row =
                    slice::from_raw_parts(rgba_buf.rgba.add(y * stride), width * channels);
                let dst_start = y * width * channels;
                pixels[dst_start..dst_start + width * channels].copy_from_slice(src_row);
            }

            if has_alpha {
                image::RgbaImage::from_raw(width as u32, height as u32, pixels)
                    .map(DynamicImage::ImageRgba8)
            } else {
                image::RgbImage::from_raw(width as u32, height as u32, pixels)
                    .map(DynamicImage::ImageRgb8)
            }
        } else {
            None
        };

        // Free unconditionally: WebPDecode may have allocated config.output's
        // buffer even on a status other than VP8_STATUS_OK.
        WebPFreeDecBuffer(&mut config.output);
        result
    }
}

/// Dispatches to whichever decode-time-downscaled path matches `bytes`'
/// format - JPEG via TurboJPEG's DCT scaling, PNG via streaming scanline
/// box-downsampling, WebP via libwebp's own scaled decode - or `None` for
/// any other format or on failure, so callers can fall back to the
/// general-purpose full decode transparently.
///
/// `pub` only so `decode_bench` can measure the exact real code path used
/// by `pixer_load_scaled_from_memory_with_error`/`_from_file_with_error`.
pub fn try_decode_scaled(bytes: &[u8], target_width: u32, target_height: u32) -> Option<DynamicImage> {
    if !(is_jpeg_magic(bytes) || is_png_magic(bytes) || is_webp_magic(bytes)) {
        return None;
    }
    let (orientation, icc) = read_tags(bytes);
    // The target describes the upright image; the decoders below see the
    // stored one.
    let (target_width, target_height) = if swaps_axes(orientation) {
        (target_height, target_width)
    } else {
        (target_width, target_height)
    };

    let mut image = if is_jpeg_magic(bytes) {
        try_decode_scaled_jpeg(bytes, target_width, target_height)
    } else if is_png_magic(bytes) {
        try_decode_scaled_png(Cursor::new(bytes), target_width, target_height)
    } else {
        try_decode_scaled_webp(bytes, target_width, target_height)
    }?;
    convert_to_srgb(&mut image, icc.as_deref());
    image.apply_orientation(orientation);
    Some(image)
}

/// Loads an image from memory, decoding at a reduced resolution suited to
/// `(target_width, target_height)` when the source is a JPEG or PNG.
///
/// This exists for thumbnail generation: a JPEG's DCT structure and a PNG's
/// scanline structure both let the decoder avoid reconstructing full
/// resolution when the caller only needs a much smaller output, cutting
/// decode memory and CPU roughly in proportion to the scale chosen. Any
/// other format, or a decode-time-downscale failure, falls back
/// transparently to the regular full decode.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_scaled_from_memory_with_error(
    data: *const u8,
    len: usize,
    target_width: u32,
    target_height: u32,
    out_error: *mut ImageErrorCode,
) -> *mut ImageHandle {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return std::ptr::null_mut();
        }
        let buffer = unsafe { slice::from_raw_parts(data, len) };

        if let Some(img) = try_decode_scaled(buffer, target_width, target_height) {
            set_error(out_error, ImageErrorCode::Success);
            return into_handle(img);
        }

        match load_upright(buffer) {
            Ok(img) => {
                set_error(out_error, ImageErrorCode::Success);
                into_handle(img)
            }
            Err(e) => {
                set_error(out_error, error_to_code(&e));
                std::ptr::null_mut()
            }
        }
    })
}

/// File-path counterpart of [`pixer_load_scaled_from_memory_with_error`].
#[unsafe(no_mangle)]
pub extern "C" fn pixer_load_scaled_from_file_with_error(
    path: *const c_char,
    target_width: u32,
    target_height: u32,
    out_error: *mut ImageErrorCode,
) -> *mut ImageHandle {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(std::ptr::null_mut(), || {
        let path_str = match cstr_to_str(path) {
            Ok(p) => p,
            Err(code) => {
                set_error(out_error, code);
                return std::ptr::null_mut();
            }
        };

        let bytes = is_bounded_file(&path_str).then(|| std::fs::read(&path_str).ok());
        if let Some(bytes) = bytes.flatten() {
            if let Some(img) = try_decode_scaled(&bytes, target_width, target_height) {
                set_error(out_error, ImageErrorCode::Success);
                return into_handle(img);
            }
        }

        match open_upright(&path_str) {
            Ok(img) => {
                set_error(out_error, ImageErrorCode::Success);
                into_handle(img)
            }
            Err(e) => {
                set_error(out_error, error_to_code(&e));
                std::ptr::null_mut()
            }
        }
    })
}

/// Read image metadata from a file path without decoding pixel data
#[unsafe(no_mangle)]
pub extern "C" fn pixer_read_metadata_from_file_with_error(
    path: *const c_char,
    out_metadata: *mut ImageMetadata,
    out_error: *mut ImageErrorCode,
) -> ImageErrorCode {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(ImageErrorCode::Unknown, || {
        if path.is_null() || out_metadata.is_null() {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return ImageErrorCode::InvalidPointer;
        }

        let result = cstr_to_str(path).and_then(|p| {
            ImageReader::open(Path::new(&p))
                .map_err(|_| ImageErrorCode::IoError)
                .and_then(read_metadata_from_reader)
        });

        match result {
            Ok(metadata) => {
                unsafe {
                    *out_metadata = metadata;
                }
                set_error(out_error, ImageErrorCode::Success);
                ImageErrorCode::Success
            }
            Err(code) => {
                set_error(out_error, code);
                code
            }
        }
    })
}

/// Read image metadata from memory without decoding pixel data
#[unsafe(no_mangle)]
pub extern "C" fn pixer_read_metadata_from_memory_with_error(
    data: *const u8,
    len: usize,
    out_metadata: *mut ImageMetadata,
    out_error: *mut ImageErrorCode,
) -> ImageErrorCode {
    set_error(out_error, ImageErrorCode::Unknown);
    guard(ImageErrorCode::Unknown, || {
        if data.is_null() || len == 0 || out_metadata.is_null() {
            set_error(out_error, ImageErrorCode::InvalidPointer);
            return ImageErrorCode::InvalidPointer;
        }

        let buffer = unsafe { slice::from_raw_parts(data, len) };
        let cursor = Cursor::new(buffer);
        match read_metadata_from_reader(ImageReader::new(cursor)) {
            Ok(metadata) => {
                unsafe {
                    *out_metadata = metadata;
                }
                set_error(out_error, ImageErrorCode::Success);
                ImageErrorCode::Success
            }
            Err(code) => {
                set_error(out_error, code);
                code
            }
        }
    })
}

// ============================================================================
// Image Saving
// ============================================================================

/// Save an image to a file path
#[unsafe(no_mangle)]
pub extern "C" fn pixer_save(handle: *const ImageHandle, path: *const c_char) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if path.is_null() {
            return ImageErrorCode::InvalidPointer;
        }

        with_image(handle, |img| {
            let saved = cstr_to_str(path).and_then(|p| {
                let path = Path::new(&p);
                let format = ImageFormat::from_path(path).map_err(|e| error_to_code(&e))?;
                std::fs::write(path, encode_to(img, format)?).map_err(|_| ImageErrorCode::IoError)
            });
            match saved {
                Ok(()) => ImageErrorCode::Success,
                Err(code) => code,
            }
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

/// Write an image to a buffer in the specified format
/// Caller must free the buffer using pixer_free_buffer
#[unsafe(no_mangle)]
pub extern "C" fn pixer_write_to(
    handle: *const ImageHandle,
    format: ImageFormatEnum,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if out_data.is_null() || out_len.is_null() {
            return ImageErrorCode::InvalidPointer;
        }

        with_image(handle, |img| match encode_to(img, format.to_image_format()) {
            Ok(buffer) => {
                buffer_output(buffer, out_data, out_len);
                ImageErrorCode::Success
            }
            Err(code) => code,
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

/// Write an image to a JPEG buffer with the specified quality.
///
/// `quality` must be in `1..=100`; `format` must be `Jpeg`. Use
/// `pixer_write_to` for other formats. Caller must free the buffer using
/// `pixer_free_buffer`.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_write_to_with_quality(
    handle: *const ImageHandle,
    format: ImageFormatEnum,
    quality: u8,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if out_data.is_null() || out_len.is_null() {
            return ImageErrorCode::InvalidPointer;
        }

        if !matches!(format, ImageFormatEnum::Jpeg) || !(1..=100).contains(&quality) {
            return ImageErrorCode::InvalidParameter;
        }

        with_image(handle, |img| {
            match write_to_jpeg_with_quality(img, quality) {
                Ok(buffer) => {
                    buffer_output(buffer, out_data, out_len);
                    ImageErrorCode::Success
                }
                Err(code) => code,
            }
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

/// Write an image to a *lossy* WebP buffer with the specified quality, via
/// libwebp's own lossy encoder (`WebPEncodeRGB`/`WebPEncodeRGBA`).
///
/// This is additive to, and does not change, `pixer_write_to`'s existing
/// lossless WebP behavior (`image`'s own `image-webp` codec has no lossy
/// encoder at all, which is why this goes through `libwebp-sys` directly
/// instead). The source image's alpha channel, if any, is preserved via
/// `WebPEncodeRGBA`; opaque images use `WebPEncodeRGB`.
///
/// `quality` must be in `0..=100` (matching libwebp's own `quality_factor`
/// convention: `0` is smallest/lowest quality, `100` is largest/highest
/// quality - unlike `pixer_write_to_with_quality`'s JPEG quality, `0` is a
/// valid input here, not just `1..=100`). Caller must free the buffer using
/// `pixer_free_buffer`.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_write_to_webp_lossy(
    handle: *const ImageHandle,
    quality: u8,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if out_data.is_null() || out_len.is_null() {
            return ImageErrorCode::InvalidPointer;
        }

        if quality > 100 {
            return ImageErrorCode::InvalidParameter;
        }

        with_image(handle, |img| match write_to_webp_lossy(img, quality) {
            Ok(buffer) => {
                buffer_output(buffer, out_data, out_len);
                ImageErrorCode::Success
            }
            Err(code) => code,
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

// ============================================================================
// Image Information
// ============================================================================

/// Get image metadata
#[unsafe(no_mangle)]
pub extern "C" fn pixer_get_metadata(
    handle: *const ImageHandle,
    out_metadata: *mut ImageMetadata,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if out_metadata.is_null() {
            return ImageErrorCode::InvalidPointer;
        }

        let Some(metadata) = with_image(handle, get_metadata) else {
            return ImageErrorCode::InvalidPointer;
        };

        unsafe {
            *out_metadata = metadata;
        }
        ImageErrorCode::Success
    })
}

// ============================================================================
// Image Transformations
// ============================================================================

/// Resize the image to fit *within* `width` x `height` while preserving
/// aspect ratio.
///
/// The result is at most `width` x `height`; the smaller dimension is scaled
/// proportionally so the image is never distorted. Use `pixer_resize_exact`
/// to force exact dimensions.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_resize(
    handle: *const ImageHandle,
    width: u32,
    height: u32,
    filter: FilterTypeEnum,
) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if width == 0 || height == 0 {
            return std::ptr::null_mut();
        }

        with_image(handle, |img| {
            // The size `DynamicImage::resize` will produce inside these bounds.
            let ratio = f64::min(
                f64::from(width) / f64::from(img.width()),
                f64::from(height) / f64::from(img.height()),
            );
            let fitted = |side: u32| ((f64::from(side) * ratio).round() as u64).max(1);
            let pixel = u64::from(img.color().bytes_per_pixel());
            let (new_width, new_height) = (fitted(img.width()), fitted(img.height()));
            if !resize_fits(img.width(), new_width, new_height, pixel) {
                return std::ptr::null_mut();
            }
            let (new_width, new_height) = (new_width as u32, new_height as u32);
            into_handle(if (new_width, new_height) == (img.width(), img.height()) {
                img.clone()
            } else {
                resize_to(img, new_width, new_height, filter)
            })
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

/// Resize the image to exactly `width` x `height`, ignoring aspect ratio.
///
/// May visibly stretch or squash the image.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_resize_exact(
    handle: *const ImageHandle,
    width: u32,
    height: u32,
    filter: FilterTypeEnum,
) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if width == 0 || height == 0 {
            return std::ptr::null_mut();
        }

        with_image(handle, |img| {
            let pixel = u64::from(img.color().bytes_per_pixel());
            if !resize_fits(img.width(), width.into(), height.into(), pixel) {
                return std::ptr::null_mut();
            }
            into_handle(resize_to(img, width, height, filter))
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

/// Crop an image (immutable)
#[unsafe(no_mangle)]
pub extern "C" fn pixer_crop_imm(
    handle: *const ImageHandle,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if width == 0 || height == 0 {
            return std::ptr::null_mut();
        }

        with_image(handle, |img| {
            let Some(max_x) = x.checked_add(width) else {
                return std::ptr::null_mut();
            };
            let Some(max_y) = y.checked_add(height) else {
                return std::ptr::null_mut();
            };

            if max_x > img.width() || max_y > img.height() {
                return std::ptr::null_mut();
            }

            into_handle(img.crop_imm(x, y, width, height))
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

/// Rotate an image 90 degrees clockwise
#[unsafe(no_mangle)]
pub extern "C" fn pixer_rotate90(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| into_handle(img.rotate90())).unwrap_or(std::ptr::null_mut())
    })
}

/// Rotate an image 180 degrees
#[unsafe(no_mangle)]
pub extern "C" fn pixer_rotate180(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| into_handle(img.rotate180())).unwrap_or(std::ptr::null_mut())
    })
}

/// Rotate an image 270 degrees clockwise
#[unsafe(no_mangle)]
pub extern "C" fn pixer_rotate270(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| into_handle(img.rotate270())).unwrap_or(std::ptr::null_mut())
    })
}

/// Flip an image horizontally
#[unsafe(no_mangle)]
pub extern "C" fn pixer_fliph(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| into_handle(img.fliph())).unwrap_or(std::ptr::null_mut())
    })
}

/// Flip an image vertically
#[unsafe(no_mangle)]
pub extern "C" fn pixer_flipv(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| into_handle(img.flipv())).unwrap_or(std::ptr::null_mut())
    })
}

// ============================================================================
// Image Filters & Adjustments
// ============================================================================

/// Apply a Gaussian blur with the given standard deviation in pixels.
///
/// `sigma` must be finite and `>= 0`. `sigma == 0` returns an unchanged copy.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_blur(handle: *const ImageHandle, sigma: f32) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if !(0.0..=MAX_BLUR_SIGMA).contains(&sigma) {
            return std::ptr::null_mut();
        }

        // Far below a tenth of a pixel the kernel degenerates (it returns an
        // empty image, or panics), while the correct result is the input.
        with_image(handle, |img| {
            into_handle(if sigma < 0.1 { img.clone() } else { img.blur(sigma) })
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

/// Add `value` to every channel of every pixel.
///
/// Values are clamped per-channel to `[0, 255]`. Negative values darken,
/// positive values brighten. The practical range is roughly `-255..=255`;
/// larger magnitudes simply saturate.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_brighten(handle: *const ImageHandle, value: i32) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        // Beyond this every channel saturates, and `image` would overflow adding it.
        let value = value.clamp(-65535, 65535);
        with_image(handle, |img| into_handle(img.brighten(value))).unwrap_or(std::ptr::null_mut())
    })
}

/// Adjust contrast around the midpoint.
///
/// `c == 0.0` leaves the image unchanged. Positive values increase contrast,
/// negative values decrease it. `c` must be finite.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_adjust_contrast(handle: *const ImageHandle, c: f32) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if !c.is_finite() {
            return std::ptr::null_mut();
        }

        with_image(handle, |img| into_handle(img.adjust_contrast(c))).unwrap_or(std::ptr::null_mut())
    })
}

/// Convert to grayscale
#[unsafe(no_mangle)]
pub extern "C" fn pixer_grayscale(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| {
            // Keeps transparency and bit depth; `to_luma8` drops both.
            into_handle(img.grayscale())
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

/// Invert colors (returns new image)
#[unsafe(no_mangle)]
pub extern "C" fn pixer_invert(handle: *const ImageHandle) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        with_image(handle, |img| {
            let mut cloned = img.clone();
            cloned.invert();
            into_handle(cloned)
        })
        .unwrap_or(std::ptr::null_mut())
    })
}

// ============================================================================
// Canvas Drawing (rects, text)
// ============================================================================
//
// Unlike every op above, which transforms an already-decoded image and
// returns a *new* handle, these build a scene up by mutating one canvas in
// place (create, then draw rect, draw text, draw rect, ... then encode) -
// the natural shape for compositing something like a spreadsheet-grid
// thumbnail from scratch, and far cheaper than cloning the whole image on
// every draw call. `with_image_mut` is this section's equivalent of
// `with_image` above.
//
// Text has no shaping (no kerning pairs, no bidi, no line-breaking) - each
// call draws one line of left-to-right text starting at (x, y), top-left
// origin. That's a deliberate scope cut: this is for short single-line
// labels (table cells, headers), not a general text layout engine. Callers
// that need wrapping or truncation measure first with
// `pixer_measure_text_width` and decide what substring to draw themselves.

fn with_image_mut<R>(handle: *mut ImageHandle, f: impl FnOnce(&mut DynamicImage) -> R) -> Option<R> {
    if handle.is_null() {
        None
    } else {
        let img = unsafe { &mut *(handle as *mut DynamicImage) };
        Some(f(img))
    }
}

/// Runs `f` against `img`'s pixels as a mutable `RgbaImage`, then writes the
/// (possibly reallocated) result back into `img` as `ImageRgba8` - needed
/// because `imageproc`'s drawing functions require a concrete `RgbaImage`,
/// not the enum-dispatched `DynamicImage`, and because draws must survive
/// regardless of the canvas's original color type.
///
/// `RgbaImage`'s own `GenericImage` impl makes `Canvas::draw_pixel` a flat
/// overwrite, not an alpha blend - callers that need the `a` channel to
/// actually blend with what's underneath should use
/// `draw_on_rgba_blended` instead. This plain variant exists for
/// `pixer_draw_text`: `imageproc::drawing::draw_text_mut` already does its
/// own per-glyph blending internally (combining each glyph's
/// anti-aliasing coverage with its color's alpha) before calling
/// `Canvas::draw_pixel` with the already-blended result, so an
/// alpha-blending canvas underneath it would double-blend every edge pixel.
///
/// Takes `img`'s buffer by value rather than calling `img.to_rgba8()`
/// directly: `to_rgba8()` always allocates a fresh buffer and copies into
/// it, even when `img` is already `ImageRgba8` - which it is for every
/// canvas built by `pixer_canvas_new` and every subsequent draw call on it,
/// since this function always writes `ImageRgba8` back. Compositing many
/// rects/text runs onto one canvas (this API's whole reason to mutate in
/// place rather than clone-per-op, see the section doc comment above)
/// would otherwise still pay a full-canvas clone on every single call.
fn draw_on_rgba(img: &mut DynamicImage, f: impl FnOnce(&mut image::RgbaImage)) {
    let placeholder = DynamicImage::ImageRgba8(image::RgbaImage::new(0, 0));
    let mut buf = match std::mem::replace(img, placeholder) {
        DynamicImage::ImageRgba8(buf) => buf,
        other => other.to_rgba8(),
    };
    f(&mut buf);
    *img = DynamicImage::ImageRgba8(buf);
}

/// Like `draw_on_rgba`, but wraps the buffer in `imageproc::drawing::Blend`,
/// whose `Canvas::draw_pixel` alpha-blends the incoming color with what's
/// already there (`Pixel::blend`) instead of overwriting it outright.
///
/// `pixer_draw_filled_rect`/`pixer_draw_hollow_rect` use this -
/// `imageproc::drawing::draw_filled_rect_mut`/`draw_hollow_rect_mut` call
/// `Canvas::draw_pixel` with the raw input color and do no blending of
/// their own, so without this wrapper the `a` channel would just become
/// each painted pixel's new raw alpha, silently discarding whatever color
/// was underneath rather than blending with it. See `draw_on_rgba`'s doc
/// comment for why `pixer_draw_text` deliberately does NOT use this.
fn draw_on_rgba_blended(
    img: &mut DynamicImage,
    f: impl FnOnce(&mut imageproc::drawing::Blend<image::RgbaImage>),
) {
    let placeholder = DynamicImage::ImageRgba8(image::RgbaImage::new(0, 0));
    let buf = match std::mem::replace(img, placeholder) {
        DynamicImage::ImageRgba8(buf) => buf,
        other => other.to_rgba8(),
    };
    let mut blend = imageproc::drawing::Blend(buf);
    f(&mut blend);
    *img = DynamicImage::ImageRgba8(blend.0);
}

/// Builds a `Rect` for a draw call, or `None` if it can't be represented
/// safely.
///
/// `imageproc::rect::Rect::right()`/`bottom()` compute
/// `i32::try_from(self.width).unwrap()` (same for height) and then add that
/// to `left`/`top` - the first `unwrap()` panics outright for any
/// width/height above `i32::MAX`, and even when it doesn't, the follow-up
/// addition can itself overflow `i32` if `x`/`y` is large. Since this crate
/// has no `catch_unwind` anywhere, either panic would unwind across the
/// `extern "C"` boundary and abort the whole host process rather than
/// surface as a catchable error - so every caller-controlled rect must be
/// validated here before it's ever constructed, rather than relying on
/// `imageproc` to reject it.
fn checked_rect(x: i32, y: i32, width: u32, height: u32) -> Option<imageproc::rect::Rect> {
    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return None;
    }
    let right = (x as i64).checked_add(width as i64)?.checked_sub(1)?;
    let bottom = (y as i64).checked_add(height as i64)?.checked_sub(1)?;
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&right)
        || !(i32::MIN as i64..=i32::MAX as i64).contains(&bottom)
    {
        return None;
    }
    Some(imageproc::rect::Rect::at(x, y).of_size(width, height))
}

/// Create a blank canvas of `width` x `height`, filled with the given RGBA
/// background color. Returns null if `width` or `height` is zero, or if the
/// pixels would exceed `MAX_IMAGE_BYTES` (which also keeps both sides well
/// within `imageproc::rect::Rect`'s `i32` bounds).
#[unsafe(no_mangle)]
pub extern "C" fn pixer_canvas_new(
    width: u32,
    height: u32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) -> *mut ImageHandle {
    guard(std::ptr::null_mut(), || {
        if width == 0 || height == 0 || !fits_in_memory(width.into(), height.into(), 4) {
            return std::ptr::null_mut();
        }

        let buf = image::RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, a]));
        into_handle(DynamicImage::ImageRgba8(buf))
    })
}

/// Draw a filled rectangle onto `handle` in place. `a` alpha-blends with
/// whatever's already there rather than overwriting it outright.
///
/// `x`/`y` may be negative and the rect may extend past the canvas edge -
/// `imageproc` clips to the canvas bounds. A zero `width` or `height` is a
/// no-op, not an error. Returns `InvalidDimensions` if `width`/`height`/the
/// rect's far edge can't be represented (see `checked_rect`), rather than
/// risking a panic in `imageproc`.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_draw_filled_rect(
    handle: *mut ImageHandle,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if handle.is_null() {
            return ImageErrorCode::InvalidPointer;
        }
        if width == 0 || height == 0 {
            return ImageErrorCode::Success;
        }
        let Some(rect) = checked_rect(x, y, width, height) else {
            return ImageErrorCode::InvalidDimensions;
        };

        with_image_mut(handle, |img| {
            draw_on_rgba_blended(img, |buf| {
                imageproc::drawing::draw_filled_rect_mut(buf, rect, image::Rgba([r, g, b, a]));
            });
            ImageErrorCode::Success
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

/// Draw a 1px rectangle outline onto `handle` in place. `a` alpha-blends
/// with whatever's already there rather than overwriting it outright.
///
/// For a visually thicker border, call this (or `pixer_draw_filled_rect`
/// with a thin strip) more than once at adjacent offsets - there's no
/// `stroke_width` parameter here, matching `imageproc::drawing`'s own
/// `draw_hollow_rect_mut`, which this wraps directly. Returns
/// `InvalidDimensions` if `width`/`height`/the rect's far edge can't be
/// represented (see `checked_rect`), rather than risking a panic in
/// `imageproc`.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_draw_hollow_rect(
    handle: *mut ImageHandle,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if handle.is_null() {
            return ImageErrorCode::InvalidPointer;
        }
        if width == 0 || height == 0 {
            return ImageErrorCode::Success;
        }
        let Some(rect) = checked_rect(x, y, width, height) else {
            return ImageErrorCode::InvalidDimensions;
        };

        with_image_mut(handle, |img| {
            draw_on_rgba_blended(img, |buf| {
                // Four 1px fills, which are clipped to the canvas first;
                // `draw_hollow_rect_mut` walks the whole outline however far
                // off the canvas it goes. Corners are painted only once.
                let (left, top) = (rect.left(), rect.top());
                let (right, bottom) = (rect.right(), rect.bottom());
                let inner = height.saturating_sub(2);
                let edges = [
                    Some((left, top, width, 1)),
                    (height > 1).then_some((left, bottom, width, 1)),
                    (inner > 0).then(|| (left, top + 1, 1, inner)),
                    (inner > 0 && width > 1).then(|| (right, top + 1, 1, inner)),
                ];
                for (x, y, w, h) in edges.into_iter().flatten() {
                    let edge = imageproc::rect::Rect::at(x, y).of_size(w, h);
                    imageproc::drawing::draw_filled_rect_mut(buf, edge, image::Rgba([r, g, b, a]));
                }
            });
            ImageErrorCode::Success
        })
        .unwrap_or(ImageErrorCode::InvalidPointer)
    })
}

#[repr(C)]
pub struct FontHandle {
    _private: [u8; 0],
}

/// Load a font from in-memory TrueType/OpenType font file bytes.
///
/// Returns null if `data` is null, `len` is zero, or the bytes don't parse
/// as a font. The font data is copied, so the caller's buffer does not need
/// to outlive the returned handle.
///
/// # Safety
/// `len` must be the exact length of the readable region starting at
/// `data`; this function has no way to detect an overstated `len`; passing
/// one reads out of bounds (undefined behavior), not a graceful null return.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_font_load_from_memory(data: *const u8, len: usize) -> *mut FontHandle {
    guard(std::ptr::null_mut(), || {
        if data.is_null() || len == 0 {
            return std::ptr::null_mut();
        }

        let bytes = unsafe { slice::from_raw_parts(data, len) }.to_vec();
        match ab_glyph::FontArc::try_from_vec(bytes) {
            Ok(font) => Box::into_raw(Box::new(font)) as *mut FontHandle,
            Err(_) => std::ptr::null_mut(),
        }
    })
}

/// Free a font handle returned by `pixer_font_load_from_memory`.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_font_free(handle: *mut FontHandle) {
    if !handle.is_null() {
        unsafe {
            let _ = Box::from_raw(handle as *mut ab_glyph::FontArc);
        }
    }
}

fn with_font<R>(handle: *const FontHandle, f: impl FnOnce(&ab_glyph::FontArc) -> R) -> Option<R> {
    if handle.is_null() {
        None
    } else {
        let font = unsafe { &*(handle as *const ab_glyph::FontArc) };
        Some(f(font))
    }
}

/// Draw one line of left-to-right text onto `handle` in place, top-left
/// origin at `(x, y)`, at `size` pixels tall. No wrapping or line-breaking:
/// embedded `\n` is drawn as a glyph like any other (likely a blank box, since
/// most fonts have no visible glyph for it) rather than starting a new line.
///
/// Returns `InvalidPath` if `text` isn't valid UTF-8 (matching
/// `cstr_to_str`'s existing error mapping elsewhere in this file), and
/// `InvalidParameter` if `size` isn't finite and positive.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_draw_text(
    handle: *mut ImageHandle,
    font: *const FontHandle,
    x: i32,
    y: i32,
    size: f32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    text: *const c_char,
) -> ImageErrorCode {
    guard(ImageErrorCode::Unknown, || {
        if !size.is_finite() || size <= 0.0 || size > MAX_TEXT_SIZE {
            return ImageErrorCode::InvalidParameter;
        }
        let text = match cstr_to_str(text) {
            Ok(s) => s,
            Err(_) => return ImageErrorCode::InvalidPath,
        };

        if text.chars().count() > MAX_TEXT_CHARS {
            return ImageErrorCode::InvalidParameter;
        }

        let drew = with_font(font, |font| {
            with_image_mut(handle, |img| {
                draw_on_rgba(img, |buf| {
                    imageproc::drawing::draw_text_mut(
                        buf,
                        image::Rgba([r, g, b, a]),
                        x,
                        y,
                        ab_glyph::PxScale::from(size),
                        font,
                        &text,
                    );
                });
            })
        });

        match drew {
            Some(Some(())) => ImageErrorCode::Success,
            _ => ImageErrorCode::InvalidPointer,
        }
    })
}

/// Measure the width in pixels that `text` would occupy if drawn at `size`
/// with `pixer_draw_text`, so callers can truncate/ellipsize before drawing.
///
/// This sums each glyph's own advance width; it does not apply kerning
/// pairs, so it's a slight overestimate for most proportional fonts - fine
/// for "does this fit, or do I need to cut it shorter", not meant to be
/// pixel-exact. Returns `0.0` for empty text or a null/invalid font.
#[unsafe(no_mangle)]
pub extern "C" fn pixer_measure_text_width(
    font: *const FontHandle,
    size: f32,
    text: *const c_char,
) -> f32 {
    guard(0.0, || {
        if !size.is_finite() || size <= 0.0 {
            return 0.0;
        }
        let Ok(text) = cstr_to_str(text) else {
            return 0.0;
        };
        if text.chars().count() > MAX_TEXT_CHARS {
            // Too long to draw, so it never "fits".
            return f32::INFINITY;
        }

        with_font(font, |font| {
            use ab_glyph::{Font, ScaleFont};
            let scaled = font.as_scaled(size);
            text.chars()
                .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                .sum()
        })
        .unwrap_or(0.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes a synthetic PNG with an arbitrary color type/bit depth/
    /// interlacing combination, for exercising `try_decode_scaled_png`'s
    /// format gating without needing checked-in binary fixtures. Pixel
    /// content is an arbitrary varying fill - these tests only care about
    /// dimensions and which format/interlace combinations are accepted.
    fn encode_test_png(
        width: u32,
        height: u32,
        color_type: png::ColorType,
        bit_depth: png::BitDepth,
        interlaced: bool,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut info = png::Info::default();
        info.width = width;
        info.height = height;
        info.color_type = color_type;
        info.bit_depth = bit_depth;
        info.interlaced = interlaced;
        let mut encoder = png::Encoder::with_info(&mut buf, info).unwrap();
        if color_type == png::ColorType::Indexed {
            // A tiny palette is enough for a synthetic fixture; real
            // paletted PNGs always carry one, which is why the streaming
            // path can't just treat the index bytes as pixel samples.
            encoder.set_palette(vec![255u8, 0, 0, 0, 255, 0, 0, 0, 255]);
        }
        let mut writer = encoder.write_header().unwrap();

        let bytes_per_sample = if bit_depth == png::BitDepth::Sixteen { 2 } else { 1 };
        let channels = match color_type {
            png::ColorType::Grayscale | png::ColorType::Indexed => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
        };
        let byte_count = width as usize * height as usize * channels * bytes_per_sample;
        let data: Vec<u8> = (0..byte_count).map(|i| (i % 200 + 20) as u8).collect();
        writer.write_image_data(&data).unwrap();
        drop(writer);
        buf
    }

    #[test]
    fn scaled_png_streams_rgb8_non_interlaced() {
        let bytes = encode_test_png(400, 200, png::ColorType::Rgb, png::BitDepth::Eight, false);
        let img = try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25)
            .expect("RGB8 non-interlaced PNG should use the streaming path");
        assert!(img.width() < 400 && img.width() >= 50);
        assert!(img.height() < 200 && img.height() >= 25);
    }

    #[test]
    fn scaled_png_streams_rgba8_non_interlaced() {
        let bytes = encode_test_png(400, 200, png::ColorType::Rgba, png::BitDepth::Eight, false);
        let img = try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25)
            .expect("RGBA8 non-interlaced PNG should use the streaming path");
        assert!(img.width() < 400);
        assert_eq!(img.color(), image::ColorType::Rgba8);
    }

    #[test]
    fn scaled_png_returns_none_for_images_that_barely_shrink() {
        // Requesting a target close to the source size shouldn't produce a
        // degenerate 1-group-per-pixel "box downsample" - the general path
        // handles this better with a real filter.
        let bytes = encode_test_png(100, 100, png::ColorType::Rgb, png::BitDepth::Eight, false);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 90, 90).is_none());
    }

    #[test]
    fn scaled_png_falls_back_for_paletted() {
        let bytes = encode_test_png(400, 200, png::ColorType::Indexed, png::BitDepth::Eight, false);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25).is_none());
    }

    #[test]
    fn scaled_png_falls_back_for_16bit() {
        let bytes = encode_test_png(400, 200, png::ColorType::Rgb, png::BitDepth::Sixteen, false);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25).is_none());
    }

    #[test]
    fn scaled_png_falls_back_for_grayscale() {
        let bytes = encode_test_png(400, 200, png::ColorType::Grayscale, png::BitDepth::Eight, false);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25).is_none());
    }

    #[test]
    fn scaled_png_falls_back_for_grayscale_alpha() {
        let bytes =
            encode_test_png(400, 200, png::ColorType::GrayscaleAlpha, png::BitDepth::Eight, false);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25).is_none());
    }

    #[test]
    fn scaled_png_falls_back_for_adam7_interlaced() {
        let bytes = encode_test_png(400, 200, png::ColorType::Rgb, png::BitDepth::Eight, true);
        assert!(try_decode_scaled_png(Cursor::new(bytes.as_slice()), 50, 25).is_none());
    }

    #[test]
    fn fallback_formats_still_decode_correctly_via_the_general_path() {
        // The streaming fast path bailing must never mean the image is
        // undecodable - it must fall through to a correct full decode.
        //
        // Adam7-interlaced is deliberately not covered here: `write_image_data`
        // expects pixel data pre-arranged into Adam7 pass order when
        // `info.interlaced` is set, which `encode_test_png`'s plain raster
        // fill doesn't do - `scaled_png_falls_back_for_adam7_interlaced`
        // covers the actually load-bearing behavior (the fast path declines
        // it) using the same encoder without asserting a correct full
        // decode of that malformed fixture.
        for (color_type, bit_depth) in [
            (png::ColorType::Indexed, png::BitDepth::Eight),
            (png::ColorType::Rgb, png::BitDepth::Sixteen),
            (png::ColorType::Grayscale, png::BitDepth::Eight),
            (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight),
        ] {
            let bytes = encode_test_png(64, 32, color_type, bit_depth, false);
            assert!(
                try_decode_scaled(&bytes, 16, 16).is_none(),
                "expected streaming fast path to bail for {color_type:?}/{bit_depth:?}"
            );
            let full = image::load_from_memory(&bytes).unwrap_or_else(|e| {
                panic!("fallback full decode must still succeed for {color_type:?}/{bit_depth:?}: {e}")
            });
            assert_eq!((full.width(), full.height()), (64, 32));
        }
    }

    #[test]
    fn dispatch_ignores_non_png_non_jpeg_bytes() {
        assert!(try_decode_scaled(b"not an image", 50, 50).is_none());
    }

    /// Wraps `tag`+length-prefixed `data` as a RIFF sub-chunk, padding with a
    /// zero byte if `data` has odd length (RIFF chunks are 16-bit aligned).
    fn build_riff_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::with_capacity(8 + data.len() + 1);
        chunk.extend_from_slice(tag);
        chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chunk.extend_from_slice(data);
        if data.len() % 2 == 1 {
            chunk.push(0);
        }
        chunk
    }

    /// Encodes a synthetic single-frame WebP via libwebp's own one-shot
    /// encoder, for exercising `try_decode_scaled_webp` without needing
    /// checked-in binary fixtures. Pixel content is an arbitrary varying
    /// fill - these tests only care about dimensions/color type.
    fn encode_test_webp_rgb(width: u32, height: u32) -> Vec<u8> {
        let stride = width as usize * 3;
        let pixels: Vec<u8> = (0..stride * height as usize).map(|i| (i % 200 + 20) as u8).collect();
        let mut out: *mut u8 = std::ptr::null_mut();
        let len = unsafe {
            libwebp_sys::WebPEncodeRGB(
                pixels.as_ptr(),
                width as i32,
                height as i32,
                stride as i32,
                75.0,
                &mut out,
            )
        };
        assert!(len > 0 && !out.is_null(), "WebPEncodeRGB failed");
        let bytes = unsafe { slice::from_raw_parts(out, len) }.to_vec();
        unsafe { libwebp_sys::WebPFree(out as *mut _) };
        bytes
    }

    fn encode_test_webp_rgba(width: u32, height: u32) -> Vec<u8> {
        let stride = width as usize * 4;
        let pixels: Vec<u8> = (0..stride * height as usize)
            .map(|i| if i % 4 == 3 { 128 } else { (i % 200 + 20) as u8 })
            .collect();
        let mut out: *mut u8 = std::ptr::null_mut();
        let len = unsafe {
            libwebp_sys::WebPEncodeRGBA(
                pixels.as_ptr(),
                width as i32,
                height as i32,
                stride as i32,
                75.0,
                &mut out,
            )
        };
        assert!(len > 0 && !out.is_null(), "WebPEncodeRGBA failed");
        let bytes = unsafe { slice::from_raw_parts(out, len) }.to_vec();
        unsafe { libwebp_sys::WebPFree(out as *mut _) };
        bytes
    }

    /// Hand-assembles a minimal spec-compliant single-frame *animated* WebP
    /// (VP8X with the animation bit set, an ANIM chunk, and one ANMF frame
    /// wrapping a real encoded VP8 bitstream) - `libwebp-sys` only exposes
    /// the low-level `WebPAnimEncoder*` C API, and hand-building the
    /// container directly is simpler than wiring that up correctly for a
    /// single test fixture.
    fn encode_test_animated_webp(width: u32, height: u32) -> Vec<u8> {
        let single_frame = encode_test_webp_rgb(width, height);
        // single_frame is a full RIFF file: "RIFF" + size(4) + "WEBP" + the
        // "VP8 " sub-chunk (tag+size+data[+pad]) - everything from byte 12
        // onward *is* that sub-chunk, ready to embed inside an ANMF frame.
        let vp8_chunk = single_frame[12..].to_vec();

        let w_minus1 = (width - 1).to_le_bytes();
        let h_minus1 = (height - 1).to_le_bytes();

        let mut anmf_payload = Vec::new();
        anmf_payload.extend_from_slice(&[0, 0, 0]); // frame x
        anmf_payload.extend_from_slice(&[0, 0, 0]); // frame y
        anmf_payload.extend_from_slice(&w_minus1[..3]);
        anmf_payload.extend_from_slice(&h_minus1[..3]);
        anmf_payload.extend_from_slice(&100u32.to_le_bytes()[..3]); // duration (ms)
        anmf_payload.push(0); // reserved + blending/dispose flags
        anmf_payload.extend_from_slice(&vp8_chunk);
        let anmf_chunk = build_riff_chunk(b"ANMF", &anmf_payload);

        let mut vp8x_payload = Vec::new();
        vp8x_payload.push(0x02); // bit 1: has-animation
        vp8x_payload.extend_from_slice(&[0, 0, 0]); // reserved
        vp8x_payload.extend_from_slice(&w_minus1[..3]);
        vp8x_payload.extend_from_slice(&h_minus1[..3]);
        let vp8x_chunk = build_riff_chunk(b"VP8X", &vp8x_payload);

        let mut anim_payload = Vec::new();
        anim_payload.extend_from_slice(&[0, 0, 0, 0]); // background color
        anim_payload.extend_from_slice(&1u16.to_le_bytes()); // loop count
        let anim_chunk = build_riff_chunk(b"ANIM", &anim_payload);

        let mut body = Vec::new();
        body.extend_from_slice(b"WEBP");
        body.extend_from_slice(&vp8x_chunk);
        body.extend_from_slice(&anim_chunk);
        body.extend_from_slice(&anmf_chunk);

        let mut file = Vec::new();
        file.extend_from_slice(b"RIFF");
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    #[test]
    fn scaled_webp_streams_rgb() {
        let bytes = encode_test_webp_rgb(400, 200);
        let img = try_decode_scaled_webp(&bytes, 50, 25)
            .expect("non-animated RGB WebP should use the scaled decode path");
        assert!(img.width() <= 400 && img.width() >= 50);
        assert!(img.height() <= 200 && img.height() >= 25);
        assert_eq!(img.color(), image::ColorType::Rgb8);
    }

    #[test]
    fn scaled_webp_streams_rgba_when_source_has_alpha() {
        let bytes = encode_test_webp_rgba(400, 200);
        let img = try_decode_scaled_webp(&bytes, 50, 25)
            .expect("non-animated RGBA WebP should use the scaled decode path");
        assert_eq!(img.color(), image::ColorType::Rgba8);
    }

    #[test]
    fn scaled_webp_returns_none_when_target_not_smaller() {
        let bytes = encode_test_webp_rgb(100, 100);
        assert!(try_decode_scaled_webp(&bytes, 200, 200).is_none());
        assert!(try_decode_scaled_webp(&bytes, 100, 100).is_none());
    }

    #[test]
    fn scaled_webp_falls_back_for_animation() {
        let bytes = encode_test_animated_webp(64, 32);
        assert!(
            try_decode_scaled_webp(&bytes, 16, 16).is_none(),
            "scaled decode must decline animated WebP rather than silently dropping frames"
        );
        assert!(
            try_decode_scaled(&bytes, 16, 16).is_none(),
            "dispatch must also decline via the general try_decode_scaled entry point"
        );
        let full = image::load_from_memory(&bytes)
            .expect("fallback full decode must still succeed for animated WebP");
        assert_eq!((full.width(), full.height()), (64, 32));
    }

    #[test]
    fn dispatch_recognizes_webp_magic() {
        let bytes = encode_test_webp_rgb(400, 200);
        let img = try_decode_scaled(&bytes, 50, 25).expect("dispatch should route WebP bytes to the scaled WebP path");
        assert!(img.width() <= 400 && img.height() <= 200);
    }

    /// Builds a synthetic RGB `DynamicImage` with enough spatial variation
    /// (a smooth gradient plus per-pixel noise) that lossy compression has
    /// something real to gain over lossless - a flat-color image compresses
    /// to almost nothing either way and wouldn't exercise the size
    /// difference this test checks for.
    fn synthetic_photo_like_image(width: u32, height: u32) -> DynamicImage {
        let mut pixels = vec![0u8; (width * height * 3) as usize];
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 3) as usize;
                let noise = ((x.wrapping_mul(2654435761).wrapping_add(y.wrapping_mul(40503))) % 37) as u8;
                pixels[idx] = ((x * 255 / width.max(1)) as u8).wrapping_add(noise);
                pixels[idx + 1] = ((y * 255 / height.max(1)) as u8).wrapping_add(noise);
                pixels[idx + 2] = (((x + y) * 255 / (width + height).max(1)) as u8).wrapping_add(noise);
            }
        }
        DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(width, height, pixels)
                .expect("width/height/pixels length must agree"),
        )
    }

    #[test]
    fn webp_lossy_encode_roundtrips_and_beats_lossless_size_at_quality_80() {
        let img = synthetic_photo_like_image(256, 256);

        // Lossless, via the existing shipped `pixer_write_to` code path
        // (the `image` crate's own built-in WebP encoder, which has no lossy
        // mode at all).
        let mut lossless_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut lossless_bytes), ImageFormat::WebP)
            .expect("lossless WebP encode via the image crate should succeed");

        // Lossy, via the new libwebp-backed path.
        let lossy_bytes = write_to_webp_lossy(&img, 80)
            .unwrap_or_else(|_| panic!("lossy WebP encode via libwebp should succeed"));

        assert!(!lossy_bytes.is_empty());
        assert!(
            lossy_bytes.len() < lossless_bytes.len(),
            "expected lossy WebP ({} bytes) to be meaningfully smaller than lossless WebP \
             ({} bytes) for a photo-like source at quality=80",
            lossy_bytes.len(),
            lossless_bytes.len(),
        );

        // Round-trip: the encoded lossy bytes must decode back correctly,
        // via the same general-purpose decode path already shipped
        // (`image::load_from_memory_with_format`, which `pixer_load*`
        // ultimately calls into) - confirming this is real, valid WebP and
        // not just an opaque blob.
        let decoded = image::load_from_memory_with_format(&lossy_bytes, ImageFormat::WebP)
            .expect("lossy WebP output must decode correctly");
        assert_eq!(decoded.width(), 256);
        assert_eq!(decoded.height(), 256);
        assert_eq!(decoded.color(), image::ColorType::Rgb8);
    }

    #[test]
    fn webp_lossy_encode_preserves_alpha_via_rgba_path() {
        let width = 64u32;
        let height = 64u32;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for i in 0..(width * height) as usize {
            pixels[i * 4] = (i % 256) as u8;
            pixels[i * 4 + 1] = ((i * 3) % 256) as u8;
            pixels[i * 4 + 2] = ((i * 7) % 256) as u8;
            pixels[i * 4 + 3] = if i % 2 == 0 { 255 } else { 128 };
        }
        let img = DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(width, height, pixels).unwrap(),
        );

        let lossy_bytes = write_to_webp_lossy(&img, 80)
            .unwrap_or_else(|_| panic!("RGBA lossy encode should succeed"));
        let decoded = image::load_from_memory_with_format(&lossy_bytes, ImageFormat::WebP)
            .expect("RGBA lossy WebP output must decode correctly");
        assert_eq!((decoded.width(), decoded.height()), (width, height));
        assert_eq!(decoded.color(), image::ColorType::Rgba8);
    }

    #[test]
    fn webp_lossy_encode_rejects_quality_above_100_via_ffi_entrypoint() {
        let img = synthetic_photo_like_image(8, 8);
        let handle = into_handle(img);
        let mut out_data: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        let result = pixer_write_to_webp_lossy(handle, 101, &mut out_data, &mut out_len);
        assert!(matches!(result, ImageErrorCode::InvalidParameter));
        pixer_free(handle);
    }

    // ------------------------------------------------------------------------
    // Canvas drawing
    // ------------------------------------------------------------------------

    fn test_font() -> *mut FontHandle {
        const BYTES: &[u8] = include_bytes!("../test-assets/DejaVuSans.ttf");
        let handle = pixer_font_load_from_memory(BYTES.as_ptr(), BYTES.len());
        assert!(!handle.is_null(), "bundled test font must load");
        handle
    }

    fn canvas_pixel(handle: *const ImageHandle, x: u32, y: u32) -> image::Rgba<u8> {
        with_image(handle, |img| img.to_rgba8().get_pixel(x, y).to_owned()).unwrap()
    }

    #[test]
    fn canvas_new_fills_background_color() {
        let handle = pixer_canvas_new(10, 8, 10, 20, 30, 255);
        assert!(!handle.is_null());
        assert_eq!(canvas_pixel(handle, 0, 0), image::Rgba([10, 20, 30, 255]));
        assert_eq!(canvas_pixel(handle, 9, 7), image::Rgba([10, 20, 30, 255]));
        pixer_free(handle);
    }

    #[test]
    fn canvas_new_rejects_zero_dimensions() {
        assert!(pixer_canvas_new(0, 8, 0, 0, 0, 255).is_null());
        assert!(pixer_canvas_new(8, 0, 0, 0, 0, 255).is_null());
    }

    #[test]
    fn canvas_new_rejects_dimensions_above_i32_max() {
        let too_big = i32::MAX as u32 + 1;
        assert!(pixer_canvas_new(too_big, 8, 0, 0, 0, 255).is_null());
        assert!(pixer_canvas_new(8, too_big, 0, 0, 0, 255).is_null());
    }

    #[test]
    fn draw_filled_rect_paints_only_its_bounds() {
        let handle = pixer_canvas_new(10, 10, 255, 255, 255, 255);
        let result = pixer_draw_filled_rect(handle, 2, 2, 4, 4, 255, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::Success));

        // Inside the rect: red.
        assert_eq!(canvas_pixel(handle, 2, 2), image::Rgba([255, 0, 0, 255]));
        assert_eq!(canvas_pixel(handle, 5, 5), image::Rgba([255, 0, 0, 255]));
        // Outside the rect: untouched white background.
        assert_eq!(canvas_pixel(handle, 0, 0), image::Rgba([255, 255, 255, 255]));
        assert_eq!(canvas_pixel(handle, 6, 2), image::Rgba([255, 255, 255, 255]));

        pixer_free(handle);
    }

    #[test]
    fn draw_filled_rect_clips_to_canvas_bounds_instead_of_erroring() {
        let handle = pixer_canvas_new(4, 4, 255, 255, 255, 255);
        // Extends well past the canvas on every side - must not panic or
        // corrupt memory, matching imageproc's own clipping behavior.
        let result = pixer_draw_filled_rect(handle, -5, -5, 20, 20, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::Success));
        assert_eq!(canvas_pixel(handle, 0, 0), image::Rgba([0, 0, 0, 255]));
        pixer_free(handle);
    }

    #[test]
    fn draw_filled_rect_null_handle_reports_invalid_pointer() {
        let result = pixer_draw_filled_rect(std::ptr::null_mut(), 0, 0, 2, 2, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::InvalidPointer));
    }

    #[test]
    fn draw_filled_rect_null_handle_with_zero_size_still_reports_invalid_pointer() {
        // The zero-size no-op shortcut must not bypass the null-handle check.
        let result = pixer_draw_filled_rect(std::ptr::null_mut(), 0, 0, 0, 0, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::InvalidPointer));
    }

    #[test]
    fn draw_filled_rect_rejects_oversized_dimensions_instead_of_panicking() {
        let handle = pixer_canvas_new(4, 4, 255, 255, 255, 255);
        let too_big = i32::MAX as u32 + 1;
        let result = pixer_draw_filled_rect(handle, 0, 0, too_big, 4, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::InvalidDimensions));
        pixer_free(handle);
    }

    #[test]
    fn draw_filled_rect_blends_semi_transparent_color_with_background() {
        let handle = pixer_canvas_new(4, 4, 0, 0, 255, 255); // opaque blue background
        let result = pixer_draw_filled_rect(handle, 0, 0, 4, 4, 255, 0, 0, 128);
        assert!(matches!(result, ImageErrorCode::Success));

        let mut expected = image::Rgba([0, 0, 255, 255]);
        expected.blend(&image::Rgba([255, 0, 0, 128]));
        let actual = canvas_pixel(handle, 0, 0);
        assert_eq!(actual, expected, "a=128 must blend with the blue background, not overwrite it");
        assert_ne!(
            actual,
            image::Rgba([255, 0, 0, 128]),
            "the raw drawn color must not land on the canvas unblended"
        );

        pixer_free(handle);
    }

    #[test]
    fn draw_hollow_rect_paints_border_not_interior() {
        let handle = pixer_canvas_new(10, 10, 255, 255, 255, 255);
        let result = pixer_draw_hollow_rect(handle, 2, 2, 5, 5, 0, 0, 255, 255);
        assert!(matches!(result, ImageErrorCode::Success));

        // Border pixel: blue.
        assert_eq!(canvas_pixel(handle, 2, 2), image::Rgba([0, 0, 255, 255]));
        // Interior pixel: untouched white.
        assert_eq!(canvas_pixel(handle, 4, 4), image::Rgba([255, 255, 255, 255]));

        pixer_free(handle);
    }

    #[test]
    fn draw_hollow_rect_null_handle_with_zero_size_still_reports_invalid_pointer() {
        let result = pixer_draw_hollow_rect(std::ptr::null_mut(), 0, 0, 0, 0, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::InvalidPointer));
    }

    #[test]
    fn draw_hollow_rect_rejects_oversized_dimensions_instead_of_panicking() {
        let handle = pixer_canvas_new(4, 4, 255, 255, 255, 255);
        let too_big = i32::MAX as u32 + 1;
        let result = pixer_draw_hollow_rect(handle, 0, 0, 4, too_big, 0, 0, 0, 255);
        assert!(matches!(result, ImageErrorCode::InvalidDimensions));
        pixer_free(handle);
    }

    #[test]
    fn draw_hollow_rect_blends_semi_transparent_color_with_background() {
        let handle = pixer_canvas_new(10, 10, 0, 0, 255, 255); // opaque blue background
        let result = pixer_draw_hollow_rect(handle, 2, 2, 5, 5, 255, 0, 0, 128);
        assert!(matches!(result, ImageErrorCode::Success));

        let mut expected = image::Rgba([0, 0, 255, 255]);
        expected.blend(&image::Rgba([255, 0, 0, 128]));
        // (4, 2) is the midpoint of the top edge, not a corner -
        // `draw_hollow_rect_mut` draws each corner via two line segments
        // that both pass through it, so a corner pixel gets blended twice
        // (an imageproc characteristic, not this blend fix) and isn't a
        // clean single-blend sample.
        let actual = canvas_pixel(handle, 4, 2);
        assert_eq!(actual, expected, "a=128 must blend with the blue background, not overwrite it");

        pixer_free(handle);
    }

    #[test]
    fn font_load_from_memory_rejects_garbage_bytes() {
        let garbage = [0u8, 1, 2, 3, 4];
        let handle = pixer_font_load_from_memory(garbage.as_ptr(), garbage.len());
        assert!(handle.is_null());
    }

    #[test]
    fn font_load_from_memory_rejects_empty() {
        assert!(pixer_font_load_from_memory(std::ptr::null(), 0).is_null());
    }

    #[test]
    fn draw_text_changes_pixels_in_its_area() {
        let canvas = pixer_canvas_new(100, 40, 255, 255, 255, 255);
        let font = test_font();
        let text = CString::new("Hi").unwrap();

        let result =
            pixer_draw_text(canvas, font, 5, 5, 24.0, 0, 0, 0, 255, text.as_ptr());
        assert!(matches!(result, ImageErrorCode::Success));

        let changed = with_image(canvas, |img| {
            let buf = img.to_rgba8();
            buf.pixels().any(|p| *p != image::Rgba([255, 255, 255, 255]))
        })
        .unwrap();
        assert!(changed, "drawing text must change at least one pixel");

        pixer_font_free(font);
        pixer_free(canvas);
    }

    #[test]
    fn draw_text_rejects_non_finite_or_non_positive_size() {
        let canvas = pixer_canvas_new(10, 10, 255, 255, 255, 255);
        let font = test_font();
        let text = CString::new("x").unwrap();

        for size in [0.0f32, -1.0, f32::NAN, f32::INFINITY] {
            let result = pixer_draw_text(canvas, font, 0, 0, size, 0, 0, 0, 255, text.as_ptr());
            assert!(matches!(result, ImageErrorCode::InvalidParameter), "size={size}");
        }

        pixer_font_free(font);
        pixer_free(canvas);
    }

    #[test]
    fn measure_text_width_grows_with_more_characters() {
        let font = test_font();
        let short = CString::new("a").unwrap();
        let long = CString::new("abcdefgh").unwrap();

        let short_width = pixer_measure_text_width(font, 24.0, short.as_ptr());
        let long_width = pixer_measure_text_width(font, 24.0, long.as_ptr());

        assert!(short_width > 0.0);
        assert!(long_width > short_width);

        pixer_font_free(font);
    }

    #[test]
    fn measure_text_width_empty_or_null_font_is_zero() {
        let empty = CString::new("").unwrap();
        let font = test_font();
        assert_eq!(pixer_measure_text_width(font, 24.0, empty.as_ptr()), 0.0);
        assert_eq!(
            pixer_measure_text_width(std::ptr::null(), 24.0, empty.as_ptr()),
            0.0
        );
        pixer_font_free(font);
    }

    fn encode(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn solid(width: u32, height: u32, pixel: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, height, image::Rgb(pixel)))
    }

    /// A JPEG stored 40x20 and tagged EXIF orientation 6, so upright it is 20x40.
    fn rotated_jpeg() -> Vec<u8> {
        let jpeg = encode(&solid(40, 20, [90, 90, 90]), ImageFormat::Jpeg);
        let mut bytes = jpeg[..2].to_vec();
        bytes.extend_from_slice(&[0xFF, 0xE1, 0, 34]);
        bytes.extend_from_slice(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01");
        bytes.extend_from_slice(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
        bytes.extend_from_slice(&jpeg[2..]);
        bytes
    }

    #[test]
    fn exif_orientation_is_applied_on_every_load_path() {
        let bytes = rotated_jpeg();
        let full = load_upright(&bytes).unwrap();
        assert_eq!((full.width(), full.height()), (20, 40));

        // Covering 5x20 upright needs half scale; unswapped targets would not.
        let scaled = try_decode_scaled(&bytes, 5, 20).unwrap();
        assert_eq!((scaled.width(), scaled.height()), (10, 20));

        let metadata = read_metadata_from_reader(ImageReader::new(Cursor::new(&bytes[..])))
            .ok()
            .unwrap();
        assert_eq!((metadata.width, metadata.height), (20, 40));
    }

    #[test]
    fn file_format_comes_from_content_not_extension() {
        let path = std::env::temp_dir().join(format!("pixer_png_{}.jpg", std::process::id()));
        std::fs::write(&path, encode(&solid(8, 8, [1, 2, 3]), ImageFormat::Png)).unwrap();
        let loaded = open_upright(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap().width(), 8);
    }

    #[test]
    fn scaled_png_covers_the_target_for_any_aspect_ratio() {
        for (w, h) in [(4000, 1000), (1000, 4000)] {
            let bytes = encode(&solid(w, h, [1, 2, 3]), ImageFormat::Png);
            let img = try_decode_scaled(&bytes, 200, 200).unwrap();
            assert!(img.width() >= 400 && img.height() >= 400, "{}x{}", img.width(), img.height());
        }
    }

    #[test]
    fn scaled_png_does_not_overflow_on_large_boxes() {
        let bytes = encode(&solid(9000, 9000, [255, 255, 255]), ImageFormat::Png);
        let img = try_decode_scaled(&bytes, 1, 1).unwrap();
        assert!(img.to_rgb8().pixels().all(|p| p.0 == [255, 255, 255]));
    }

    #[test]
    fn scaled_png_ignores_the_colour_of_transparent_pixels() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(400, 400, |x, _| {
            image::Rgba(if x % 2 == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 0] })
        }));
        let scaled = try_decode_scaled(&encode(&img, ImageFormat::Png), 50, 50).unwrap();
        assert_eq!(scaled.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 127]);
    }

    #[test]
    fn scaled_png_leaves_trns_transparency_to_the_full_decode() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 400, 400);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_trns(vec![0u8, 10, 0, 20, 0, 30]);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[10u8, 20, 30].repeat(400 * 400)).unwrap();
        drop(writer);
        assert!(try_decode_scaled(&bytes, 50, 50).is_none());
    }

    #[test]
    fn oversized_requests_are_refused_instead_of_allocating() {
        assert!(pixer_canvas_new(200_000, 200_000, 0, 0, 0, 0).is_null());
        assert!(pixer_canvas_new(u32::MAX, u32::MAX, 0, 0, 0, 0).is_null());

        let small = pixer_canvas_new(10, 10, 0, 0, 0, 0);
        assert!(!small.is_null());
        assert!(pixer_resize(small, 200_000, 200_000, FilterTypeEnum::Nearest).is_null());
        assert!(pixer_resize_exact(small, 200_000, 200_000, FilterTypeEnum::Nearest).is_null());
        // Huge bounds are fine when the fitted result is small.
        let wide = pixer_canvas_new(100, 1, 0, 0, 0, 0);
        let fitted = pixer_resize(wide, 200, u32::MAX, FilterTypeEnum::Nearest);
        assert!(!fitted.is_null());
        for handle in [small, wide, fitted] {
            pixer_free(handle);
        }
    }

    #[test]
    fn resize_refuses_a_working_buffer_that_would_not_fit() {
        let thin = pixer_canvas_new(20_000, 1, 0, 0, 0, 0);
        assert!(pixer_resize_exact(thin, 1, 100_000_000, FilterTypeEnum::Nearest).is_null());
        pixer_free(thin);
    }

    #[test]
    fn blur_handles_extreme_sigma() {
        let canvas = pixer_canvas_new(16, 16, 9, 9, 9, 255);
        for sigma in [f32::MIN_POSITIVE / 2.0, 1e-30] {
            let out = pixer_blur(canvas, sigma);
            let pixel = with_image(out, |img| img.to_rgba8().get_pixel(0, 0).0).unwrap();
            assert_eq!(pixel, [9, 9, 9, 255]);
            pixer_free(out);
        }
        for sigma in [1e5, f32::INFINITY, f32::NAN, -1.0] {
            assert!(pixer_blur(canvas, sigma).is_null());
        }
        pixer_free(canvas);
    }

    #[test]
    fn hollow_rect_outlines_once_and_ignores_off_canvas_length() {
        let canvas = pixer_canvas_new(10, 10, 0, 0, 0, 255);
        pixer_draw_hollow_rect(canvas, 1, 1, 4, 4, 255, 255, 255, 128);
        let img = with_image(canvas, |img| img.to_rgba8()).unwrap();
        // Corners and edges get exactly one blend; the inside none.
        assert_eq!(img.get_pixel(1, 1), img.get_pixel(2, 1));
        assert_eq!(img.get_pixel(4, 4), img.get_pixel(1, 2));
        assert_eq!(img.get_pixel(2, 2).0, [0, 0, 0, 255]);

        let started = std::time::Instant::now();
        pixer_draw_hollow_rect(canvas, -5, -5, i32::MAX as u32, i32::MAX as u32, 1, 1, 1, 255);
        assert!(started.elapsed().as_secs() < 1);
        pixer_free(canvas);
    }

    #[test]
    fn guard_turns_a_panic_into_the_fallback() {
        assert_eq!(guard(7, || panic!("boom")), 7);
    }


    #[test]
    fn every_pixel_layout_encodes_to_every_format() {
        use DynamicImage as D;
        let base = D::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 8, 7, 200])));
        let layouts = [
            D::ImageLuma8(base.to_luma8()),
            D::ImageLumaA8(base.to_luma_alpha8()),
            D::ImageRgb8(base.to_rgb8()),
            D::ImageLuma16(base.to_luma16()),
            D::ImageLumaA16(base.to_luma_alpha16()),
            D::ImageRgb16(base.to_rgb16()),
            D::ImageRgba16(base.to_rgba16()),
            D::ImageRgb32F(base.to_rgb32f()),
            D::ImageRgba32F(base.to_rgba32f()),
            base.clone(),
        ];
        for image in layouts {
            let color = image.color();
            let handle = into_handle(image);
            for code in 0..7 {
                let format = [
                    ImageFormatEnum::Png,
                    ImageFormatEnum::Jpeg,
                    ImageFormatEnum::Gif,
                    ImageFormatEnum::WebP,
                    ImageFormatEnum::Bmp,
                    ImageFormatEnum::Ico,
                    ImageFormatEnum::Tiff,
                ]
                .into_iter()
                .nth(code)
                .unwrap();
                let (mut data, mut len) = (std::ptr::null_mut(), 0);
                let result = pixer_write_to(handle, format, &mut data, &mut len);
                assert_eq!(result as u32, 0, "{color:?} to format {code}");
                pixer_free_buffer(data, len);
            }
            pixer_free(handle);
        }
    }

    #[test]
    fn overlong_text_is_refused() {
        let font = include_bytes!("../test-assets/DejaVuSans.ttf");
        let font = pixer_font_load_from_memory(font.as_ptr(), font.len());
        let canvas = pixer_canvas_new(8, 8, 0, 0, 0, 255);
        let text = CString::new("W".repeat(MAX_TEXT_CHARS + 1)).unwrap();
        let result = pixer_draw_text(canvas, font, 0, 0, 8.0, 1, 1, 1, 255, text.as_ptr());
        assert_eq!(result as u32, ImageErrorCode::InvalidParameter as u32);
        assert!(pixer_measure_text_width(font, 8.0, text.as_ptr()).is_infinite());
        pixer_font_free(font);
        pixer_free(canvas);
    }


    #[test]
    fn header_only_metadata_reports_the_real_color_type() {
        let bytes = encode(&solid(4, 4, [1, 2, 3]), ImageFormat::Png);
        let metadata = read_metadata_from_reader(ImageReader::new(Cursor::new(&bytes[..])))
            .ok()
            .unwrap();
        assert_eq!(metadata.color_type, 2);
    }

}

#[cfg(test)]
#[path = "ffi_tests.rs"]
mod behaviour;
