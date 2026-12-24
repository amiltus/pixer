#ifndef FAST_IMAGE_H
#define FAST_IMAGE_H

#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

/**
 * Image container format used for both decoding and encoding.
 */
enum ImageFormatEnum
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint32_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  /**
   * Portable Network Graphics — lossless, alpha supported.
   */
  Png = 0,
  /**
   * JPEG — lossy, no alpha. Quality is configurable on encode.
   */
  Jpeg = 1,
  /**
   * Graphics Interchange Format — palette-based, supports animation
   * (single-frame only via this API).
   */
  Gif = 2,
  /**
   * WebP — lossy or lossless, alpha supported.
   */
  WebP = 3,
  /**
   * Windows Bitmap — uncompressed, large files.
   */
  Bmp = 4,
  /**
   * Windows Icon — multi-resolution container.
   */
  Ico = 5,
  /**
   * Tagged Image File Format — typically lossless.
   */
  Tiff = 6,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ImageFormatEnum ImageFormatEnum;
#else
typedef uint32_t ImageFormatEnum;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

/**
 * Error code returned through `out_error` pointers and as the result of
 * operations that don't return a handle.
 */
enum ImageErrorCode
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint32_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  /**
   * The operation succeeded.
   */
  Success = 0,
  /**
   * The provided path is empty, malformed, or refers to a non-existent file.
   */
  InvalidPath = 1,
  /**
   * The image format is not recognised or not supported by this build.
   */
  UnsupportedFormat = 2,
  /**
   * The image bytes are corrupt or do not match the expected format.
   */
  DecodingError = 3,
  /**
   * Encoding the image to the requested format failed.
   */
  EncodingError = 4,
  /**
   * An underlying I/O operation (read/write) failed.
   */
  IoError = 5,
  /**
   * Width, height, or crop bounds are zero or exceed the image.
   */
  InvalidDimensions = 6,
  /**
   * A handle or output pointer was null, or the image has been freed.
   */
  InvalidPointer = 7,
  /**
   * A scalar parameter (e.g. JPEG quality, blur sigma) is out of range.
   */
  InvalidParameter = 8,
  /**
   * An unclassified error occurred.
   */
  Unknown = 99,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ImageErrorCode ImageErrorCode;
#else
typedef uint32_t ImageErrorCode;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

/**
 * Sampling filter used when resizing.
 *
 * Quality and cost roughly increase from top to bottom; `Lanczos3` is the
 * default and produces the sharpest results, `Nearest` is the fastest.
 */
enum FilterTypeEnum
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint32_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  /**
   * Nearest-neighbour. Fastest, blocky output. Good for pixel art.
   */
  Nearest = 0,
  /**
   * Linear (a.k.a. bilinear). Cheap, slightly blurry.
   */
  Triangle = 1,
  /**
   * Catmull-Rom cubic. Sharper than `Triangle`, can ring on edges.
   */
  CatmullRom = 2,
  /**
   * Gaussian. Soft output, useful for downscaling without aliasing.
   */
  Gaussian = 3,
  /**
   * Lanczos with `a = 3`. Highest quality, slowest. Default.
   */
  Lanczos3 = 4,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum FilterTypeEnum FilterTypeEnum;
#else
typedef uint32_t FilterTypeEnum;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

typedef struct ImageHandle {
  uint8_t _private[0];
} ImageHandle;

typedef struct ImageMetadata {
  uint32_t width;
  uint32_t height;
  uint8_t color_type;
  /**
   * Matches [`ImageFormatEnum`]'s discriminants; `255` means the format
   * is unknown or not applicable (e.g. metadata read from an already-
   * decoded [`ImageHandle`], which no longer carries its source format).
   */
  uint8_t format;
} ImageMetadata;

typedef struct FontHandle {
  uint8_t _private[0];
} FontHandle;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

/**
 * Free a string allocated by Rust
 */
void pixer_free_string(char *ptr);

/**
 * Free image data buffer
 */
