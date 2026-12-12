import { useMemo, useState } from 'react';
import { RecordShelf } from '@/components/player/RecordShelf';
import { groupCopies } from '@/lib/recordCopies';
import { originalDecade, originalYear } from '@/lib/releaseYear';
import type { Album } from '@/types/album';

/** The added order comes from the page. Released keeps its decade dividers. */
export function ArtistShelf({ albums }: { albums: Album[] }) {
  const [released, setReleased] = useState(false);
  const [separate, setSeparate] = useState(false);
  const titles = useMemo(() => groupCopies(albums), [albums]);
  const hasCopies = titles.length < albums.length;
  const groups = separate ? albums.map(album => [album]) : titles;
  const decades = new Map<string, Album[][]>();
  if (released) {
    const sorted = [...groups].sort(([a], [b]) =>
      (originalYear(a) ?? Infinity) - (originalYear(b) ?? Infinity) || a.release_name.localeCompare(b.release_name));
    for (const group of sorted) {
      const name = originalDecade(group[0]) ?? 'Undated';
      const decade = decades.get(name);
      if (decade) decade.push(group);
      else decades.set(name, [group]);
    }
  }

  return (
    <div className="artist-shelf">
      <div className="shelf-heading">
        <h2 className="t-disp">On the shelf</h2>
        <span className="t-mono text-[12px] uppercase text-[color:var(--cream-dim)]">
          {hasCopies && `${titles.length} ${titles.length === 1 ? 'title' : 'titles'} · `}
          {albums.length} {albums.length === 1 ? 'record' : 'records'}
        </span>
        {albums.length > 1 && (
          <div className="shelf-order" role="group" aria-label="Discography">
            {hasCopies && (
              <button type="button" aria-pressed={separate} onClick={() => setSeparate(!separate)}>All copies</button>
            )}
            <button type="button" aria-pressed={!released} onClick={() => setReleased(false)}>Added</button>
            <button type="button" aria-pressed={released} onClick={() => setReleased(true)}>Released</button>
          </div>
        )}
      </div>
      {released ? (
        <div className="flex min-w-0 flex-col gap-12">
          {[...decades].map(([name, rows]) => (
            <section key={name}>
              <h3 className="t-disp mb-8 text-[30px]">{name}</h3>
              <RecordShelf groups={rows} />
            </section>
          ))}
        </div>
      ) : <RecordShelf groups={groups} />}
    </div>
  );
}
