import { useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { ArrowUpRight, Layers } from 'lucide-react';
import { loadDetailJson } from '@/lib/collection';
import { getAlbumImageFromData } from '@/lib/image-utils';
import { originalYear } from '@/lib/releaseYear';
import type { Album } from '@/types/album';
import { Sleeve } from './Sleeve';
import { Sticker } from './Sticker';

function format(album: Album) {
  if (album.boxset) return 'In box set';
  if (album.format_primary === 'Vinyl' && album.vinyl_discs) return album.vinyl_discs + '×LP';
  return album.format_primary;
}

function added(album: Album) {
  if (!album.date_added) return null;
  const date = new Date(album.date_added + 'T12:00:00');
  return 'Added ' + date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });
}

function Pressing({ album, current }: { album: Album; current: boolean }) {
  const [year, setYear] = useState<number>();
  useEffect(() => {
    if (!album.json_detailed_release) return;
    let alive = true;
    loadDetailJson<{ year?: number }>(album.json_detailed_release)
      .then(data => { if (alive && data.year && data.year > 1800) setYear(data.year); })
      .catch(() => {}); // The index still provides format, country and date added.
    return () => { alive = false; };
  }, [album]);

  const label = [year, format(album), album.country, album.vinyl_colours?.join(' / ')].filter(Boolean).join(' · ');
  const content = (
    <>
      <img width={42} height={42} src={getAlbumImageFromData(album.uri_release, 'medium')} alt="" />
      <span className="min-w-0">
        <b>{label || album.release_name}</b>
        <span className="t-mono mt-1 block text-[11px] uppercase text-[color:var(--cream-dim)]">
          {[added(album), current && 'This copy'].filter(Boolean).join(' · ')}
        </span>
      </span>
      {!current && <ArrowUpRight className="ml-auto shrink-0" size={16} aria-hidden />}
    </>
  );
  return current ? <div className="pressing-link">{content}</div> : (
    <Link className="pressing-link" to={album.uri_release}>{content}</Link>
  );
}

/** Mount the rows only when opened so an artist shelf doesn't fetch every detail file. */
export function RecordCopies({ copies, current }: { copies: Album[]; current?: string }) {
  const [open, setOpen] = useState(false);
  if (copies.length < 2) return null;
  return (
    <details className="record-copies" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>
        {current && <Layers size={17} aria-hidden />}
        {copies.length} copies{current && ' on the shelf'}
      </summary>
      {open && copies.map(a => <Pressing key={a.uri_release} album={a} current={a.uri_release === current} />)}
    </details>
  );
}

export function RecordShelf({ groups, stickers = false }: { groups: Album[][]; stickers?: boolean }) {
  return (
    <div className="record-shelf" data-size={Math.min(groups.length, 5)}>
      {groups.map(copies => {
        const [album, second] = copies;
        const meta = [originalYear(album), format(album), album.country].filter(Boolean);
        const extra = [album.vinyl_colours?.join(' / '), !stickers && !second && added(album)].filter(Boolean);
        return (
          <article key={album.uri_release} className="min-w-0">
            <Link to={album.uri_release} className="shelf-record">
              <div className="shelf-jacket">
                {second && <img className="shelf-second" src={getAlbumImageFromData(second.uri_release, 'medium')} alt="" loading="lazy" />}
                <Sleeve src={getAlbumImageFromData(album.uri_release, 'medium')} alt="" className="aspect-square" shrinkwrap>
                  {stickers && album.date_added && <Sticker date={album.date_added} size="sm" className="right-[6%] top-[6%]" />}
                </Sleeve>
              </div>
              <h3>{album.release_name}</h3>
              <p>{album.release_artist}</p>
              {meta.length > 0 && <small>{meta.join(' · ')}</small>}
              {extra.length > 0 && <small>{extra.join(' · ')}</small>}
            </Link>
            <RecordCopies copies={copies} />
          </article>
        );
      })}
    </div>
  );
}