void pixer_free_buffer(uint8_t *ptr, uintptr_t len);

/**
 * Version of the C API. Increment whenever an export is added or changed, so
 * an outdated binary is reported as such rather than failing on first use of
 * whatever it lacks. Must match `pixerAbiVersion` in Dart.
 */
uint32_t pixer_abi_version(void);

/**
 * Size in bytes of the image's pixel buffer, or 0 for a null handle.
 */
uintptr_t pixer_image_byte_length(const struct ImageHandle *handle);

/**
 * Free an image handle
 */
void pixer_free(struct ImageHandle *handle);

/**
 * Load an image from a file path
 * Returns null on error
 */
struct ImageHandle *pixer_load(const char *path);

/**
 * Load an image from memory buffer
 */
struct ImageHandle *pixer_load_from_memory(const uint8_t *data, uintptr_t len);

/**
 * Load an image from memory with specific format
 */
struct ImageHandle *pixer_load_from_memory_with_format(const uint8_t *data,
                                                       uintptr_t len,
                                                       ImageFormatEnum format);

/**
 * Load an image from a file path with error code output
 */
struct ImageHandle *pixer_load_with_error(const char *path, ImageErrorCode *out_error);

/**
 * Load an image from memory buffer with error code output
 */
struct ImageHandle *pixer_load_from_memory_with_error(const uint8_t *data,
                                                      uintptr_t len,
                                                      ImageErrorCode *out_error);

/**
 * Load an image from memory with specific format and error code output
 */
struct ImageHandle *pixer_load_from_memory_with_format_and_error(const uint8_t *data,
                                                                 uintptr_t len,
                                                                 ImageFormatEnum format,
                                                                 ImageErrorCode *out_error);

/**
 * Loads an image from memory, decoding at a reduced resolution suited to
 * `(target_width, target_height)` when the source is a JPEG or PNG.
 *
 * This exists for thumbnail generation: a JPEG's DCT structure and a PNG's
 * scanline structure both let the decoder avoid reconstructing full
 * resolution when the caller only needs a much smaller output, cutting
 * decode memory and CPU roughly in proportion to the scale chosen. Any
 * other format, or a decode-time-downscale failure, falls back
 * transparently to the regular full decode.
 */
struct ImageHandle *pixer_load_scaled_from_memory_with_error(const uint8_t *data,
                                                             uintptr_t len,
                                                             uint32_t target_width,
                                                             uint32_t target_height,
                                                             ImageErrorCode *out_error);

/**
 * File-path counterpart of [`pixer_load_scaled_from_memory_with_error`].
 */
struct ImageHandle *pixer_load_scaled_from_file_with_error(const char *path,
                                                           uint32_t target_width,
                                                           uint32_t target_height,
                                                           ImageErrorCode *out_error);

/**
 * Read image metadata from a file path without decoding pixel data
 */
ImageErrorCode pixer_read_metadata_from_file_with_error(const char *path,
                                                        struct ImageMetadata *out_metadata,
                                                        ImageErrorCode *out_error);

/**
 * Read image metadata from memory without decoding pixel data
 */
ImageErrorCode pixer_read_metadata_from_memory_with_error(const uint8_t *data,
                                                          uintptr_t len,
                                                          struct ImageMetadata *out_metadata,
                                                          ImageErrorCode *out_error);

/**
 * Save an image to a file path
 */
ImageErrorCode pixer_save(const struct ImageHandle *handle, const char *path);

/**
 * Write an image to a buffer in the specified format
 * Caller must free the buffer using pixer_free_buffer
 */
ImageErrorCode pixer_write_to(const struct ImageHandle *handle,
                              ImageFormatEnum format,
                              uint8_t **out_data,
                              uintptr_t *out_len);

/**
 * Write an image to a JPEG buffer with the specified quality.
 *
 * `quality` must be in `1..=100`; `format` must be `Jpeg`. Use
 * `pixer_write_to` for other formats. Caller must free the buffer using
 * `pixer_free_buffer`.
 */
