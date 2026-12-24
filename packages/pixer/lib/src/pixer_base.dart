import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'abi.dart';
import 'bindings/bindings.dart';
import 'image_metadata.dart';
import 'pixer_encoder.dart';
import 'pixer_exception.dart';
import 'pixer_font.dart';

/// A loaded image, backed by native Rust.
///
/// Operations like [resize], [crop], [blur], and so on each return a new
/// [Pixer]; the original is unchanged. Encode with [encode] or save with
/// [saveToFile].
///
/// ## Memory management
///
/// Every [Pixer] owns a native handle. Call [dispose] when you're done with
/// it — including intermediates in a pipeline. A finalizer provides a safety
/// net but is not guaranteed to run (especially across isolates), so explicit
/// disposal is the only reliable strategy.
///
/// Example:
/// ```dart
/// final image = Pixer.fromFile('input.jpg');
/// final resized = image.resize(800, 600);
/// resized.saveToFile('output.jpg');
/// resized.dispose();
/// image.dispose();
/// ```
final class Pixer implements ffi.Finalizable {
  Pixer._(this._handle) : assert(_handle != ffi.nullptr) {
    _finalizer.attach(
      this,
      _handle.cast(),
      detach: this,
      externalSize: _estimateExternalSize(_handle),
    );
  }

  static final _finalizer = ffi.NativeFinalizer(
    ffi.Native.addressOf<
        ffi.NativeFunction<ffi.Void Function(ffi.Pointer<ImageHandle>)>>(
      pixer_free,
    ).cast(),
  );

  /// Larger values would be silently truncated to 32 bits by FFI.
  static const _maxDimension = 0x7fffffff;

  final ffi.Pointer<ImageHandle> _handle;
  bool _isDisposed = false;
  PixerMetadata? _cachedMetadata;

  static int _estimateExternalSize(ffi.Pointer<ImageHandle> handle) {
    final metadataPtr =
        malloc.allocate<ImageMetadata>(ffi.sizeOf<ImageMetadata>());
    try {
      final errorCode = pixer_get_metadata(handle, metadataPtr);
      if (errorCode != 0) return 0;

      final metadata = PixerMetadata.fromNative(metadataPtr);
      final bytesPerPixel = switch (metadata.colorType) {
        ColorType.luminance => 1,
        ColorType.luminanceAlpha => 2,
        ColorType.rgb => 3,
        ColorType.rgba => 4,
      };
      return metadata.width * metadata.height * bytesPerPixel;
    } finally {
      malloc.free(metadataPtr);
    }
  }

  /// Whether the native resources have been disposed.
  bool get isDisposed => _isDisposed;

