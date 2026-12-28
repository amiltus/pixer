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
- JPEG is written with 4:4:4 color and without optimized Huffman tables in
  every library. `sharp` optimizes them by default, which for this photo gave a
  2% smaller file and took about three times as long.
- The libraries do not do identical work: `sharp` uses several threads, and
  their filters and encoders differ, so treat small gaps as ties.

## Results

pixer 0.1.0, 25 December 2026, on an Apple M3 Pro (11 cores, 18 GB), macOS
26.5.2, Dart 3.14.0, Node 24.11.0, sharp 0.34.5 (libvips 8.17.3). Times are in
milliseconds; lower is better.

| Operation | pixer | image | sharp |
| --- | ---: | ---: | ---: |
| Decode JPEG | 6.8 | 75.4 | 8.4 |
| Decode PNG | 11.5 | 55.3 | 17.8 |
| Decode WebP | 17.0 | 121.7 | 21.1 |
| Resize to 320x180 | 1.6 | 44.6 | 1.0 |
| Resize to 800x450 | 3.5 | 277.1 | 1.1 |
| Resize to 3840x2160 | 16.4 | 6,472.5 | 22.6 |
| Encode JPEG (quality 90) | 6.4 | 102.5 | 6.7 |
| Encode lossy WebP (quality 80) | 111.1 | – | 126.2 |
| Rotate 90° | 1.8 | 34.0 | 1.5 |
| Flip horizontally | 1.8 | 40.5 | 0.8 |
| Thumbnail, JPEG to JPEG | 5.5 | 126.2 | 6.0 |
| Thumbnail, JPEG to WebP | 8.8 | – | 9.5 |
| Thumbnail, PNG to JPEG | 14.5 | 102.9 | 18.8 |
| Thumbnail, PNG to WebP | 17.4 | – | 22.3 |
| Thumbnail, WebP to JPEG | 17.1 | 171.4 | 15.3 |
| Thumbnail, WebP to WebP | 20.8 | – | 18.8 |

- pixer is much faster than `image` in every operation both support.
- Against `sharp`, pixer is ahead at decoding, the large upscale, lossy WebP
  encoding and thumbnails from JPEG and PNG. The JPEG encode and JPEG
  thumbnail gaps are small enough to call ties.
- `sharp` is ahead at small resizes, rotating, flipping and thumbnails from WebP.

These are one machine and one photo, so expect other figures elsewhere.
