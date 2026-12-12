import { describe, expect, it } from 'vitest';
import type { Album } from '@/types/album';
import { copiesOf, groupCopies } from '../recordCopies';

function record(id: string, overrides: Partial<Album> = {}): Album {
  return {
    uri_release: `/album/${id}/`, release_name: 'First Album', release_artist: 'The Band',
    uri_artist: '/artist/the-band/', date_added: '2025-01-10', date_release_year: '', year_original: 1991,
    artists: [], genre_names: [], images_uri_release: { 'hi-res': '', medium: '' },
    ...overrides,
  };
}

describe('copies on the shelf', () => {
  it('groups by original release even when formats, pressing dates and case differ', () => {
    const reissue = record('new', { release_name: 'First album ', date_release_year: '2025', format_primary: 'Vinyl' });
    const other = record('second', { release_name: 'Second Album' });
    const earlier = record('old', { date_added: '2019-01-12', date_release_year: '1991', format_primary: 'CD' });
    const albums = [reissue, other, earlier];
    expect(groupCopies(albums)).toEqual([[reissue, earlier], [other]]);
    expect(copiesOf(earlier, [earlier, other, reissue])).toEqual([reissue, earlier]);
    expect(albums).toEqual([reissue, other, earlier]);
  });

  it('keeps a single addition and different artists, credits and years distinct', () => {
    const first = record('first');
    expect(groupCopies([first])).toEqual([[first]]);
    const albums = [
      first, record('alias', { uri_artist: '/artist/another/' }),
      record('joint', { release_artist: 'The Band & Friends' }),
      record('later', { year_original: 2002 }),
      record('undated1', { year_original: null }), record('undated2', { year_original: null }),
    ];
    expect(groupCopies(albums)).toEqual(albums.map(a => [a]));
  });

  it('never folds boxes or their members into a standalone copy', () => {
    const album = record('standalone');
    const albums = [
      album, record('box', { format_primary: 'Box Set' }),
      record('box-with-contents', { boxset_contents: [album] }),
      record('member', { boxset: { parent_discogs_id: '1', name: null, uri_release: null } }),
    ];
    expect(groupCopies(albums)).toEqual(albums.map(a => [a]));
    expect(copiesOf(album, albums)).toEqual([album]);
  });
});
