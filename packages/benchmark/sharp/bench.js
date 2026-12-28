// The libvips side of the benchmark. Keep operations and settings in step
// with bin/main.dart. Run from packages/benchmark: `node sharp/bench.js`.
const fs = require('fs');
const sharpPath = process.env.SHARP_PATH || 'sharp';
const sharp = require(sharpPath);
sharp.cache(false);

const input = (ext) => fs.readFileSync(`assets/example_img.${ext}`);

async function median(run) {
  await run(); // warm-up
  const times = [];
  const start = performance.now();
  while (times.length < 5 || (times.length < 30 && performance.now() - start < 2000)) {
    const t = performance.now();
    await run();
    times.push(performance.now() - t);
  }
  times.sort((a, b) => a - b);
  return Number(times[times.length >> 1].toFixed(2));
}

(async () => {
  const results = {};
  const add = async (name, run) => {
    results[name] = await median(run);
    console.log(`${name}: ${results[name]} ms`);
  };

  for (const ext of ['jpg', 'png', 'webp']) {
    const bytes = input(ext);
    await add(`decode_${ext}`, () => sharp(bytes).raw().toBuffer());
  }

  const { data, info } = await sharp(input('jpg')).raw().toBuffer({ resolveWithObject: true });
  const decoded = () => sharp(data, { raw: info });
  for (const [w, h] of [[320, 180], [800, 450], [3840, 2160]]) {
    await add(`resize_${w}x${h}`, () =>
      decoded().resize(w, h, { fit: 'fill', kernel: 'cubic' }).raw().toBuffer());
  }
  await add('encode_jpeg_q90', () =>
    decoded().jpeg({ quality: 90, chromaSubsampling: '4:4:4', optimiseCoding: false }).toBuffer());
  await add('encode_webp_q80', () => decoded().webp({ quality: 80 }).toBuffer());
  await add('rotate_90', () => decoded().rotate(90).raw().toBuffer());
  await add('flip_horizontal', () => decoded().flop().raw().toBuffer());

  for (const ext of ['jpg', 'png', 'webp']) {
    const bytes = input(ext);
    const thumbnail = () => sharp(bytes).rotate().resize(300, 300, { fit: 'inside' });
    await add(`thumbnail_${ext}_to_jpeg`, () => thumbnail().jpeg({ quality: 80, optimiseCoding: false }).toBuffer());
    await add(`thumbnail_${ext}_to_webp`, () => thumbnail().webp({ quality: 80 }).toBuffer());
  }

  fs.writeFileSync('results_sharp.json', JSON.stringify({
    sharp: require(`${sharpPath}/package.json`).version,
    libvips: sharp.versions.vips,
    node: process.version,
    results,
  }, null, 2));
})();
