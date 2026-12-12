import { useMemo, useState } from 'react';
import { LinerNotes } from '@/components/player/LinerNotes';
import { RecordShelf } from '@/components/player/RecordShelf';
import { groupCopies } from '@/lib/recordCopies';
import { originalDecade, originalYear } from '@/lib/releaseYear';
import type { Album } from '@/types/album';

function Biography({ text }: { text: string }) {
  const [expanded, setExpanded] = useState(false);
  const first = text.split('\n', 1)[0].trim();
  const sentence = first.slice(0, 320).lastIndexOf('. ');
  const word = first.lastIndexOf(' ', 310);
  const lead = first.length <= 320 ? first : sentence > 55
    ? first.slice(0, sentence + 1)
    : first.slice(0, word > 0 ? word : 310) + '…';
  return (
    <section className="shelf-biography">
      <h2 className="t-disp mb-4 text-[24px]">Biography</h2>
      {expanded ? <LinerNotes text={text} wide /> : <p>{lead}</p>}
      {lead !== text && (
        <button type="button" className="mt-2 min-h-11 font-bold hover:underline" aria-expanded={expanded}
          onClick={() => setExpanded(value => !value)}>
          {expanded ? 'Show less' : 'Read biography'}
        </button>
      )}
    </section>
  );
}

/** The added order comes from the page. Released keeps its decade dividers. */
export function ArtistShelf({ albums, bio }: { albums: Album[]; bio: string | null }) {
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
    <div className="artist-shelf" data-short={!!bio && groups.length <= 2}>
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
      {bio && <Biography text={bio} />}
    </div>
  );
}
