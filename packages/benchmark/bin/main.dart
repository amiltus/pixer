import 'dart:convert';
import 'dart:io';

import 'package:benchmarks/dart_image_benchmark.dart';
import 'package:benchmarks/pixer_benchmark.dart';

/// Median time of [run] in milliseconds, after one warm-up call.
double measure(void Function() run) {
  run();
  final times = <double>[];
  final total = Stopwatch()..start();
  while (times.length < 5 ||
      (times.length < 30 && total.elapsedMilliseconds < 2000)) {
    final watch = Stopwatch()..start();
    run();
    times.add(watch.elapsedMicroseconds / 1000);
  }
  times.sort();
  return double.parse(times[times.length ~/ 2].toStringAsFixed(2));
}

/// Run from packages/benchmark, after `node sharp/bench.js`.
void main() {
  final sharpFile = File('results_sharp.json');
  final sharp = sharpFile.existsSync()
      ? jsonDecode(sharpFile.readAsStringSync()) as Map<String, dynamic>
      : null;
  final sharpResults = sharp?['results'] as Map<String, dynamic>? ?? {};

  final pixer = pixerBenchmarks();
  final dartImage = dartImageBenchmarks();
  final results = <String, Map<String, num?>>{};
  for (final MapEntry(key: name, value: run) in pixer.entries) {
    stderr.writeln(name);
    final other = dartImage[name];
    results[name] = {
      'pixer_ms': measure(run),
      'dart_image_ms': other == null ? null : measure(other),
      'sharp_ms': sharpResults[name] as num?,
    };
  }

  File('benchmark_results.json').writeAsStringSync(
    const JsonEncoder.withIndent('  ').convert({
      'timestamp': DateTime.now().toIso8601String(),
      'os': '${Platform.operatingSystem} ${Platform.operatingSystemVersion}',
      'processors': Platform.numberOfProcessors,
      'dart': Platform.version,
      'sharp': sharp?['sharp'],
      'libvips': sharp?['libvips'],
      'results': results,
    }),
  );

  String cell(num? ms) => ms == null ? '–' : ms.toStringAsFixed(1);
  print('| Operation | pixer (ms) | image (ms) | sharp (ms) |');
  print('| --- | ---: | ---: | ---: |');
  results.forEach((name, row) => print(
      '| $name | ${cell(row['pixer_ms'])} | ${cell(row['dart_image_ms'])} '
      '| ${cell(row['sharp_ms'])} |'));
}
