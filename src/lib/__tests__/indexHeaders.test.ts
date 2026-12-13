import sharp from 'sharp';
import { describe, expect, it } from 'vitest';
import depth from '../../config/header-depth.json';
import headers from '../../config/index-headers.json';
import walls from '../../config/artist-walls.json';
import rooms from '../../config/release-rooms.json';
import { TV_ROOMS } from '../tv';
import { getArtistWallUrl, getHeaderDepthUrl, getIndexHeaderUrl, getReleaseRoomUrl, getRoomTintUrl, getTvRoomUrl, type HeaderFamily } from '../image-utils';

const sources = {
  'index-headers': { ids: Object.keys(headers), photo: getIndexHeaderUrl },
  'release-rooms': { ids: [...Object.keys(rooms), 'box-table'], photo: getReleaseRoomUrl },
  'artist-walls': { ids: Object.keys(walls), photo: getArtistWallUrl },
  'tv-rooms': { ids: TV_ROOMS.map(room => room.id), photo: getTvRoomUrl },
};

describe('separated header artwork', () => {
  // In 1536px mask coordinates, cover the props above and below the tabletop.
  it.each([
    { room: 'prog-art', prop: 'lava lamp', bounds: { left: 48, top: 160, width: 136, height: 452 } },
    { room: 'shelves', prop: 'plant and pot', bounds: { left: 88, top: 48, width: 292, height: 492 } },
  ])('keeps the entire $prop on the $room foreground', async ({ room, bounds }) => {
    const mask = sharp('public' + getHeaderDepthUrl('release-rooms', room, 'mask'));
    const alpha = await mask.extract(bounds).extractChannel('alpha').raw().toBuffer();
    expect(alpha.every(value => value === 0)).toBe(true);
  });

  for (const family of Object.keys(sources) as HeaderFamily[]) {
    it(`includes every photo in ${family}`, () => {
      expect([...depth[family]].sort()).toEqual([...sources[family].ids].sort());
    });
    for (const id of depth[family]) {
      it(`keeps the foreground clear in ${family}/${id}`, async () => {
        const layer = (name: 'back' | 'middle' | 'mask') => sharp('public' + getHeaderDepthUrl(family, id, name));
        const table = family === 'release-rooms' && id === 'box-table';
        const photo = sharp('public' + sources[family].photo(id, table ? 'hi-res' : 'medium'));
        const { width, height } = await photo.metadata();
        const [back, middle, mask] = await Promise.all([layer('back').metadata(), layer('middle').metadata(), layer('mask').metadata()]);
        for (const image of [back, middle, mask]) {
          expect(image.width / image.height).toBeCloseTo(width / height, 2);
        }
        expect(middle.hasAlpha).toBe(true);
        const coverage = await layer('mask').extractChannel('alpha').raw().toBuffer();
        expect(coverage.includes(255)).toBe(true);
        if (table) {
          // No cut-outs. Keep the leaves in the upper left, with open wood in the centre.
          expect(coverage[60 * mask.width + 72]).toBe(0);
          expect(coverage[Math.floor(coverage.length / 2) + Math.floor(mask.width / 2)]).toBe(255);
          return;
        }
        const holes = await photo.resize(mask.width, mask.height).extractChannel('alpha').raw().toBuffer();
        expect(holes.some((alpha, i) => alpha < 128 && coverage[i] > 0)).toBe(false);
        if (family === 'release-rooms' || family === 'tv-rooms') {
          const tint = await sharp('public' + getRoomTintUrl(family, id)).extractChannel('alpha').raw().toBuffer();
          expect(tint.equals(holes)).toBe(true);
        }
      });
    }
  }
});
