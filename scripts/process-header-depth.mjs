// Convert a visually checked Nano Banana 3 decomposition to the three static
// files used by HeaderDepth. Input: <folder>/<family>/<id>/{0,1,2}.png.
// The returned PNG order varies. The key and the alpha channel identify the
// foreground and the inpainted background independently of their filenames.
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import sharp from 'sharp';

const [folder, ...rooms] = process.argv.slice(2);
if (!folder || !rooms.length) throw new Error('Usage: node scripts/process-header-depth.mjs <folder> <family>/<id> ...');

async function inspect(file, aspect) {
  const { width, height } = await sharp(file).metadata();
  if (Math.abs(width / height - aspect) > 0.01) throw new Error(`Wrong aspect ratio in ${file}`);
  const pixels = await sharp(file).resize(480).ensureAlpha().raw().toBuffer();
  let solid = 0, green = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    solid++;
    if (pixels[i + 1] - Math.max(pixels[i], pixels[i + 2]) > 65) green++;
  }
  return { file, solid: 4 * solid / pixels.length, green };
}

// The tabletop matte bisects the prog-art lava lamp and the shelves plant.
// Keep the original left quarter down to the solid cabinet. The strip above
// the sleeve from x=384 to 420 stays clear of both props even at full pan.
function keepTabletopProps(matte, width) {
  const fixedWidth = 384, fadeWidth = 36, cabinetY = 768;
  for (let y = 0; y < cabinetY; y++) {
    for (let x = 0; x < fixedWidth + fadeWidth; x++) {
      const alphaIndex = (y * width + x) * 4 + 3;
      const opacity = Math.max(0, x - fixedWidth) / fadeWidth;
      matte[alphaIndex] = Math.round(matte[alphaIndex] * opacity);
    }
  }
}

// Only the posters and disco ball stay on these middle planes. The cuts
// run through transparent space at 1536px. Keep the neon star with the
// plant because its cable disappears behind the leaves.
const middleBounds = {
  'release-rooms/pop': { width: 1184, height: 312 },
  'release-rooms/soul-funk': { width: 1240, height: 248 },
};

for (const room of rooms) {
  // The box table is a flat lay. Its covers are laid over an intact photo,
  // so there are no green openings. The small leaf layer stays in front.
  const table = room === 'release-rooms/box-table';
  const base = `public/${room}-${table ? 'hi-res' : 'medium'}.webp`;
  const { width, height } = await sharp(base).metadata();
  const layers = await Promise.all([0, 1, 2].map(n => inspect(join(folder, room, n + '.png'), width / height)));
  const [back, middle, front] = layers.sort((a, b) => b.solid - a.solid);
  if (!table && middle.green > front.green) [layers[1], layers[2]] = [front, middle];
  const [, objects, near] = layers;
  const invalid = table ? near.solid < 0.001 || objects.solid > 0.5 : near.green < 100 || objects.green > 50 || back.green > 50;
  if (back.solid < 0.995 || invalid || objects.solid < 0.001) {
    throw new Error(`Check the layers for ${room}: ${JSON.stringify(layers)}`);
  }

  // Reveal the two distant layers through an inverse foreground matte. Keep
  // the original keyed photo underneath, including every interactive opening.
  const w = 1536, h = Math.round(w * height / width);
  const alpha = file => sharp(file).resize(w, h, { fit: 'fill' }).ensureAlpha().extractChannel('alpha').raw().toBuffer();
  const [foreground, original] = await Promise.all([alpha(near.file), alpha(base)]);
  const moving = middleBounds[room];
  if (moving) {
    // Transfer just the silhouettes so the wall still moves between leaves.
    const props = await alpha(objects.file);
    for (let i = 0; i < props.length; i++) {
      if (i >= moving.height * w || i % w >= moving.width) foreground[i] = Math.max(foreground[i], props[i]);
    }
  }
  if (room === 'release-rooms/pop') {
    // The decomposition also lost the back strip of the table, including
    // the cassette deck's feet and shadow. Follow the original rear edge.
    const surface = await sharp(Buffer.from(`<svg width="${w}" height="${h}" xmlns="http://www.w3.org/2000/svg">
      <path d="M690 479 H735 L1070 470 L1190 467 H1300 L1439 490 L1476 524 V550 H690 Z"/>
    </svg>`)).extractChannel('alpha').raw().toBuffer();
    for (let i = 0; i < surface.length; i++) foreground[i] = Math.max(foreground[i], surface[i]);
  }
  const matte = Buffer.alloc(w * h * 4, 255);
  let missing = 0, holes = 0;
  for (let i = 0; i < foreground.length; i++) {
    if (original[i] < 128) {
      holes++;
      if (foreground[i] < 128) missing++;
    }
    matte[i * 4 + 3] = original[i] === 255 ? 255 - foreground[i] : 0;
  }
  if (!table && (!holes || missing / holes > 0.04)) throw new Error(`Foreground misaligned for ${room} (${missing}/${holes})`);

  if (room === 'release-rooms/prog-art' || room === 'release-rooms/shelves') {
    keepTabletopProps(matte, w);
  }

  const dest = join('public/header-depth', room);
  await mkdir(dest, { recursive: true });
  const layerWidth = 1920;
  const convert = (file, name, quality) => {
    const image = sharp(file).resize(layerWidth);
    if (moving && name === 'middle') {
      // Remove the duplicate props without shifting the remaining artwork.
      const scale = layerWidth / w;
      const width = Math.round(moving.width * scale), height = Math.round(moving.height * scale);
      image.extract({ left: 0, top: 0, width, height });
      image.extend({ right: layerWidth - width, bottom: Math.round(h * scale) - height, background: 'transparent' });
    }
    if (room === 'index-headers/coloured' && name === 'middle') {
      // The six pegs above the discs were also included in the middle
      // plane. Keep only the originals attached to the records.
      image.composite([{
        input: { create: { width: 1920, height: 70, channels: 4, background: '#fff' } },
        top: 470, left: 0, blend: 'dest-out',
      }]);
    }
    return image.webp({ quality }).toFile(join(dest, name + '.webp'));
  };
  const output = await Promise.all([
    convert(back.file, 'back', 80),
    convert(objects.file, 'middle', 82),
    sharp(matte, { raw: { width: w, height: h, channels: 4 } }).webp({ lossless: true }).toFile(join(dest, 'mask.webp')),
  ]);
  console.log(room, 'back/middle/front', layers.map(l => l.file.split('/').pop()).join(' '), 'uncovered', missing, '/', holes,
    Math.round(output.reduce((sum, f) => sum + f.size, 0) / 1024), 'KiB');
}
