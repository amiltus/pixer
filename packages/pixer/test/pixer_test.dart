import 'dart:typed_data';
import 'dart:io' as io;

import 'package:image/image.dart' as img;
import 'package:pixer/pixer.dart';
import 'package:test/test.dart';

// `dart test` runs with the package root as the working directory, so this
// is stable regardless of which test file or group invokes it.
PixerFont _loadTestFont() =>
    PixerFont.fromBytes(io.File('test/fixtures/DejaVuSans.ttf').readAsBytesSync());

Uint8List _solidJpeg(int width, int height, {int quality = 90}) {
  final image = img.Image(width: width, height: height);
  img.fill(image, color: img.ColorRgb8(120, 160, 200));
  return Uint8List.fromList(img.encodeJpg(image, quality: quality));
}

Uint8List _transparentPng() => Uint8List.fromList([
      0x89,
      0x50,
      0x4E,
      0x47,
      0x0D,
      0x0A,
      0x1A,
      0x0A,
      0x00,
      0x00,
      0x00,
      0x0D,
      0x49,
      0x48,
      0x44,
      0x52,
      0x00,
      0x00,
      0x00,
      0x01,
      0x00,
      0x00,
      0x00,
      0x01,
      0x08,
      0x06,
      0x00,
      0x00,
      0x00,
      0x1F,
      0x15,
      0xC4,
      0x89,
      0x00,
      0x00,
      0x00,
      0x0A,
      0x49,
      0x44,
      0x41,
      0x54,
      0x78,
      0x9C,
      0x63,
      0x00,
      0x01,
      0x00,
      0x00,
      0x05,
      0x00,
      0x01,
      0x0D,
      0x0A,
      0x2D,
      0xB4,
      0x00,
      0x00,
      0x00,
      0x00,
      0x49,
      0x45,
      0x4E,
      0x44,
      0xAE,
      0x42,
      0x60,
      0x82,
    ]);

