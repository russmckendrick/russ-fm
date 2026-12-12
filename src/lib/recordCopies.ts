import type { Album } from '@/types/album';
import { originalYear } from './releaseYear';

// The index has no master ID. Require the same credit, title and original
// year. Keep boxes, linked members and uncertain matches individually filed.
function copyKey(album: Album): string {
  const year = originalYear(album);
  if (!year || !album.uri_artist || album.boxset || album.boxset_contents?.length || album.format_primary === 'Box Set') {
    return album.uri_release;
  }
  return JSON.stringify([album.uri_artist, album.release_artist, album.release_name.trim().toLowerCase(), year]);
}

/** Preserve the input order, including the first (displayed) copy of each title. */
export function groupCopies(albums: Album[]): Album[][] {
  const groups = new Map<string, Album[]>();
  for (const album of albums) {
    const key = copyKey(album);
    const group = groups.get(key);
    if (group) group.push(album);
    else groups.set(key, [album]);
  }
  return [...groups.values()];
}

export function copiesOf(album: Album, collection: Album[]): Album[] {
  const key = copyKey(album);
  return collection
    .filter(a => a.uri_artist === album.uri_artist && copyKey(a) === key)
    .sort((a, b) => b.date_added.localeCompare(a.date_added));
}
