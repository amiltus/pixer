import 'dart:io';

import 'package:image/image.dart';

/// Operations by name. `image` cannot write WebP, so those are absent.
Map<String, void Function()> dartImageBenchmarks() {
  final jpg = File('assets/example_img.jpg').readAsBytesSync();
  final png = File('assets/example_img.png').readAsBytesSync();
  final webp = File('assets/example_img.webp').readAsBytesSync();
  final decoded = decodeJpg(jpg)!;
  final inputs = {'jpg': jpg, 'png': png, 'webp': webp};

  void Function() resize(int width, int height) => () => copyResize(decoded,
      width: width, height: height, interpolation: Interpolation.cubic);

  return {
    for (final MapEntry(key: format, value: bytes) in inputs.entries)
      'decode_$format': () => decodeImage(bytes),
    'resize_320x180': resize(320, 180),
    'resize_800x450': resize(800, 450),
    'resize_3840x2160': resize(3840, 2160),
    'encode_jpeg_q90': () => encodeJpg(decoded, quality: 90),
    'rotate_90': () => copyRotate(decoded, angle: 90),
    // flipHorizontal changes its argument, which is harmless to repeat.
    'flip_horizontal': () => flipHorizontal(decoded),
    for (final MapEntry(key: format, value: bytes) in inputs.entries)
      'thumbnail_${format}_to_jpeg': () => encodeJpg(
          copyResize(decodeImage(bytes)!,
              width: 300, interpolation: Interpolation.cubic),
          quality: 80),
  };
}