ImageErrorCode pixer_write_to_with_quality(const struct ImageHandle *handle,
                                           ImageFormatEnum format,
                                           uint8_t quality,
                                           uint8_t **out_data,
                                           uintptr_t *out_len);

/**
 * Write an image to a *lossy* WebP buffer with the specified quality, via
 * libwebp's own lossy encoder (`WebPEncodeRGB`/`WebPEncodeRGBA`).
 *
 * This is additive to, and does not change, `pixer_write_to`'s existing
 * lossless WebP behavior (`image`'s own `image-webp` codec has no lossy
 * encoder at all, which is why this goes through `libwebp-sys` directly
 * instead). The source image's alpha channel, if any, is preserved via
 * `WebPEncodeRGBA`; opaque images use `WebPEncodeRGB`.
 *
 * `quality` must be in `0..=100` (matching libwebp's own `quality_factor`
 * convention: `0` is smallest/lowest quality, `100` is largest/highest
 * quality - unlike `pixer_write_to_with_quality`'s JPEG quality, `0` is a
 * valid input here, not just `1..=100`). Caller must free the buffer using
 * `pixer_free_buffer`.
 */
ImageErrorCode pixer_write_to_webp_lossy(const struct ImageHandle *handle,
                                         uint8_t quality,
                                         uint8_t **out_data,
                                         uintptr_t *out_len);

/**
 * Get image metadata
 */
ImageErrorCode pixer_get_metadata(const struct ImageHandle *handle,
                                  struct ImageMetadata *out_metadata);

/**
 * Resize the image to fit *within* `width` x `height` while preserving
 * aspect ratio.
 *
 * The result is at most `width` x `height`; the smaller dimension is scaled
 * proportionally so the image is never distorted. Use `pixer_resize_exact`
 * to force exact dimensions.
 */
struct ImageHandle *pixer_resize(const struct ImageHandle *handle,
                                 uint32_t width,
                                 uint32_t height,
                                 FilterTypeEnum filter);

/**
 * Resize the image to exactly `width` x `height`, ignoring aspect ratio.
 *
 * May visibly stretch or squash the image.
 */
struct ImageHandle *pixer_resize_exact(const struct ImageHandle *handle,
                                       uint32_t width,
                                       uint32_t height,
                                       FilterTypeEnum filter);

/**
 * Crop an image (immutable)
 */
struct ImageHandle *pixer_crop_imm(const struct ImageHandle *handle,
                                   uint32_t x,
                                   uint32_t y,
                                   uint32_t width,
                                   uint32_t height);

/**
 * Rotate an image 90 degrees clockwise
 */
struct ImageHandle *pixer_rotate90(const struct ImageHandle *handle);

/**
 * Rotate an image 180 degrees
 */
struct ImageHandle *pixer_rotate180(const struct ImageHandle *handle);

/**
 * Rotate an image 270 degrees clockwise
 */
struct ImageHandle *pixer_rotate270(const struct ImageHandle *handle);

/**
 * Flip an image horizontally
 */
struct ImageHandle *pixer_fliph(const struct ImageHandle *handle);

/**
 * Flip an image vertically
 */
struct ImageHandle *pixer_flipv(const struct ImageHandle *handle);

/**
 * Apply a Gaussian blur with the given standard deviation in pixels.
 *
 * `sigma` must be finite and `>= 0`. `sigma == 0` returns an unchanged copy.
 */
struct ImageHandle *pixer_blur(const struct ImageHandle *handle, float sigma);

/**
 * Add `value` to every channel of every pixel.
 *
 * Values are clamped per-channel to `[0, 255]`. Negative values darken,
 * positive values brighten. The practical range is roughly `-255..=255`;
 * larger magnitudes simply saturate.
 */
struct ImageHandle *pixer_brighten(const struct ImageHandle *handle, int32_t value);

