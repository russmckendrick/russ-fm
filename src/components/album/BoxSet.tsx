import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { Link } from 'react-router-dom';
import { ArrowLeft, ArrowRight } from 'lucide-react';
import { AlbumScrobbleButton } from '@/components/AlbumScrobbleButton';
import { HeaderDepth } from '@/components/layout/HeaderDepth';
import { Sleeve, Vinyl } from '@/components/player';
import type { AlbumColorPalette } from '@/hooks/useAlbumColors';
import { useHeaderMotion } from '@/hooks/useHeaderMotion';
import { useVinylColours } from '@/hooks/useVinylColours';
import { boxCoverSlots, boxSides, type BoxDisc } from '@/lib/boxDiscs';
import { GLASS_TONE } from '@/lib/glassBand';
import { getAlbumImageFromData, getReleaseRoomUrl } from '@/lib/image-utils';
import { toScrobbleTracks } from '@/lib/scrobbleTracks';
import { floodFor, type Flood } from '@/lib/sleeveColour';
import { discLook, vinylLook } from '@/lib/vinylLook';
import { TracklistSide } from './TracklistSide';
import './box-set.css';

interface BoxProps {
  boxUri: string;
  discs: BoxDisc[];
}

interface BoxTableProps extends BoxProps {
  selected: number | null;
  onSelect: (i: number | null) => void;
  boxTitle: string;
  bottomInset: number;
  tint: string;
}

/** The real box and up to four of its sleeves laid out on the listening table. */
export function BoxTable({ boxUri, boxTitle, discs, selected, onSelect, bottomInset, tint }: BoxTableProps) {
  const table = useRef<HTMLDivElement>(null);
  const motion = useHeaderMotion(table);
  const slots = boxCoverSlots(discs, selected);

  return (
    <div
      ref={table}
      {...motion}
      className="box-table room-top-shade"
      style={{ '--table-inset': `${bottomInset}px`, '--table-tint': tint } as CSSProperties}
    >
      <div className="box-table-scene" aria-hidden>
        <div className="box-table-photo">
          <img src={getReleaseRoomUrl('box-table')} alt="" fetchPriority="high" />
          {motion && <HeaderDepth family="release-rooms" room="box-table" />}
        </div>
      </div>
      <div className="box-hero-art">
        {slots.map((index, slot) => {
          const disc = index === null ? null : discs[index];
          const name = disc?.title ?? `${boxTitle} box set`;
          const uri = disc?.member?.uri_release ?? boxUri;
          return (
            <button
              key={index ?? 'lid'}
              type="button"
              className="box-jacket"
              data-slot={slot}
              aria-label={slot === 0 ? `View contents of ${name}` : `Show ${name} on the table`}
              onClick={() => {
                if (slot === 0) {
                  document.getElementById(`box-tab-${selected ?? 0}`)?.focus({ preventScroll: true });
                  document.getElementById('tracklist')?.scrollIntoView();
                } else {
                  onSelect(index);
                }
              }}
            >
              <Sleeve src={getAlbumImageFromData(uri, slot === 0 || !disc ? 'hi-res' : 'medium')} alt={name} loading="eager" shrinkwrap={slot === 0}>
                {disc && !disc.member && <span className="box-insert t-cond">{disc.title}</span>}
              </Sleeve>
            </button>
          );
        })}
      </div>
    </div>
  );
}

interface BoxContentsProps extends BoxProps {
  selected: number;
  onSelect: (i: number) => void;
  colours: Record<string, AlbumColorPalette> | null;
  boxFlood: Flood;
  artist: string;
  accent: string;
  spotifyIndex: Map<string, string>;
  artistPage: (name: string) => string | null;
  /** The colours of each member's discs in this box, keyed by uri_release. */
  memberDiscs?: Map<string, Array<string | null>>;
}

const number = (n: number) => String(n).padStart(2, '0');

