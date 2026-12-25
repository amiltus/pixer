# Benchmarks

Compares `pixer` with the pure Dart [`image`](https://pub.dev/packages/image)
package and with [`sharp`](https://sharp.pixelplumbing.com) (libvips, C/C++).

## Running

From this directory, `sharp` first so its numbers are included in the table:

```bash
npm install
node sharp/bench.js
dart run bin/main.dart
```

The Dart run prints a Markdown table and writes `benchmark_results.json`, which
also records the machine and versions.

## Method

- Inputs are one 1920x1080 photo saved as JPEG, PNG and WebP (`assets/`).
- Each figure is the median of 5 to 30 runs, after one warm-up.
- Resizes stretch to the exact size with a cubic (Catmull-Rom) filter.
- Thumbnails decode, fit within 300x300 and encode at quality 80, each library
  using its own shortcut for decoding at a reduced size where it has one.
- The libraries do not do identical work: `sharp` uses several threads, and
  their filters and encoders differ, so treat small gaps as ties.

## Results

Not yet published.
