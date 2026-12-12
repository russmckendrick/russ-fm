import { useMemo, type CSSProperties } from 'react';
import { ArrowUpRight } from 'lucide-react';
import { Link } from 'react-router-dom';
import { getAlbumImageFromData } from '@/lib/image-utils';
import type { Album } from '@/types/album';
import { BrowseHeader } from '@/components/browse/BrowseHeader';
import { SleeveRoom, type RoomSleeve } from '@/components/browse/SleeveRoom';
import { byDateAddedDesc, floodForUri, pickSleeves, summariseFacet } from '@/components/browse/facetSleeves';
import { EditorialEmpty, EditorialSkeleton, PageContainer } from '@/components/layout';
import { usePageTitle } from '@/hooks/usePageTitle';
import { useMetaTags } from '@/hooks/useMetaTags';
import { useAlbumColorMap } from '@/hooks/useAlbumColors';
import { appConfig } from '@/config/app.config';
import { excludeBoxsetMembers } from '@/lib/boxsets';
import { FACETS, slugify, type FacetKey } from '@/lib/browseFacets';
import { useCollection } from '@/lib/collection';
import { FloodBand, Sleeve, useRecordsFlood } from '@/components/player';

const SECTIONS: Array<{ key: FacetKey; to: string; title: string; noun: [string, string] }> = [
  { key: 'genre', to: '/genres', title: 'Genres', noun: ['genre', 'genres'] },
  { key: 'label', to: '/labels', title: 'Labels', noun: ['label', 'labels'] },
  { key: 'decade', to: '/decades', title: 'Decades', noun: ['decade', 'decades'] },
  { key: 'country', to: '/countries', title: 'Countries', noun: ['country', 'countries'] },
];

export function BrowseIndexPage() {
  usePageTitle('Browse | Russ.fm');
  useMetaTags({
    title: 'Browse | Russ.fm',
    description: 'Browse the collection by genre, label, decade, country or coloured vinyl.',
    image: `${appConfig.siteUrl}/og-image.png`,
    url: `${appConfig.siteUrl}/browse`,
    type: 'website',
  });

  const { albums: raw, loading, error } = useCollection();
  const colorMap = useAlbumColorMap();
  const albums = useMemo(() => [...excludeBoxsetMembers(raw)].sort(byDateAddedDesc), [raw]);

  const cards = useMemo(() => SECTIONS.map(section => {
    const summary = summariseFacet(section.key, albums, colorMap);
    const links = [...summary.groups]
      .sort(([, a], [, b]) => b.length - a.length)
      .slice(0, 3)
      .map(([name, list]) => ({
        label: name,
        to: `/${FACETS[section.key].singular}/${slugify(name)}`,
        count: list.length,
      }));
    return { ...section, ...summary, links };
  }), [albums, colorMap]);

  // Coloured pressings are not a facet, so their card is built from the records that carry `vinyl_colours`.
  const coloured = useMemo(() => {
    const list = albums.filter(a => a.vinyl_colours?.length);
    const fan = pickSleeves(list, colorMap);
    return { list, fan };
  }, [albums, colorMap]);

  // The header band and page ground take the cards' lead sleeves.
  const flood = useRecordsFlood([...cards.map(card => card.fan[0]?.uri_release), coloured.fan[0]?.uri_release], undefined, true);
  // The header photo: a record-fair stall, one crate per section with its lead sleeve propped in front.
  // The sections' fans often lead with the same record, so each crate takes the first sleeve not already out.
  const out = new Set<string>();
  const stall: Array<RoomSleeve | null> = [...cards, { ...coloured, to: '/coloured-vinyl', title: 'Coloured vinyl' }].map(card => {
    const pick = card.fan.find(a => !out.has(a.uri_release)) ?? card.fan[0];
    if (!pick) return null;
    out.add(pick.uri_release);
    return { uri: pick.uri_release, to: card.to, label: card.title };
  });

  if (loading) {
    return (
      <PageContainer>
        <EditorialSkeleton label="Loading collection…" />
      </PageContainer>
    );
  }

  if (error || albums.length === 0) {
    return (
      <PageContainer>
        <EditorialEmpty title="Nothing to browse" detail={error ?? 'The collection is empty.'} />
      </PageContainer>
    );
  }

  // Deal different records to neighbouring bins where the collection allows.
  const used = new Set<string>();
  function sleeves(list: Album[]) {
    const picked: Album[] = [];
    for (const album of list) {
      if (used.has(album.uri_release)) continue;
      picked.push(album);
      used.add(album.uri_release);
      if (picked.length === 3) break;
    }
    return picked.length ? picked : list.slice(0, 1);
  }
  const bins = cards.filter(card => card.distinct).map(card => ({
    ...card,
    covers: sleeves(card.topAlbums),
    caption: `${card.distinct.toLocaleString('en-GB')} ${card.noun[card.distinct === 1 ? 0 : 1]}`,
  }));
  const colouredCovers = sleeves(coloured.list);
  const vinyl = {
    key: 'coloured', title: 'Coloured vinyl', to: '/coloured-vinyl',
    caption: `${coloured.list.length.toLocaleString('en-GB')} ${coloured.list.length === 1 ? 'record' : 'records'}`,
    covers: colouredCovers,
    links: colouredCovers.map(a => ({
      label: a.vinyl_colours?.join(' / ') || a.release_name,
      to: a.uri_release, count: null, title: `${a.release_name} by ${a.release_artist}`,
    })),
  };

  return (
    <>
      <SleeveRoom room="browse" tint={flood?.top ?? 'transparent'} sleeves={stall} topShade />
      <FloodBand flood={flood} glass>
        <BrowseHeader className="mb-0 md:mb-0" title="Browse" note={`${albums.length.toLocaleString()} records`} />
      </FloodBand>

      <PageContainer>
        <ul className="browse-bins">
          {[...bins, ...(colouredCovers.length ? [vinyl] : [])].map(bin => {
            const tone = floodForUri(bin.covers[0]?.uri_release, colorMap);
            return (
              <li key={bin.key} className="min-w-0" style={{ '--bin': tone.flood, '--bin-ink': tone.ink } as CSSProperties}>
                <Link to={bin.to} className="browse-bin">
                  <div className="browse-covers">
                    {bin.covers.map(a => (
                      <Sleeve key={a.uri_release} src={getAlbumImageFromData(a.uri_release, 'medium')} alt="" className="aspect-square" />
                    ))}
                  </div>
                  <div className="browse-divider">
                    <h2 className="t-cond">{bin.title}</h2>
                    <span className="t-mono mt-1 block text-[11px] uppercase">{bin.caption}</span>
                    <ArrowUpRight size={19} aria-hidden />
                  </div>
                </Link>
                <div className="mt-5">
                  {bin.links.map(link => (
                    <Link key={link.to} to={link.to} className="browse-shortcut" title={'title' in link ? link.title : undefined}>
                      <span className="truncate font-semibold">{link.label}</span>
                      {link.count === null ? (
                        <>
                          <span className="sr-only">{link.title}</span>
                          <ArrowUpRight className="shrink-0" size={16} aria-hidden />
                        </>
                      ) : (
                        <span className="t-mono text-[12px] text-[color:var(--cream-dim)]">{link.count.toLocaleString('en-GB')}</span>
                      )}
                    </Link>
                  ))}
                </div>
              </li>
            );
          })}
        </ul>
      </PageContainer>
    </>
  );
}