void main() {
  group('Pixer', () {
    test('loads image from file throws IoException for missing files', () {
      // For missing files, we now get specific IoException instead of generic LoadException
      expect(
          () => Pixer.fromFile('nonexistent.jpg'), throwsA(isA<IoException>()));
    });

    test('loads image from memory', () {
      // Create a minimal valid PNG (1x1 transparent pixel)
      final pngData = Uint8List.fromList([
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR chunk
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1 dimensions
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, // IDAT chunk
        0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
        0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, // IEND chunk
        0x42, 0x60, 0x82,
      ]);

      final image = Pixer.fromMemory(pngData);
      expect(image.width, equals(1));
      expect(image.height, equals(1));
      image.dispose();
    });

    test('gets metadata correctly', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);
      final metadata = image.getMetadata();

      expect(metadata.width, equals(1));
      expect(metadata.height, equals(1));
      expect(metadata.colorType, isA<ColorType>());

      image.dispose();
    });

    test('reads metadata from memory without constructing image handle', () {
      final metadata = Pixer.readMetadataFromMemory(_transparentPng());

      expect(metadata.width, equals(1));
      expect(metadata.height, equals(1));
      expect(metadata.colorType, equals(ColorType.rgba));
      expect(metadata.format, equals(ImageFormatEnum.Png));
    });

    test('reads metadata format for a JPEG without constructing image handle',
        () {
      final metadata = Pixer.readMetadataFromMemory(_solidJpeg(64, 32));

      expect(metadata.width, equals(64));
      expect(metadata.height, equals(32));
      expect(metadata.format, equals(ImageFormatEnum.Jpeg));
    });

    test('getMetadata on a decoded handle reports a null format', () {
      final image = Pixer.fromMemory(_solidJpeg(16, 16));
      try {
        expect(image.getMetadata().format, isNull);
      } finally {
        image.dispose();
      }
    });

    test('reads metadata from file without constructing image handle',
        () async {
      final directory = await io.Directory.systemTemp.createTemp(
        'pixer_metadata_test_',
      );
      final file = io.File('${directory.path}/transparent.png');
      try {
        await file.writeAsBytes(_transparentPng());

        final metadata = Pixer.readMetadataFromFile(file.path);

        expect(metadata.width, equals(1));
        expect(metadata.height, equals(1));
        expect(metadata.colorType, equals(ColorType.rgba));
      } finally {
        await directory.delete(recursive: true);
      }
    });

    test('read metadata from memory throws for invalid data', () {
      expect(
        () => Pixer.readMetadataFromMemory(Uint8List.fromList([1, 2, 3])),
        throwsA(isA<PixerException>()),
      );
    });

    test('loadScaledFromMemory on a JPEG covers the requested target size',
        () {
      final image = Pixer.loadScaledFromMemory(
        _solidJpeg(400, 200),
        targetWidth: 100,
        targetHeight: 50,
      );
      try {
        final metadata = image.getMetadata();
        expect(metadata.width, greaterThanOrEqualTo(100));
        expect(metadata.height, greaterThanOrEqualTo(50));
        // Covering the target from a 2:1 source shouldn't fall all the way
        // back to full resolution.
        expect(metadata.width, lessThan(400));
      } finally {
        image.dispose();
      }
    });

    test('loadScaledFromFile on a JPEG covers the requested target size',
        () async {
      final directory = await io.Directory.systemTemp.createTemp(
        'pixer_scaled_test_',
      );
      final file = io.File('${directory.path}/solid.jpg');
      try {
        await file.writeAsBytes(_solidJpeg(400, 200));

        final image = Pixer.loadScaledFromFile(
          file.path,
          targetWidth: 100,
          targetHeight: 50,
        );
        try {
          final metadata = image.getMetadata();
          expect(metadata.width, greaterThanOrEqualTo(100));
          expect(metadata.height, greaterThanOrEqualTo(50));
        } finally {
          image.dispose();
        }
      } finally {
        await directory.delete(recursive: true);
      }
    });

    test('loadScaledFromMemory falls back to full decode for non-JPEG', () {
      final image = Pixer.loadScaledFromMemory(
        _transparentPng(),
        targetWidth: 1,
        targetHeight: 1,
      );
      try {
        expect(image.getMetadata().width, equals(1));
      } finally {
        image.dispose();
      }
    });

    test('loadScaledFromMemory throws for non-positive target dimensions',
        () {
      expect(
        () => Pixer.loadScaledFromMemory(
          _solidJpeg(10, 10),
          targetWidth: 0,
          targetHeight: 10,
        ),
        throwsA(isA<InvalidDimensionsException>()),
      );
    });

    test('loadScaledFromMemory throws for an empty buffer', () {
      expect(
        () => Pixer.loadScaledFromMemory(
          Uint8List(0),
          targetWidth: 10,
          targetHeight: 10,
        ),
        throwsA(isA<DecodingException>()),
      );
    });

    test('encodes image to buffer', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);
      final encoded = image.encode(const PixerPngEncoder());

      expect(encoded, isA<Uint8List>());
      expect(encoded.isNotEmpty, isTrue);

      image.dispose();
    });

    test('encodes JPEG with quality', () {
      final image = Pixer.fromMemory(_transparentPng());
      final encoded = image.encode(PixerJpegEncoder(quality: 90));

      expect(encoded, isA<Uint8List>());
      expect(encoded.isNotEmpty, isTrue);
      expect(encoded.take(2), equals([0xFF, 0xD8]));

      image.dispose();
    });

    test('validates JPEG quality', () {
      expect(() => PixerJpegEncoder(quality: -1), throwsA(isA<RangeError>()));
      expect(() => PixerJpegEncoder(quality: 0), throwsA(isA<RangeError>()));
      expect(() => PixerJpegEncoder(quality: 101), throwsA(isA<RangeError>()));
    });

    test('throws when using disposed image', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);
      image.dispose();
      expect(image.isDisposed, isTrue);

      expect(
          () => image.getMetadata(), throwsA(isA<InvalidPointerException>()));
    });

    test('filter type enum has all values', () {
      expect(FilterTypeEnum.Nearest.value, equals(0));
      expect(FilterTypeEnum.Triangle.value, equals(1));
      expect(FilterTypeEnum.CatmullRom.value, equals(2));
      expect(FilterTypeEnum.Gaussian.value, equals(3));
      expect(FilterTypeEnum.Lanczos3.value, equals(4));
    });

    test('image format enum has all values', () {
      expect(ImageFormatEnum.Png.value, equals(0));
      expect(ImageFormatEnum.Jpeg.value, equals(1));
      expect(ImageFormatEnum.Gif.value, equals(2));
      expect(ImageFormatEnum.WebP.value, equals(3));
      expect(ImageFormatEnum.Bmp.value, equals(4));
      expect(ImageFormatEnum.Ico.value, equals(5));
      expect(ImageFormatEnum.Tiff.value, equals(6));
    });

    test('color type enum has all values', () {
      expect(ColorType.luminance.value, equals(0));
      expect(ColorType.luminanceAlpha.value, equals(1));
      expect(ColorType.rgb.value, equals(2));
      expect(ColorType.rgba.value, equals(3));
    });

    test('crop throws on out-of-bounds rectangle', () {
      // Use 1x1 PNG image for bounds testing
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);

      // Image is 1x1, so any crop requesting more than 1 pixel should fail
      // Crop that exceeds width
      expect(
        () => image.crop(0, 0, 2, 1), // width=2 but image is only 1 wide
        throwsA(isA<InvalidDimensionsException>()),
      );

      // Crop that exceeds height
      expect(
        () => image.crop(0, 0, 1, 2), // height=2 but image is only 1 tall
        throwsA(isA<InvalidDimensionsException>()),
      );

      // Crop that starts out of bounds
      expect(
        () => image.crop(1, 0, 1, 1), // x=1 puts us outside the 1x1 image
        throwsA(isA<InvalidDimensionsException>()),
      );

      image.dispose();
    });

    test('invert returns a new image (original unchanged)', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final original = Pixer.fromMemory(pngData);
      final originalBytes = original.encode(const PixerPngEncoder());

      // Invert should return a NEW image
      final inverted = original.invert();

      // Original should still be usable and unchanged
      expect(original.isDisposed, isFalse);
      final originalBytesAfter = original.encode(const PixerPngEncoder());
      expect(originalBytesAfter, equals(originalBytes));

      // Inverted should be a different image
      expect(inverted, isNot(same(original)));

      inverted.dispose();
      original.dispose();
    });

    test('metadata is cached (multiple calls return same instance)', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);

      // Multiple calls to getMetadata should return the same cached instance
      final metadata1 = image.getMetadata();
      final metadata2 = image.getMetadata();

      expect(identical(metadata1, metadata2), isTrue);

      // width/height/colorType getters should also use the cached metadata
      expect(image.width, equals(metadata1.width));
      expect(image.height, equals(metadata1.height));
      expect(image.colorType, equals(metadata1.colorType));

      image.dispose();
    });

    test('blur with sigma 0 returns unchanged image', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);

      // blur(0) should work without error
      final blurred = image.blur(0);
      expect(blurred.width, equals(image.width));
      expect(blurred.height, equals(image.height));

      blurred.dispose();
      image.dispose();
    });

    test('blur throws on negative sigma', () {
      final pngData = Uint8List.fromList([
        0x89,
        0x50,
        0x4E,
        0x47,
        0x0D,
        0x0A,
        0x1A,
        0x0A,
        0x00,
        0x00,
        0x00,
        0x0D,
        0x49,
        0x48,
        0x44,
        0x52,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        0x01,
        0x08,
        0x06,
        0x00,
        0x00,
        0x00,
        0x1F,
        0x15,
        0xC4,
        0x89,
        0x00,
        0x00,
        0x00,
        0x0A,
        0x49,
        0x44,
        0x41,
        0x54,
        0x78,
        0x9C,
        0x63,
        0x00,
        0x01,
        0x00,
        0x00,
        0x05,
        0x00,
        0x01,
        0x0D,
        0x0A,
        0x2D,
        0xB4,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
        0x45,
        0x4E,
        0x44,
        0xAE,
        0x42,
        0x60,
        0x82,
      ]);

      final image = Pixer.fromMemory(pngData);

      expect(() => image.blur(-1.0), throwsA(isA<ArgumentError>()));

      image.dispose();
    });

    test('load error specificity - invalid data throws specific exception', () {
      // Invalid/corrupted image data should throw a specific exception
      // (UnsupportedFormatException when format can't be detected, or DecodingException
      // when format is detected but data is corrupted)
      final invalidData = Uint8List.fromList([0x00, 0x01, 0x02, 0x03]);

      expect(
          () => Pixer.fromMemory(invalidData), throwsA(isA<PixerException>()));
    });

    test(
      'resize with preserveAspectRatio: true (default) fits within bounds '
      'without distorting a non-square source',
      () {
        final image = Pixer.fromMemory(_solidJpeg(200, 100));
        final resized = image.resize(50, 50);
        // 2:1 source fit within a 50x50 box: width is the limiting
        // dimension, so height must shrink proportionally below 50.
        expect(resized.width, equals(50));
        expect(resized.height, lessThan(50));
        expect(resized.width / resized.height, closeTo(2.0, 0.05));
        resized.dispose();
        image.dispose();
      },
    );

    test(
      'resize with preserveAspectRatio: false stretches to exact dimensions',
      () {
        final image = Pixer.fromMemory(_solidJpeg(200, 100));
        final resized = image.resize(50, 50, preserveAspectRatio: false);
        expect(resized.width, equals(50));
        expect(resized.height, equals(50));
        resized.dispose();
        image.dispose();
      },
    );
  });

  group('canvas drawing', () {
    test('canvas starts out filled with the requested background color', () {
      final canvas = Pixer.canvas(20, 16, r: 10, g: 20, b: 30);
      expect(canvas.width, equals(20));
      expect(canvas.height, equals(16));

      final pngBytes = canvas.encode(const PixerPngEncoder());
      final decoded = img.decodePng(pngBytes)!;
      final corner = decoded.getPixel(0, 0);
      expect(corner.r, equals(10));
      expect(corner.g, equals(20));
      expect(corner.b, equals(30));

      canvas.dispose();
    });

    test('canvas rejects non-positive dimensions', () {
      expect(
        () => Pixer.canvas(0, 10),
        throwsA(isA<InvalidDimensionsException>()),
      );
      expect(
        () => Pixer.canvas(10, -1),
        throwsA(isA<InvalidDimensionsException>()),
      );
    });

    test('drawFilledRect paints a region and leaves the rest untouched', () {
      final canvas = Pixer.canvas(20, 20, r: 255, g: 255, b: 255);
      canvas.drawFilledRect(x: 4, y: 4, width: 8, height: 8, r: 200, g: 0, b: 0);

      final decoded = img.decodePng(canvas.encode(const PixerPngEncoder()))!;
      final inside = decoded.getPixel(6, 6);
      final outside = decoded.getPixel(0, 0);
      expect((inside.r, inside.g, inside.b), equals((200, 0, 0)));
      expect((outside.r, outside.g, outside.b), equals((255, 255, 255)));

      canvas.dispose();
    });

    test('drawHollowRect paints a border, not the interior', () {
      final canvas = Pixer.canvas(20, 20, r: 255, g: 255, b: 255);
      canvas.drawHollowRect(x: 2, y: 2, width: 10, height: 10, r: 0, g: 0, b: 255);

      final decoded = img.decodePng(canvas.encode(const PixerPngEncoder()))!;
      final border = decoded.getPixel(2, 2);
      final interior = decoded.getPixel(6, 6);
      expect((border.r, border.g, border.b), equals((0, 0, 255)));
      expect(
        (interior.r, interior.g, interior.b),
        equals((255, 255, 255)),
      );

      canvas.dispose();
    });

    test('drawText changes pixels and produces a decodable image', () {
      final canvas = Pixer.canvas(120, 40, r: 255, g: 255, b: 255);
      final font = _loadTestFont();

      canvas.drawText(
        font: font,
        x: 4,
        y: 4,
        size: 20,
        r: 0,
        g: 0,
        b: 0,
        text: 'Hi',
      );

      final pngBytes = canvas.encode(const PixerPngEncoder());
      final decoded = img.decodePng(pngBytes)!;
      expect(decoded.width, equals(120));
      expect(decoded.height, equals(40));

      var sawNonWhitePixel = false;
      outer:
      for (var y = 0; y < decoded.height; y++) {
        for (var x = 0; x < decoded.width; x++) {
          final pixel = decoded.getPixel(x, y);
          if (pixel.r != 255 || pixel.g != 255 || pixel.b != 255) {
            sawNonWhitePixel = true;
            break outer;
          }
        }
      }
      expect(sawNonWhitePixel, isTrue);

      font.dispose();
      canvas.dispose();
    });

    test('measureTextWidth grows with longer text and is reusable before drawing', () {
      final font = _loadTestFont();
      final shortWidth = Pixer.measureTextWidth(font, 24, 'a');
      final longWidth = Pixer.measureTextWidth(font, 24, 'abcdefgh');

      expect(shortWidth, greaterThan(0));
      expect(longWidth, greaterThan(shortWidth));

      font.dispose();
    });

    test('drawFilledRect blends a semi-transparent color with the background', () {
      final canvas = Pixer.canvas(10, 10, r: 255, g: 255, b: 255);
      canvas.drawFilledRect(x: 0, y: 0, width: 10, height: 10, r: 200, g: 0, b: 0, a: 128);

      final decoded = img.decodePng(canvas.encode(const PixerPngEncoder()))!;
      final pixel = decoded.getPixel(5, 5);
      // A real alpha blend lands strictly between the background and the
      // drawn color on every channel that differs between them - a flat
      // overwrite would put the raw (200, 0, 0) on the canvas instead,
      // leaving g/b at exactly 0.
      expect(pixel.g, greaterThan(0));
      expect(pixel.g, lessThan(255));
      expect(pixel.b, greaterThan(0));
      expect(pixel.b, lessThan(255));

      canvas.dispose();
    });

    test('drawHollowRect blends a semi-transparent color with the background', () {
      final canvas = Pixer.canvas(10, 10, r: 255, g: 255, b: 255);
      canvas.drawHollowRect(x: 2, y: 2, width: 5, height: 5, r: 200, g: 0, b: 0, a: 128);

      final decoded = img.decodePng(canvas.encode(const PixerPngEncoder()))!;
      // (4, 2) is the midpoint of the top edge, not a corner - corners are
      // drawn by two line segments each, so they blend twice and aren't a
      // clean single-blend sample.
      final pixel = decoded.getPixel(4, 2);
      expect(pixel.g, greaterThan(0));
      expect(pixel.g, lessThan(255));
      expect(pixel.b, greaterThan(0));
      expect(pixel.b, lessThan(255));

      canvas.dispose();
    });

    test('drawFilledRect, drawHollowRect, and drawText reject out-of-range color channels', () {
      final canvas = Pixer.canvas(10, 10);
      final font = _loadTestFont();

      for (final bad in [-1, 256]) {
        expect(
          () => canvas.drawFilledRect(x: 0, y: 0, width: 1, height: 1, r: bad, g: 0, b: 0),
          throwsA(isA<InvalidParameterException>()),
        );
        expect(
          () => canvas.drawHollowRect(x: 0, y: 0, width: 1, height: 1, r: 0, g: bad, b: 0),
          throwsA(isA<InvalidParameterException>()),
        );
        expect(
          () => canvas.drawText(font: font, x: 0, y: 0, size: 10, r: 0, g: 0, b: bad, text: 'x'),
          throwsA(isA<InvalidParameterException>()),
        );
        expect(
          () => canvas.drawFilledRect(x: 0, y: 0, width: 1, height: 1, r: 0, g: 0, b: 0, a: bad),
          throwsA(isA<InvalidParameterException>()),
        );
      }

      font.dispose();
      canvas.dispose();
    });

    test('drawFilledRect and drawHollowRect report invalid dimensions instead of crashing', () {
      final canvas = Pixer.canvas(4, 4);
      const tooBig = (1 << 31); // i32::MAX + 1, as a u32 this is still in range.

      expect(
        () => canvas.drawFilledRect(x: 0, y: 0, width: tooBig, height: 4, r: 0, g: 0, b: 0),
        throwsA(isA<InvalidDimensionsException>()),
      );
      expect(
        () => canvas.drawHollowRect(x: 0, y: 0, width: 4, height: tooBig, r: 0, g: 0, b: 0),
        throwsA(isA<InvalidDimensionsException>()),
      );

      canvas.dispose();
    });

    test('drawFilledRect and drawHollowRect throw after dispose', () {
      final canvas = Pixer.canvas(10, 10);
      canvas.dispose();

      expect(
        () => canvas.drawFilledRect(x: 0, y: 0, width: 1, height: 1, r: 0, g: 0, b: 0),
        throwsA(isA<InvalidPointerException>()),
      );
      expect(
        () => canvas.drawHollowRect(x: 0, y: 0, width: 1, height: 1, r: 0, g: 0, b: 0),
        throwsA(isA<InvalidPointerException>()),
      );
    });

    test('PixerFont.fromBytes rejects empty or garbage bytes', () {
      expect(
        () => PixerFont.fromBytes(Uint8List(0)),
        throwsA(isA<DecodingException>()),
      );
      expect(
        () => PixerFont.fromBytes(Uint8List.fromList([1, 2, 3, 4])),
        throwsA(isA<DecodingException>()),
      );
    });
  });
}
