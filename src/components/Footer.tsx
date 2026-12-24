import { useMemo } from "react";
import { Link, useLocation } from "react-router-dom";
import { appConfig } from "@/config/app.config";
import { HeroRecord, PillLink } from "@/components/player";
import { useFloodValue } from "@/components/player/flood-context";
import { vinylLook } from "@/lib/vinylLook";
import { useAlbumColorMap } from "@/hooks/useAlbumColors";
import { excludeBoxsetMembers } from "@/lib/boxsets";
import { useCollection } from "@/lib/collection";
import { shuffleLink, SHUFFLE_PATH } from "@/lib/shuffleLink";
import { getAlbumImageFromData, getHeaderDepthUrl } from "@/lib/image-utils";
import { floodFor, GROUND } from "@/lib/sleeveColour";

const COLUMNS = [
  {
    title: "Collection",
    links: [
      { label: "Albums", href: "/albums/1" },
      { label: "Artists", href: "/artists/1" },
      { label: "Genres", href: "/genres" },
      { label: "Shuffle", href: SHUFFLE_PATH },
    ],
  },
  {
    title: "Browse",
    links: [
      { label: "Overview", href: "/browse" },
      { label: "Labels", href: "/labels" },
      { label: "Decades", href: "/decades" },
      { label: "Countries", href: "/countries" },
      { label: "Coloured vinyl", href: "/coloured-vinyl" },
    ],
  },
  {
    title: "More",
    links: [
      { label: "Stats", href: "/stats" },
      { label: "Wrapped", href: "/wrapped" },
    ],
  },
];

/** How many recent additions make up the colour strip along the top. */
const STRIP = 40;

export function Footer() {
  const { footer } = appConfig;
  const year = new Date().getFullYear();
  const { pathname } = useLocation();
  const { flood, cover, vinyl } = useFloodValue();
  const { albums: raw } = useCollection();
  const colourMap = useAlbumColorMap();

  const summary = useMemo(() => {
    if (!raw.length) return null;
    const albums = excludeBoxsetMembers(raw);
    const recent = [...albums].sort((a, b) => b.date_added.localeCompare(a.date_added));
    const first = recent[recent.length - 1]?.date_added;
    return {
      records: albums.length,
      artists: new Set(albums.map((a) => a.release_artist)).size,
      since: first ? new Date(first).toLocaleString("en-GB", { month: "long", year: "numeric" }) : null,
      strip: recent.slice(0, STRIP).map((a) => floodFor(colourMap?.[a.uri_release]).flood),
      latest: recent[0],
      latestFlood: recent[0] ? floodFor(colourMap?.[recent[0].uri_release]).flood : null,
    };
  }, [raw, colourMap]);

  const latest = summary?.latest;
  const sleeve = cover || (latest && getAlbumImageFromData(latest.uri_release));
  const pressing = cover ? vinyl : latest?.vinyl_colours?.[0];
  const look = useMemo(() => vinylLook(pressing), [pressing]);
  const discLabel = flood !== GROUND ? flood : summary?.latestFlood ?? "var(--neutral-flood)";

  return (
    <footer className="relative mt-24 overflow-hidden bg-[color:var(--ground)] text-[color:var(--cream)]">
      <div className="flex h-1.5" aria-hidden>
        {summary?.strip.map((colour, i) => (
          <span key={i} className="flex-1" style={{ background: colour }} />
        ))}
      </div>

      <img
        className="footer-shelves"
        src={getHeaderDepthUrl("release-rooms", "shelves", "back")}
        alt=""
        loading="lazy"
        decoding="async"
      />

      <div className="relative mx-auto grid max-w-[1640px] items-center gap-12 px-5 py-12 md:px-10 lg:grid-cols-[52%_1fr] lg:gap-0 lg:px-14 lg:py-16">
        <div className="flex flex-col gap-10">
          <div className="flex flex-col gap-5">
            <Link to="/" className="t-disp self-start text-[min(14vw,108px)] tracking-[-0.045em] lg:text-[min(7vw,110px)]">
              russ.fm
            </Link>
            {summary && (
              <span className="t-mono text-[12px] font-bold uppercase text-[color:var(--cream-dim)] md:text-[13px]">
                {summary.records.toLocaleString()} records · {summary.artists.toLocaleString()} artists
                {summary.since && <> · collecting since {summary.since}</>}
              </span>
            )}
          </div>

          <div className="grid grid-cols-2 gap-y-8 sm:grid-cols-[1fr_1.3fr_1fr_auto]">
            <nav aria-label="Footer" className="contents">
              {COLUMNS.map((column) => (
                <div key={column.title} className="flex flex-col gap-3.5">
                  <span className="t-kicker text-[color:var(--cream-dim)]">{column.title}</span>
                  <ul className="flex flex-col gap-2.5">
                    {column.links.map((item) => (
                      <li key={item.href}>
                        <Link
                          {...(item.href === SHUFFLE_PATH ? shuffleLink(pathname) : { to: item.href })}
                          className="text-[17px] font-bold opacity-90 hover:opacity-100"
                        >
                          {item.label}
                        </Link>
                      </li>
                    ))}
                  </ul>
                </div>
              ))}
            </nav>
            <div className="flex flex-col gap-3.5">
              <span className="t-kicker text-[color:var(--cream-dim)]">Elsewhere</span>
              <ul className="flex flex-col items-start gap-2.5">
                {footer.links.external.items.map((item) => (
                  <li key={item.href}>
                    <PillLink to={item.href} size="sm" className="border-[color:var(--cream-rule)]">
                      {item.label}
                    </PillLink>
                  </li>
                ))}
              </ul>
            </div>
          </div>

          <span className="text-[13px] text-[color:var(--cream-dim)]">
            Data from Discogs, Last.fm, Spotify and Apple Music · © {year}
          </span>
        </div>

        {sleeve && (
          <div className="footer-sleeve pointer-events-none" aria-hidden>
            <HeroRecord
              src={sleeve}
              alt=""
              labelColour={discLabel}
              labelCover={sleeve}
              looks={[look]}
              discOut={56}
              spinning={false}
              eager={false}
              className="spin-lazy"
            />
          </div>
        )}
      </div>
    </footer>
  );
}
