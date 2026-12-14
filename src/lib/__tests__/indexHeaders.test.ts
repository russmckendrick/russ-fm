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

  it.each([
    {
      room: 'pop',
      fixed: { deck: [900, 385], feet: [764, 496], tabletop: [1120, 478], leaf: [1206, 395], pot: [1370, 440], base: [1390, 527] },
      wall: [1283, 412], artwork: [920, 160],
    },
    {
      room: 'soul-funk',
      fixed: { globe: [155, 355], lampBase: [155, 525], leaf: [1240, 285], pot: [1480, 470], base: [1480, 562] },
      wall: [1360, 323], artwork: [1100, 130],
    },
  ])('keeps the $room tabletop props out of the moving layers', async ({ room, fixed, wall, artwork }) => {
    const alpha = (name: 'mask' | 'middle') => sharp('public' + getHeaderDepthUrl('release-rooms', room, name))
      .resize(1536).extractChannel('alpha').raw().toBuffer();
    const [mask, middle] = await Promise.all([alpha('mask'), alpha('middle')]);
    const sample = ([x, y]: number[]) => [mask[y * 1536 + x], middle[y * 1536 + x]];
    for (const [prop, point] of Object.entries(fixed)) expect(sample(point), prop).toEqual([0, 0]);
    expect(sample(wall), 'wall between leaves').toEqual([255, 0]);
    expect(sample(artwork), 'poster or disco ball').toEqual([255, 255]);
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
