## Unreleased

- **Added:** Canvas drawing primitives for composing a thumbnail or diagram from scratch rather than only transforming an existing image: `Pixer.canvas(width, height, {r, g, b, a})`, `Pixer.drawFilledRect(...)`, `Pixer.drawHollowRect(...)`, `PixerFont.fromBytes(bytes)`, `Pixer.drawText(...)`, and `Pixer.measureTextWidth(font, size, text)`. Unlike every other `Pixer` method, the three draw methods mutate the receiver in place rather than returning a new instance — see their doc comments for why. `drawFilledRect`/`drawHollowRect`'s `a` channel alpha-blends with the existing canvas content rather than overwriting it; all three draw methods validate their color channels and dimensions client-side and report `InvalidDimensions` from the native side for a rect whose bounds can't be represented, rather than risking a crash.
- **Changed:** Images are now rotated and flipped upright according to their EXIF orientation on every load, including scaled loads, and `readMetadataFromFile`/`readMetadataFromMemory` report the upright dimensions. `width` and `height` are therefore swapped for portrait phone photos compared with earlier versions.
- **Fixed:** Requests needing more than 512 MiB of pixels (`Pixer.canvas`, `resize`, scaled loads) now fail with an exception instead of getting the process killed. `drawText` rejects sizes above 4096.
- **Fixed:** Invalid or extreme input no longer terminates the process: native panics are returned as errors, `blur` accepts sigma from 0 to 1000, `drawText` accepts up to 4096 characters, and `resize` refuses sizes whose working buffer would not fit.
- **Fixed:** Every pixel layout encodes to every format (grayscale to GIF previously failed, for example).
- **Changed:** Images with an embedded color profile (Display P3 phone photos, for example) are converted to sRGB on load, so colors are no longer washed out after re-encoding.
- **Changed:** Much faster `resize` (SIMD, with alpha premultiplied so transparent pixels no longer tint edges), JPEG encode, WebP decode and GIF encode. Pixel values differ slightly from earlier versions.
- **Fixed:** ICO output of an image without transparency could not be read back.
- **Changed:** Downloaded binaries are now verified with SHA-256 instead of MD5.
- **Fixed:** `grayscale` keeps transparency and bit depth. A color image with alpha now becomes `luminanceAlpha` instead of `luminance`.
- **Added:** The native library's version is checked before first use; an outdated binary throws a `StateError` saying so.
- **Fixed:** Very large `brightness` values saturate instead of overflowing or wrapping.
- **Fixed:** The memory reported to Dart's garbage collector accounts for 16-bit and floating-point pixels.
- **Fixed:** `drawHollowRect` with a very large size no longer takes seconds.
- **Fixed:** The image format of a file is detected from its content, so a PNG named `.jpg` loads.
- **Fixed:** Scaled PNG decode now covers the target in both dimensions, no longer overflows on very large downscales, no longer bleeds the color of transparent pixels into edges, and keeps `tRNS` transparency. The intermediate image it returns is a different size than before.

## 0.0.8

- Provide example and improve pubdev points.

## 0.0.7

- Added externalSize to the NativeFinalizer, which significantly improves Garbage Collection performance.

## 0.0.6

- **Breaking:** Merged `Pixer.encodeWith(PixerEncoder)` into `Pixer.encode(PixerEncoder)`; the old `encode(ImageFormatEnum)` overload is gone. Use `image.encode(const PixerPngEncoder())` etc.
- **Breaking:** Renamed `ColorType.l` / `ColorType.la` to `ColorType.luminance` / `ColorType.luminanceAlpha`. `ColorType.fromValue` now throws `ArgumentError` on unknown codes instead of defaulting to `rgba`.
- **Breaking:** Removed unused `LoadException` (load failures already throw specific exceptions).
- **Fixed:** `Pixer.contrast` docs: `0.0` is the neutral value (not `1.0`).
- **Docs:** Clarified `Pixer.resize` semantics (fits within the bounds; use `resizeExact` for exact sizes).
- **Docs:** Documented `Pixer.brightness` clamping and practical range.
- **Docs:** Added doc comments to all generated `FilterTypeEnum`, `ImageFormatEnum`, and `ImageErrorCode` variants via the Rust source.
- **Refactor:** Replaced `native_toolchain_rs` with `native_toolchain_rust`.
- **Refactor:** Simplified Rust code, removed `api.rs`.
- **Refactor:** Simplified encoder API and native implementation to keep only JPEG quality as a configurable encoding option.
- **Refactor:** Marked `PixerMetadata` `final`.

## 0.0.5

- **Breaking:** Replaced `Pixer.encode(ImageFormatEnum, {quality})` with encoder objects.
- Added `PixerJpegEncoder(quality: ...)` with validation.

## 0.0.4

- Added JPEG quality support to `Pixer.encode()` via `quality`.
- Improved binding generation to resolve the active macOS SDK with `xcrun`.

## 0.0.3

- Fixed build hook for web platform.

## 0.0.2

- **Breaking:** `invert()` now returns a new `Pixer` instead of mutating in-place.
- **Breaking:** Removed deprecated `resizeToFit()` method (use `resize()` instead).
- **Breaking:** Renamed FFI functions to align with Rust image crate conventions:
  - `encode` -> `write_to`
  - `crop` -> `crop_imm`
  - `rotate_90/180/270` -> `rotate90/180/270`
  - `flip_horizontal/vertical` -> `fliph/flipv`
  - `brightness` -> `brighten`
  - `contrast` -> `adjust_contrast`
- Added metadata caching to avoid redundant FFI calls for `width`, `height`, `colorType`.
- Added bounds validation for `crop()` - now throws `InvalidDimensionsException` if crop rectangle exceeds image bounds.
- Added hash verification for native assets.
- Added `generate_bindings.sh` script to automate cbindgen + ffigen workflow.
- Improved error handling in load functions - now throws specific exceptions (`IoException`, `DecodingException`, `UnsupportedFormatException`) instead of generic `LoadException`.
- Improved documentation for `blur()` method.

## 0.0.1

- Finalized the Dart API with typed exceptions.
- Added context to exceptions for clearer error messages.
- Added a finalizer and `isDisposed` for safer resource handling.
