import React from 'react';
import { Link } from 'react-router-dom';
import { normaliseTrackTitle } from '@/lib/trackMatching';
import { isHeadingRow, isSuiteRow, sideRuntime, type Track } from '@/lib/tracklistRows';

/** A side's running time: m:ss, or h:mm:ss for a long CD. */
function sideTime(ms: number) {
  const s = Math.round(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`;
}

/**
 * One side of the tracklist, set like the back of a sleeve: the side's letter large
 * in the page accent with its running time opposite, over a rule, then the rows with
 * dot leaders out to each track's time.
 */
export function TracklistSide({
  side,
  accent,
  spotifyIndex,
  artistPage,
}: {
  /** `title` is the side's own name ("The Ninth Wave"), set over its letter. */
  side: { label: string; tracks: Track[]; title?: string };
  accent: string;
  spotifyIndex: Map<string, string>;
  artistPage: (name: string) => string | null;
}) {
  const rows = side.tracks.filter(t => t.position || t.duration_ms || t.name);
  const { totalMs } = sideRuntime(rows);
  const trackCount = rows.filter(t => !isSuiteRow(t) && !isHeadingRow(t)).length;
  // "Side C" → the word small, the letter large.
  const [, word, letter] = /^(\S+)\s+(\S+)$/.exec(side.label) ?? [null, '', side.label];

  return (
    <div className="flex min-w-0 flex-col gap-3" style={{ '--tl-accent': accent } as React.CSSProperties}>
      {side.title && <h3 className="t-disp m-0 text-[20px] leading-tight md:text-[24px]">{side.title.replace(/^(LP|Disc)\s*(\d+)$/, '$1 $2')}</h3>}
      {side.label && (
        <div className="tl-side">
          <h4 className="m-0 flex items-baseline gap-3">
            {word && <span className="t-kicker text-[12px] text-[color:var(--cream-dim)]">{word}</span>}
            <span className="t-disp text-[36px] leading-[0.8]" style={{ color: accent }}>{letter}</span>
          </h4>
          <span className="flex items-baseline gap-2.5">
            {totalMs > 0 && <span className="t-dispn text-[22px] tabular-nums md:text-[26px]">{sideTime(totalMs)}</span>}
            <span className="t-mono text-[11px] uppercase text-[color:var(--cream-dim)]">{trackCount} {trackCount === 1 ? 'track' : 'tracks'}</span>
          </span>
        </div>
      )}
      <ol className="m-0 list-none p-0">
        {rows.map((track, i) => {
          if (isSuiteRow(track)) {
            // A suite heads its movements, which follow it with their own positions.
            const duration = track.duration_ms ? sideTime(track.duration_ms) : '';
            return (
              <li key={i} className="flex items-baseline gap-4 px-2 pb-1 pt-4">
                <span className="t-kicker flex-1" style={{ color: accent }}>{track.name}</span>
                {duration && <span className="t-mono text-[12px] text-[color:var(--cream-dim)]">{duration}</span>}
              </li>
            );
          }
          if (isHeadingRow(track)) {
            return (
              <li key={i} className="t-kicker px-2 pb-1 pt-4" style={{ color: accent }}>
                {track.name}
              </li>
            );
          }
          const spotifyId = spotifyIndex.get(normaliseTrackTitle(track.name));
          const duration = track.duration_ms ? sideTime(track.duration_ms) : '';
          return (
            <li key={i} className="tl-track text-[16px] md:text-[17px]">
              <span className="tl-pos t-mono text-[12px] font-bold">{track.position || track.track_number || i + 1}</span>
              <span className="min-w-0 font-semibold [overflow-wrap:anywhere]">
                {spotifyId ? (
                  <a href={`https://open.spotify.com/track/${spotifyId}`} target="_blank" rel="noopener noreferrer" className="underline-offset-4 hover:underline" title="Open on Spotify">
                    {track.name}
                  </a>
                ) : (
                  track.name
                )}
                {track.artists && track.artists.length > 0 && (
                  <span className="ml-2 text-[13px] font-normal text-[color:var(--cream-dim)]">
                    {track.artists.map((a, j) => {
                      const page = artistPage(a.name);
                      return (
                        <React.Fragment key={`${a.name}-${j}`}>
                          {j > 0 && ', '}
                          {page ? (
                            <Link to={page} className="underline decoration-1 underline-offset-4 hover:text-[color:var(--cream)]">
                              {a.name}
                            </Link>
                          ) : (
                            a.name
                          )}
                        </React.Fragment>
                      );
                    })}
                  </span>
                )}
              </span>
              {duration && <span className="tl-leader" aria-hidden />}
              {duration && <span className="t-mono text-[12px] tabular-nums text-[color:var(--cream-dim)]">{duration}</span>}
            </li>
          );
        })}
      </ol>
    </div>
  );
}