export function BoxContents(props: BoxContentsProps) {
  const { boxUri, discs, selected, onSelect, accent } = props;
  const rail = useRef<HTMLDivElement>(null);
  const disc = discs[selected];

  // Keep a newly picked tab visible without moving the whole page vertically.
  useLayoutEffect(() => {
    const row = rail.current;
    const active = row?.children[selected] as HTMLElement | undefined;
    if (!row || !active) return;
    const centre = () => {
      row.scrollLeft = active.offsetLeft + (active.offsetWidth - row.clientWidth) / 2;
    };
    centre();
    const observer = new ResizeObserver(centre);
    observer.observe(row);
    return () => observer.disconnect();
  }, [selected, boxUri, discs.length]);

  if (!disc) return null;
  const step = (delta: number) => (selected + delta + discs.length) % discs.length;
  const pick = (index: number) => {
    onSelect(index);
    const section = rail.current?.closest('section');
    const title = section?.querySelector('.box-panel-title');
    if (title && title.getBoundingClientRect().bottom > window.innerHeight) {
      section?.scrollIntoView({ block: 'start' });
    }
  };

  return (
    <section id="tracklist" className="scroll-mt-28" style={{ '--box-accent': accent } as CSSProperties}>
      <div className="flex items-center justify-between gap-3">
        <h2 className="t-disp m-0 text-[clamp(24px,5vw,44px)]">In this box</h2>
        {discs.length > 1 && (
          <div className="flex items-center gap-2">
            <span className="t-mono mr-3 hidden text-[13px] sm:block" aria-live="polite">
              {number(selected + 1)} <span className="text-[color:var(--cream-dim)]">/ {number(discs.length)}</span>
            </span>
            <button type="button" className="box-step" aria-label="Previous album" onClick={() => pick(step(-1))}>
              <ArrowLeft size={20} aria-hidden />
            </button>
            <button type="button" className="box-step" aria-label="Next album" onClick={() => pick(step(1))}>
              <ArrowRight size={20} aria-hidden />
            </button>
          </div>
        )}
      </div>
      <div
        ref={rail}
        className="box-rail shelf-scroll"
        role="tablist"
        aria-label="Albums in this box"
        onKeyDown={event => {
          const to = { ArrowLeft: step(-1), ArrowRight: step(1), Home: 0, End: discs.length - 1 }[event.key];
          if (to === undefined) return;
          event.preventDefault();
          pick(to);
          (rail.current?.children[to] as HTMLElement)?.focus({ preventScroll: true });
        }}
      >
        {discs.map((d, i) => (
          <button
            key={d.member?.uri_release ?? i}
            type="button"
            role="tab"
            id={`box-tab-${i}`}
            aria-controls="box-panel"
            aria-selected={selected === i}
            tabIndex={selected === i ? 0 : -1}
            onClick={() => pick(i)}
            title={d.title}
          >
            <span className="sleeve block aspect-square">
              <img src={getAlbumImageFromData(d.member?.uri_release ?? boxUri, 'medium')} alt="" loading="lazy" />
              {!d.member && <span className="box-insert t-cond">{d.title}</span>}
            </span>
            <span className="box-caption">
              <span className="t-mono" aria-hidden>{number(i + 1)}</span>
              <span className="line-clamp-2">{d.title}</span>
            </span>
          </button>
        ))}
      </div>
      <div id="box-panel" role="tabpanel" aria-labelledby={`box-tab-${selected}`} tabIndex={0}>
        <BoxPanel key={`${boxUri}-${selected}`} {...props} disc={disc} />
      </div>
    </section>
  );
}

function BoxPanel({ disc, selected, discs, artist, memberDiscs, boxUri, boxFlood, colours, accent, spotifyIndex, artistPage }: BoxContentsProps & { disc: BoxDisc }) {
  const [scrobbling, setScrobbling] = useState(false);
  const vinylOf = useVinylColours();
  const uri = disc.member?.uri_release ?? boxUri;
  const cover = getAlbumImageFromData(uri, 'hi-res');
  const palette = colours?.[uri];
  const flood = palette ? floodFor(palette) : boxFlood;
  const pressing = memberDiscs?.get(uri);
  const sides = boxSides(disc.tracks);
  const tracks = toScrobbleTracks(disc.tracks);
  return (
    <div className="box-panel">
      <div className="box-record">
        <Vinyl
          label={flood.flood}
          cover={getAlbumImageFromData(uri, 'medium')}
          look={pressing ? vinylLook(pressing.find(Boolean) ?? null) : discLook(vinylOf(uri), 0)}
          fast={scrobbling}
          className="left-[2%] top-[2%] h-[96%] w-[96%] motion-safe:transition-transform motion-safe:duration-700"
          style={{ transform: `translateX(${scrobbling ? 43 : 25}%)` }}
        />
        <Sleeve src={cover} alt={disc.title} shrinkwrap className="h-full w-full">
          {!disc.member && <span className="box-insert t-cond">{disc.title}</span>}
        </Sleeve>
      </div>
      <div className="box-panel-title">
        <p className="t-kicker m-0 text-[color:var(--cream-dim)]">
          {disc.member ? 'Album' : 'Section'} {selected + 1} of {discs.length}
          {tracks.length > 0 && ` · ${tracks.length} ${tracks.length === 1 ? 'track' : 'tracks'}`}
        </p>
        <h3 className="t-cond m-0 mt-2">{disc.title}</h3>
      </div>
      <div className="box-actions flex flex-wrap gap-2.5">
        {tracks.length > 0 && (
          <AlbumScrobbleButton
            album={{ artist, album: disc.title, tracks }}
            tone={GLASS_TONE}
            mobileLabel="Scrobble"
            onActiveChange={setScrobbling}
          />
        )}
        {disc.member && (
          <Link to={disc.member.uri_release} className="pill">
            Open album <ArrowRight className="h-4 w-4" aria-hidden />
          </Link>
        )}
      </div>
      <div className="box-sides">
        {sides.map((side, i) => (
          <TracklistSide key={i} side={side} accent={accent} spotifyIndex={spotifyIndex} artistPage={artistPage} />
        ))}
        {!sides.length && <p className="m-0 text-[color:var(--cream-dim)]">This album has no separate tracklist in the box set listing.</p>}
      </div>
    </div>
  );
}
