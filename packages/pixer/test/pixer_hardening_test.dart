import 'dart:io' as io;
import 'dart:typed_data';

import 'package:image/image.dart' as img;
import 'package:pixer/pixer.dart';
import 'package:test/test.dart';

Uint8List _jpeg(int width, int height) {
  final image = img.Image(width: width, height: height);
  img.fill(image, color: img.ColorRgb8(120, 160, 200));
  return Uint8List.fromList(img.encodeJpg(image));
}

/// Splices an EXIF orientation tag in after the JPEG start marker.
Uint8List _withOrientation(Uint8List jpeg, int orientation) =>
    Uint8List.fromList([
      ...jpeg.sublist(0, 2),
      0xFF, 0xE1, 0, 34, //
      ...'Exif'.codeUnits, 0, 0,
      ...'MM'.codeUnits, 0, 42, 0, 0, 0, 8,
      0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0,
      ...jpeg.sublist(2),
    ]);

void main() {
  late io.Directory directory;

  setUp(() {
    directory = io.Directory.systemTemp.createTempSync('pixer_hardening_');
  });
  tearDown(() => directory.deleteSync(recursive: true));

  group('EXIF orientation', () {
    final rotated = _withOrientation(_jpeg(64, 32), 6);

    test('is applied on load and in header metadata', () {
      final image = Pixer.fromMemory(rotated);
      addTearDown(image.dispose);
      expect((image.width, image.height), (32, 64));

      final metadata = Pixer.readMetadataFromMemory(rotated);
      expect((metadata.width, metadata.height), (32, 64));
    });

    test('is applied on scaled load', () {
      final image = Pixer.loadScaledFromMemory(
        rotated,
        targetWidth: 8,
        targetHeight: 16,
      );
      addTearDown(image.dispose);
      expect(image.height, greaterThan(image.width));
    });
  });

  test('header metadata reports the real color type', () {
    expect(Pixer.readMetadataFromMemory(_jpeg(8, 8)).colorType, ColorType.rgb);
  });

  test('a file is decoded by its content, not its extension', () {
    final png = img.encodePng(img.Image(width: 7, height: 5));
    final file = io.File('${directory.path}/really_a_png.jpg')
      ..writeAsBytesSync(png);
    final image = Pixer.fromFile(file.path);
    addTearDown(image.dispose);
    expect((image.width, image.height), (7, 5));
  });

  test('a path containing NUL is rejected rather than truncated', () {
    final file = io.File('${directory.path}/real.jpg')
      ..writeAsBytesSync(_jpeg(4, 4));
    expect(
      () => Pixer.fromFile('${file.path}\u0000.png'),
      throwsA(isA<InvalidPathException>()),
    );
  });

  group('oversized or invalid requests', () {
    test('canvas and resize throw instead of killing the process', () {
      expect(
        () => Pixer.canvas(200000, 200000),
        throwsA(isA<InvalidDimensionsException>()),
      );
      // Would truncate to 1 if passed to native code unchecked.
      expect(
        () => Pixer.canvas(0x100000001, 1),
        throwsA(isA<InvalidDimensionsException>()),
      );
      final image = Pixer.canvas(10, 10);
      addTearDown(image.dispose);
      expect(
        () => image.resize(200000, 200000),
        throwsA(isA<InvalidDimensionsException>()),
      );
    });

    test('blur rejects sigma outside 0 to 1000', () {
      final image = Pixer.canvas(8, 8);
      addTearDown(image.dispose);
      for (final sigma in [-1.0, 1001.0, double.nan, double.infinity]) {
        expect(() => image.blur(sigma), throwsArgumentError, reason: '$sigma');
      }
      final tiny = image.blur(1e-30);
      addTearDown(tiny.dispose);
      expect(tiny.encode(const PixerPngEncoder()),
          image.encode(const PixerPngEncoder()));
    });

    test('drawText rejects overlong text', () {
      final font = PixerFont.fromBytes(
          io.File('test/fixtures/DejaVuSans.ttf').readAsBytesSync());
      final image = Pixer.canvas(8, 8);
      addTearDown(font.dispose);
      addTearDown(image.dispose);
      expect(
        () => image.drawText(
            font: font,
            x: 0,
            y: 0,
            size: 8,
            r: 0,
            g: 0,
            b: 0,
            text: 'W' * 5000),
        throwsA(isA<InvalidParameterException>()),
      );
    });
  });

  test('very large brightness saturates instead of wrapping', () {
    final canvas = Pixer.canvas(2, 2, r: 100, g: 100, b: 100);
    final white = Pixer.canvas(2, 2, r: 255, g: 255, b: 255);
    // Truncated to 32 bits this would be 0 and change nothing.
    final brightened = canvas.brightness(0x100000000);
    addTearDown(canvas.dispose);
    addTearDown(white.dispose);
    addTearDown(brightened.dispose);
    expect(brightened.encode(const PixerPngEncoder()),
        white.encode(const PixerPngEncoder()));
  });

  group('encoding', () {
    test('a grayscale image encodes to every format', () {
      final canvas = Pixer.canvas(16, 16);
      final gray = canvas.grayscale();
      addTearDown(canvas.dispose);
      addTearDown(gray.dispose);
      for (final format in ImageFormatEnum.values) {
        expect(gray.encode(PixerEncoder.fromFormat(format)), isNotEmpty,
            reason: format.name);
      }
    });

    test('ICO from an image without alpha can be read back', () {
      final source = Pixer.fromMemory(_jpeg(16, 16));
      addTearDown(source.dispose);
      final ico = Pixer.fromMemory(source.encode(const PixerIcoEncoder()));
      addTearDown(ico.dispose);
      expect((ico.width, ico.height), (16, 16));
    });
  });
}