  /// Loads an image from a file path
  ///
  /// Throws [InvalidPathException] if the path is empty or invalid.
  /// Throws [IoException] if the file cannot be read.
  /// Throws [DecodingException] if the image format cannot be decoded.
  /// Throws [UnsupportedFormatException] if the format is not supported.
  factory Pixer.fromFile(String path) {
    ensureNativeLibrary();
    _checkPath(path);
    final pathPtr = path.toNativeUtf8();
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      final handle = pixer_load_with_error(pathPtr.cast(), errorPtr);
      if (handle == ffi.nullptr) {
        final errorCode = ImageErrorCode.fromValue(errorPtr.value);
        throw PixerException.fromCode(errorCode, context: 'path: $path');
      }
      return Pixer._(handle);
    } finally {
      malloc.free(pathPtr);
      malloc.free(errorPtr);
    }
  }

  /// Loads an image from a byte buffer
  ///
  /// Throws [DecodingException] if the buffer is empty or cannot be decoded.
  /// Throws [UnsupportedFormatException] if the format is not supported.
  factory Pixer.fromMemory(Uint8List data) {
    ensureNativeLibrary();
    if (data.isEmpty) {
      throw DecodingException('input buffer is empty');
    }
    final dataPtr = malloc.allocate<ffi.Uint8>(data.length);
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      dataPtr.asTypedList(data.length).setAll(0, data);
      final handle =
          pixer_load_from_memory_with_error(dataPtr, data.length, errorPtr);
      if (handle == ffi.nullptr) {
        final errorCode = ImageErrorCode.fromValue(errorPtr.value);
        throw PixerException.fromCode(errorCode, context: 'input: memory');
      }
      return Pixer._(handle);
    } finally {
      malloc.free(dataPtr);
      malloc.free(errorPtr);
    }
  }

  /// Loads an image from a byte buffer with a specific format
  ///
  /// Throws [DecodingException] if the buffer is empty or cannot be decoded.
  /// Throws [UnsupportedFormatException] if the format is not supported.
  factory Pixer.fromMemoryWithFormat(Uint8List data, ImageFormatEnum format) {
    ensureNativeLibrary();
    if (data.isEmpty) {
      throw DecodingException('input buffer is empty');
    }
    final dataPtr = malloc.allocate<ffi.Uint8>(data.length);
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      dataPtr.asTypedList(data.length).setAll(0, data);
      final handle = pixer_load_from_memory_with_format_and_error(
        dataPtr,
        data.length,
        format.value,
        errorPtr,
      );
      if (handle == ffi.nullptr) {
        final errorCode = ImageErrorCode.fromValue(errorPtr.value);
        throw PixerException.fromCode(errorCode,
            context: 'input: memory, format: ${format.name}');
      }
      return Pixer._(handle);
    } finally {
      malloc.free(dataPtr);
      malloc.free(errorPtr);
    }
  }

  /// Creates a blank canvas of `width` x `height`, filled with
  /// `(r, g, b, a)` (each `0..255`, default opaque white).
  ///
  /// Use with [drawFilledRect], [drawHollowRect], and [drawText] to compose
  /// a thumbnail or diagram from scratch, then [encode] the result — the
  /// building block for rendering something that isn't already an image
  /// (e.g. a spreadsheet-grid preview) rather than transforming one that is.
  ///
  /// Throws [InvalidDimensionsException] if `width` or `height` is `<= 0`, or
  /// if the canvas would need more than 512 MiB.
  factory Pixer.canvas(
    int width,
    int height, {
    int r = 255,
    int g = 255,
    int b = 255,
    int a = 255,
  }) {
    ensureNativeLibrary();
    if (width <= 0 ||
        height <= 0 ||
        width > _maxDimension ||
        height > _maxDimension) {
      throw InvalidDimensionsException('width and height are out of range');
    }
    final handle = pixer_canvas_new(width, height, r, g, b, a);
    if (handle == ffi.nullptr) {
      throw InvalidDimensionsException('canvas ${width}x$height is too large');
    }
    return Pixer._(handle);
  }

  /// Loads an image from a file path, decoding at the smallest resolution
  /// that still covers `(targetWidth, targetHeight)` when the source is a
  /// JPEG, PNG, or WebP.
  ///
  /// For a JPEG, this uses the decoder's DCT-scaling support to skip
  /// reconstructing full resolution when the caller only needs a much
  /// smaller output, cutting decode memory and CPU roughly in proportion to
  /// the scaling factor chosen — the win is largest for baseline JPEGs;
  /// progressive JPEGs still need their coefficient buffer at full
  /// resolution, so the benefit is smaller there. PNG uses scanline
  /// streaming (8-bit non-interlaced RGB/RGBA only; other PNGs fall back to
  /// a full decode). WebP uses libwebp's own decode-time scaling (single-
  /// frame only; animated WebP falls back to a full decode so no frames are
  /// silently dropped). Any other format, or a decode failure in the
  /// above, falls back transparently to a regular full decode (equivalent
  /// to [Pixer.fromFile]).
  ///
  /// The returned image is not necessarily exactly `targetWidth` x
  /// `targetHeight` — it covers at least that size; call [resize]
  /// afterwards (with `preserveAspectRatio: false` for exact final
  /// dimensions) to get the precise size.
  ///
  /// Throws [InvalidPathException] if the path is empty or invalid.
  /// Throws [IoException] if the file cannot be read.
  /// Throws [DecodingException] if the image format cannot be decoded.
  /// Throws [UnsupportedFormatException] if the format is not supported.
  factory Pixer.loadScaledFromFile(
    String path, {
    required int targetWidth,
    required int targetHeight,
  }) {
    ensureNativeLibrary();
    _checkPath(path);
    _validateTargetDimensions(targetWidth, targetHeight);
    final pathPtr = path.toNativeUtf8();
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      final handle = pixer_load_scaled_from_file_with_error(
        pathPtr.cast(),
        targetWidth,
        targetHeight,
        errorPtr,
      );
      if (handle == ffi.nullptr) {
        final errorCode = ImageErrorCode.fromValue(errorPtr.value);
        throw PixerException.fromCode(errorCode, context: 'path: $path');
      }
      return Pixer._(handle);
    } finally {
      malloc.free(pathPtr);
      malloc.free(errorPtr);
    }
  }

  /// Loads an image from a byte buffer, decoding at the smallest resolution
  /// that still covers `(targetWidth, targetHeight)` when the source is a
  /// JPEG.
  ///
  /// See [Pixer.loadScaledFromFile] for the full behavior; this is its
  /// in-memory counterpart.
  ///
  /// Throws [DecodingException] if the buffer is empty or cannot be decoded.
  /// Throws [UnsupportedFormatException] if the format is not supported.
  factory Pixer.loadScaledFromMemory(
    Uint8List data, {
    required int targetWidth,
    required int targetHeight,
  }) {
    ensureNativeLibrary();
    if (data.isEmpty) {
      throw DecodingException('input buffer is empty');
    }
    _validateTargetDimensions(targetWidth, targetHeight);
    final dataPtr = malloc.allocate<ffi.Uint8>(data.length);
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      dataPtr.asTypedList(data.length).setAll(0, data);
      final handle = pixer_load_scaled_from_memory_with_error(
        dataPtr,
        data.length,
        targetWidth,
        targetHeight,
        errorPtr,
      );
      if (handle == ffi.nullptr) {
        final errorCode = ImageErrorCode.fromValue(errorPtr.value);
        throw PixerException.fromCode(errorCode, context: 'input: memory');
      }
      return Pixer._(handle);
    } finally {
      malloc.free(dataPtr);
      malloc.free(errorPtr);
    }
  }

  static void _checkPath(String path) {
    if (path.trim().isEmpty) {
      throw InvalidPathException('path is empty');
    }
    // C strings end at NUL, so the rest would be silently dropped and a
    // different file opened.
    if (path.contains('\u0000')) {
      throw InvalidPathException('path contains a NUL character');
    }
  }

  static void _validateTargetDimensions(int targetWidth, int targetHeight) {
    if (targetWidth <= 0 ||
        targetHeight <= 0 ||
        targetWidth > _maxDimension ||
        targetHeight > _maxDimension) {
      throw InvalidDimensionsException(
          'targetWidth and targetHeight are out of range');
    }
  }

  /// Reads image metadata from a file path without decoding pixel data.
  ///
  /// This is intended for admission checks before loading very large images.
  static PixerMetadata readMetadataFromFile(String path) {
    ensureNativeLibrary();
    _checkPath(path);
    final pathPtr = path.toNativeUtf8();
    final metadataPtr = malloc.allocate<ImageMetadata>(
      ffi.sizeOf<ImageMetadata>(),
    );
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      final errorCode = pixer_read_metadata_from_file_with_error(
        pathPtr.cast(),
        metadataPtr,
        errorPtr,
      );
      final error = _errorFromValue(errorCode);
      if (error != ImageErrorCode.Success) {
        throw PixerException.fromCode(error, context: 'path: $path');
      }
      return PixerMetadata.fromNative(metadataPtr);
    } finally {
      malloc.free(pathPtr);
      malloc.free(metadataPtr);
      malloc.free(errorPtr);
    }
  }

  /// Reads image metadata from a byte buffer without decoding pixel data.
  ///
  /// This copies the compressed input bytes across FFI, but avoids allocating
  /// the decoded pixel buffer.
  static PixerMetadata readMetadataFromMemory(Uint8List data) {
    ensureNativeLibrary();
    if (data.isEmpty) {
      throw DecodingException('input buffer is empty');
    }
    final dataPtr = malloc.allocate<ffi.Uint8>(data.length);
    final metadataPtr = malloc.allocate<ImageMetadata>(
      ffi.sizeOf<ImageMetadata>(),
    );
    final errorPtr = malloc.allocate<ffi.Uint32>(ffi.sizeOf<ffi.Uint32>());
    try {
      dataPtr.asTypedList(data.length).setAll(0, data);
      final errorCode = pixer_read_metadata_from_memory_with_error(
        dataPtr,
        data.length,
        metadataPtr,
        errorPtr,
      );
      final error = _errorFromValue(errorCode);
      if (error != ImageErrorCode.Success) {
        throw PixerException.fromCode(error, context: 'input: memory');
      }
      return PixerMetadata.fromNative(metadataPtr);
    } finally {
      malloc.free(dataPtr);
      malloc.free(metadataPtr);
      malloc.free(errorPtr);
    }
  }

  /// Checks if the image has been disposed
  void _checkDisposed() {
    if (_isDisposed) {
      throw InvalidPointerException('image has been disposed');
    }
  }

  void _validateDimensions(int width, int height, {String? context}) {
    if (width <= 0 || height <= 0) {
      throw InvalidDimensionsException(
          context ?? 'width and height must be > 0');
    }
  }

  void _validateCrop(int x, int y, int width, int height) {
    if (x < 0 || y < 0) {
      throw InvalidDimensionsException('x and y must be >= 0');
    }
    _validateDimensions(width, height,
        context: 'crop width and height must be > 0');

    // Bounds validation
    final meta = getMetadata();
    if (x + width > meta.width) {
      throw InvalidDimensionsException(
        'crop right edge (${x + width}) exceeds image width (${meta.width})',
      );
    }
    if (y + height > meta.height) {
      throw InvalidDimensionsException(
        'crop bottom edge (${y + height}) exceeds image height (${meta.height})',
      );
    }
  }

  static Pixer _fromNativeHandle(
    ffi.Pointer<ImageHandle> handle,
    String operation,
  ) {
    if (handle == ffi.nullptr) {
      throw UnknownException('operation: $operation');
    }
    return Pixer._(handle);
  }

  static ImageErrorCode _errorFromValue(int value) {
    try {
      return ImageErrorCode.fromValue(value);
    } on ArgumentError {
      return ImageErrorCode.Unknown;
    }
  }

  /// Validates that each color channel is `0..255` before marshalling to
  /// native `Uint8` parameters. FFI truncates (not clamps or throws) an
  /// out-of-range `int` to 8 bits, so e.g. `r: 300` would otherwise silently
  /// become `44` on the native side with no error anywhere.
  static void _checkColorChannels({
    required int r,
    required int g,
    required int b,
    required int a,
  }) {
    for (final (name, value) in [('r', r), ('g', g), ('b', b), ('a', a)]) {
      if (value < 0 || value > 255) {
        throw InvalidParameterException('$name must be 0..255, got $value');
      }
    }
  }

  /// Gets the image metadata (width, height, color type).
  ///
  /// The result is cached; subsequent calls return the cached value
  /// without an FFI round-trip.
  PixerMetadata getMetadata() {
    _checkDisposed();
    if (_cachedMetadata != null) return _cachedMetadata!;

    final metadataPtr =
        malloc.allocate<ImageMetadata>(ffi.sizeOf<ImageMetadata>());
    try {
      final errorCode = pixer_get_metadata(_handle, metadataPtr);
      final error = _errorFromValue(errorCode);
      if (error != ImageErrorCode.Success) {
        throw PixerException.fromCode(error, context: 'operation: metadata');
      }
      _cachedMetadata = PixerMetadata.fromNative(metadataPtr);
      return _cachedMetadata!;
    } finally {
      malloc.free(metadataPtr);
    }
  }

  /// Gets the image width
  int get width => getMetadata().width;

  /// Gets the image height
  int get height => getMetadata().height;

  /// Gets the image color type
  ColorType get colorType => getMetadata().colorType;

  /// Saves the image to a file
  ///
  /// The format is determined by the file extension.
  /// Throws [InvalidPathException] if the path is empty.
  void saveToFile(String path) {
    _checkDisposed();
    _checkPath(path);
    final pathPtr = path.toNativeUtf8();
    try {
      final errorCode = pixer_save(_handle, pathPtr.cast());
      final error = _errorFromValue(errorCode);
      if (error != ImageErrorCode.Success) {
        throw PixerException.fromCode(error, context: 'path: $path');
      }
    } finally {
      malloc.free(pathPtr);
    }
  }

  /// Encodes the image to a byte buffer with [encoder].
  ///
  /// Pass `const PixerPngEncoder()` (or any other [PixerEncoder]) for default
  /// settings, or e.g. `PixerJpegEncoder(quality: 90)` to tune output.
  Uint8List encode(PixerEncoder encoder) {
    _checkDisposed();
    return encoder.encode(_handle);
  }

  /// Resizes the image to [width] x [height].
  ///
  /// When [preserveAspectRatio] is `true` (the default), the image is
  /// resized to fit *within* [width] x [height]: the result is at most that
  /// size, with the smaller dimension scaled proportionally so the image is
  /// never distorted. When `false`, the image is resized to exactly
  /// [width] x [height], ignoring its original aspect ratio - this may
  /// visibly stretch or squash it.
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer resize(
    int width,
    int height, {
    bool preserveAspectRatio = true,
    FilterTypeEnum filter = FilterTypeEnum.Lanczos3,
  }) {
    _checkDisposed();
    _validateDimensions(width, height);
    if (width > _maxDimension || height > _maxDimension) {
      throw InvalidDimensionsException('width and height are out of range');
    }
    final handle = preserveAspectRatio
        ? pixer_resize(_handle, width, height, filter.value)
        : pixer_resize_exact(_handle, width, height, filter.value);
    if (handle == ffi.nullptr) {
      throw InvalidDimensionsException('resized image would be too large');
    }
    return Pixer._(handle);
  }

  /// Crops the image to the specified rectangle
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer crop(int x, int y, int width, int height) {
    _checkDisposed();
    _validateCrop(x, y, width, height);
    final handle = pixer_crop_imm(_handle, x, y, width, height);
    return _fromNativeHandle(handle, 'crop');
  }

  /// Rotates the image 90 degrees clockwise
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer rotate90() {
    _checkDisposed();
    final handle = pixer_rotate90(_handle);
    return _fromNativeHandle(handle, 'rotate90');
  }

  /// Rotates the image 180 degrees
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer rotate180() {
    _checkDisposed();
    final handle = pixer_rotate180(_handle);
    return _fromNativeHandle(handle, 'rotate180');
  }

  /// Rotates the image 270 degrees clockwise (90 degrees counter-clockwise)
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer rotate270() {
    _checkDisposed();
    final handle = pixer_rotate270(_handle);
    return _fromNativeHandle(handle, 'rotate270');
  }

  /// Flips the image horizontally
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer flipHorizontal() {
    _checkDisposed();
    final handle = pixer_fliph(_handle);
    return _fromNativeHandle(handle, 'flipHorizontal');
  }

  /// Flips the image vertically
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer flipVertical() {
    _checkDisposed();
    final handle = pixer_flipv(_handle);
    return _fromNativeHandle(handle, 'flipVertical');
  }

  /// Applies a Gaussian blur to the image.
  ///
  /// [sigma] controls the blur strength (higher = more blur).
  /// A value of 0 results in no change.
  /// Throws [ArgumentError] unless sigma is between 0 and 1000.
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer blur(double sigma) {
    _checkDisposed();
    if (!(sigma >= 0 && sigma <= 1000)) {
      throw ArgumentError.value(sigma, 'sigma', 'Must be between 0 and 1000');
    }
    final handle = pixer_blur(_handle, sigma);
    return _fromNativeHandle(handle, 'blur');
  }

  /// Adjusts brightness by adding [value] to every channel.
  ///
  /// Values are clamped per-channel to `[0, 255]`. Negative values darken,
  /// positive values brighten. The practical range is roughly `-255..=255`;
  /// larger magnitudes simply saturate.
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer brightness(int value) {
    _checkDisposed();
    final handle = pixer_brighten(_handle, value);
    return _fromNativeHandle(handle, 'brightness');
  }

  /// Adjusts contrast around the midpoint.
  ///
  /// [contrast] of `0.0` leaves the image unchanged. Positive values increase
  /// contrast, negative values decrease it. Must be finite.
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer contrast(double contrast) {
    _checkDisposed();
    final handle = pixer_adjust_contrast(_handle, contrast);
    return _fromNativeHandle(handle, 'contrast');
  }

  /// Converts the image to grayscale
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer grayscale() {
    _checkDisposed();
    final handle = pixer_grayscale(_handle);
    return _fromNativeHandle(handle, 'grayscale');
  }

  /// Inverts the colors of the image.
  ///
  /// Returns a new [Pixer] instance. The original is not modified.
  Pixer invert() {
    _checkDisposed();
    final handle = pixer_invert(_handle);
    return _fromNativeHandle(handle, 'invert');
  }

  /// Draws a filled rectangle directly onto this image, in place.
  ///
  /// Unlike every other method on [Pixer] — which returns a new instance and
  /// leaves the original unchanged — this one, [drawHollowRect], and
  /// [drawText] mutate `this`. That's deliberate: composing a scene (a grid
  /// of cell borders and labels, say) out of many draw calls would otherwise
  /// mean cloning the whole canvas on every single call.
  ///
  /// `x`/`y` may be negative and the rect may extend past the canvas edge —
  /// it's clipped, not an error. A zero `width` or `height` is a no-op.
  /// `a` alpha-blends with whatever's already there rather than overwriting
  /// it outright.
  void drawFilledRect({
    required int x,
    required int y,
    required int width,
    required int height,
    required int r,
    required int g,
    required int b,
    int a = 255,
  }) {
    _checkDisposed();
    _checkColorChannels(r: r, g: g, b: b, a: a);
    final error = _errorFromValue(
      pixer_draw_filled_rect(_handle, x, y, width, height, r, g, b, a),
    );
    if (error != ImageErrorCode.Success) {
      throw PixerException.fromCode(error, context: 'operation: drawFilledRect');
    }
    _cachedMetadata = null;
  }

  /// Draws a 1px rectangle outline directly onto this image, in place.
  ///
  /// See [drawFilledRect] for why this mutates rather than returning a new
  /// [Pixer]. For a thicker border, call this more than once at adjacent
  /// offsets, or use [drawFilledRect] with a thin strip.
  void drawHollowRect({
    required int x,
    required int y,
    required int width,
    required int height,
    required int r,
    required int g,
    required int b,
    int a = 255,
  }) {
    _checkDisposed();
    _checkColorChannels(r: r, g: g, b: b, a: a);
    final error = _errorFromValue(
      pixer_draw_hollow_rect(_handle, x, y, width, height, r, g, b, a),
    );
    if (error != ImageErrorCode.Success) {
      throw PixerException.fromCode(error, context: 'operation: drawHollowRect');
    }
    _cachedMetadata = null;
  }

  /// Draws one line of left-to-right text directly onto this image, in
  /// place, top-left origin at `(x, y)`, `size` pixels tall.
  ///
  /// See [drawFilledRect] for why this mutates rather than returning a new
  /// [Pixer]. There's no wrapping, kerning, or line-breaking — this draws
  /// exactly the glyphs in `text`, left to right, one line. For a string
  /// that might not fit, measure first with [measureTextWidth] and truncate
  /// yourself.
  void drawText({
    required PixerFont font,
    required int x,
    required int y,
    required double size,
    required int r,
    required int g,
    required int b,
    int a = 255,
    required String text,
  }) {
    _checkDisposed();
    _checkColorChannels(r: r, g: g, b: b, a: a);
    final textPtr = text.toNativeUtf8();
    try {
      final error = _errorFromValue(
        pixer_draw_text(
          _handle,
          font.handleForPixer,
          x,
          y,
          size,
          r,
          g,
          b,
          a,
          textPtr.cast(),
        ),
      );
      if (error != ImageErrorCode.Success) {
        throw PixerException.fromCode(error, context: 'operation: drawText');
      }
      _cachedMetadata = null;
    } finally {
      malloc.free(textPtr);
    }
  }

  /// Measures the width in pixels that `text` would occupy if drawn at
  /// `size` with [drawText], so callers can truncate/ellipsize before
  /// drawing.
  ///
  /// Sums each glyph's own advance width without applying kerning pairs, so
  /// it's a slight overestimate for most proportional fonts — fine for
  /// "does this fit", not pixel-exact.
  static double measureTextWidth(PixerFont font, double size, String text) {
    final textPtr = text.toNativeUtf8();
    try {
      return pixer_measure_text_width(font.handleForPixer, size, textPtr.cast());
    } finally {
      malloc.free(textPtr);
    }
  }

  /// Disposes the native resources
  ///
  /// Call this when the image is no longer needed to prevent memory leaks.
  /// A finalizer provides a fallback, but explicit disposal is recommended.
  void dispose() {
    if (!_isDisposed) {
      _finalizer.detach(this);
      pixer_free(_handle);
      _isDisposed = true;
    }
  }
}
