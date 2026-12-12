// The colour wash only needs the photo's alpha. Keep it separate so a
// responsive <img> never needs a second full-size photo for its CSS mask.
import { readdir } from 'node:fs/promises';
import sharp from 'sharp';

for (const family of ['release-rooms', 'tv-rooms']) {
  const dir = `public/${family}`;
  for (const file of await readdir(dir)) {
    if (!file.endsWith('-medium.webp')) continue;
    const { data, info } = await sharp(`${dir}/${file}`).resize(1536).extractChannel('alpha').raw().toBuffer({ resolveWithObject: true });
    const { width, height } = info;
    await sharp({ create: { width, height, channels: 3, background: '#fff' } })
      .joinChannel(data, { raw: { width, height, channels: 1 } })
      .webp({ lossless: true })
      .toFile(`${dir}/${file.replace('-medium.webp', '-tint.webp')}`);
  }
}