/**
 * Adjust contrast around the midpoint.
 *
 * `c == 0.0` leaves the image unchanged. Positive values increase contrast,
 * negative values decrease it. `c` must be finite.
 */
struct ImageHandle *pixer_adjust_contrast(const struct ImageHandle *handle, float c);

/**
 * Convert to grayscale
 */
struct ImageHandle *pixer_grayscale(const struct ImageHandle *handle);

/**
 * Invert colors (returns new image)
 */
struct ImageHandle *pixer_invert(const struct ImageHandle *handle);

/**
 * Create a blank canvas of `width` x `height`, filled with the given RGBA
 * background color. Returns null if `width` or `height` is zero.
 */
struct ImageHandle *pixer_canvas_new(uint32_t width,
                                     uint32_t height,
                                     uint8_t r,
                                     uint8_t g,
                                     uint8_t b,
                                     uint8_t a);

/**
 * Draw a filled rectangle onto `handle` in place.
 *
 * `x`/`y` may be negative and the rect may extend past the canvas edge -
 * `imageproc` clips to the canvas bounds. A zero `width` or `height` is a
 * no-op, not an error.
 */
ImageErrorCode pixer_draw_filled_rect(struct ImageHandle *handle,
                                      int32_t x,
                                      int32_t y,
                                      uint32_t width,
                                      uint32_t height,
                                      uint8_t r,
                                      uint8_t g,
                                      uint8_t b,
                                      uint8_t a);

/**
 * Draw a 1px rectangle outline onto `handle` in place.
 *
 * For a visually thicker border, call this (or `pixer_draw_filled_rect`
 * with a thin strip) more than once at adjacent offsets - there's no
 * `stroke_width` parameter here, matching `imageproc::drawing`'s own
 * `draw_hollow_rect_mut`, which this wraps directly.
 */
ImageErrorCode pixer_draw_hollow_rect(struct ImageHandle *handle,
                                      int32_t x,
                                      int32_t y,
                                      uint32_t width,
                                      uint32_t height,
                                      uint8_t r,
                                      uint8_t g,
                                      uint8_t b,
                                      uint8_t a);

/**
 * Load a font from in-memory TrueType/OpenType font file bytes.
 *
 * Returns null if the bytes are empty, don't parse as a font, or `len`
 * doesn't match a readable region. The font data is copied, so the caller's
 * buffer does not need to outlive the returned handle.
 */
struct FontHandle *pixer_font_load_from_memory(const uint8_t *data, uintptr_t len);

/**
 * Free a font handle returned by `pixer_font_load_from_memory`.
 */
void pixer_font_free(struct FontHandle *handle);

/**
 * Draw one line of left-to-right text onto `handle` in place, top-left
 * origin at `(x, y)`, at `size` pixels tall. No wrapping or line-breaking:
 * embedded `\n` is drawn as a glyph like any other (likely a blank box, since
 * most fonts have no visible glyph for it) rather than starting a new line.
 *
 * Returns `InvalidPath` if `text` isn't valid UTF-8 (matching
 * `cstr_to_str`'s existing error mapping elsewhere in this file), and
 * `InvalidParameter` if `size` isn't finite and positive.
 */
ImageErrorCode pixer_draw_text(struct ImageHandle *handle,
                               const struct FontHandle *font,
                               int32_t x,
                               int32_t y,
                               float size,
                               uint8_t r,
                               uint8_t g,
                               uint8_t b,
                               uint8_t a,
                               const char *text);

/**
 * Measure the width in pixels that `text` would occupy if drawn at `size`
 * with `pixer_draw_text`, so callers can truncate/ellipsize before drawing.
 *
 * This sums each glyph's own advance width; it does not apply kerning
 * pairs, so it's a slight overestimate for most proportional fonts - fine
 * for "does this fit, or do I need to cut it shorter", not meant to be
 * pixel-exact. Returns `0.0` for empty text or a null/invalid font.
 */
float pixer_measure_text_width(const struct FontHandle *font, float size, const char *text);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* FAST_IMAGE_H */
