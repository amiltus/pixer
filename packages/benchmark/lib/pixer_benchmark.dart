import 'dart:io';

import 'package:pixer/pixer.dart';

/// Operations by name. Keep in step with sharp/bench.js.
Map<String, void Function()> pixerBenchmarks() {
  final jpg = File('assets/example_img.jpg').readAsBytesSync();
  final png = File('assets/example_img.png').readAsBytesSync();
  final webp = File('assets/example_img.webp').readAsBytesSync();
  // Lives as long as the process.
  final decoded = Pixer.fromMemory(jpg);
  final inputs = {'jpg': jpg, 'png': png, 'webp': webp};

  void Function() resize(int width, int height) => () => decoded
      .resize(width, height,
          preserveAspectRatio: false, filter: FilterTypeEnum.CatmullRom)
      .dispose();

  void thumbnail(String format, PixerEncoder encoder) {
    final scaled = Pixer.loadScaledFromMemory(inputs[format]!,
        targetWidth: 300, targetHeight: 169);
    final small = scaled.resize(300, 300);
    small.encode(encoder);
    small.dispose();
    scaled.dispose();
  }

  return {
    for (final MapEntry(key: format, value: bytes) in inputs.entries)
      'decode_$format': () => Pixer.fromMemory(bytes).dispose(),
    'resize_320x180': resize(320, 180),
    'resize_800x450': resize(800, 450),
    'resize_3840x2160': resize(3840, 2160),
    'encode_jpeg_q90': () => decoded.encode(PixerJpegEncoder(quality: 90)),
    'encode_webp_q80': () =>
        decoded.encode(PixerWebPLossyEncoder(quality: 80)),
    'rotate_90': () => decoded.rotate90().dispose(),
    'flip_horizontal': () => decoded.flipHorizontal().dispose(),
    for (final format in inputs.keys) ...{
      'thumbnail_${format}_to_jpeg': () =>
          thumbnail(format, PixerJpegEncoder(quality: 80)),
      'thumbnail_${format}_to_webp': () =>
          thumbnail(format, PixerWebPLossyEncoder(quality: 80)),
    },
  };
}
