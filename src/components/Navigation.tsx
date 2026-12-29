import { useState, useCallback, useEffect, useMemo, useRef, type CSSProperties } from "react";
import { Link, useLocation } from "react-router-dom";
import { Search, Menu, X, ChevronDown, Shuffle, Orbit, Waypoints, ChartColumn, CalendarDays } from "lucide-react";
import { useMediaQuery } from "@/hooks/useMediaQuery";
import { cn } from "@/lib/utils";
import { SearchOverlay } from "./SearchOverlay";
import { MobileSearchModal } from "./MobileSearchModal";
import { UserProfileMenu } from "./UserProfileMenu";
import { useFloodValue } from "./player/flood-context";
import { SpinningMark } from "./player/SpinningMark";
import { BrowseMenuCards } from "./browse/BrowseMenu";
import { CREAM, GROUND, INK } from "@/lib/sleeveColour";
import { excludeBoxsetMembers } from "@/lib/boxsets";
import { vinylLook } from "@/lib/vinylLook";
import { FACETS } from "@/lib/browseFacets";
import { groupByFacet } from "@/components/browse/facetSleeves";
import { useCollection } from "@/lib/collection";
import { shuffleLink, SHUFFLE_PATH, SHUFFLE_PATHS } from "@/lib/shuffleLink";
import { TvMark } from "@/components/tv/TvMark";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";

type NavItem = {
  path: string;
  label: string;
  activePrefix?: string | string[];
  /** Key into the mobile menu's counts. */
  count?: "records" | "artists" | "genres" | "labels" | "decades" | "countries" | "coloured";
};

const PRIMARY: NavItem[] = [
  { path: "/albums/1", label: "Albums", activePrefix: ["/albums", "/album/"], count: "records" },
  { path: "/artists/1", label: "Artists", activePrefix: ["/artists", "/artist/"], count: "artists" },
  { path: "/tv", label: "TV", activePrefix: "/tv" },
];

const BROWSE: NavItem[] = [
  { path: "/browse", label: "Overview", activePrefix: "/browse" },
  { path: "/genres", label: "Genres", activePrefix: ["/genres", "/genre/"], count: "genres" },
  { path: "/labels", label: "Labels", activePrefix: ["/labels", "/label/"], count: "labels" },
  { path: "/decades", label: "Decades", activePrefix: ["/decades", "/decade/"], count: "decades" },
  { path: "/countries", label: "Countries", activePrefix: ["/countries", "/country/"], count: "countries" },
  { path: "/coloured-vinyl", label: "Coloured vinyl", activePrefix: "/coloured-vinyl", count: "coloured" },
];

const EXPLORE = [
  { path: "/explore", label: "The Galaxy", icon: Orbit },
  { path: "/explore/thread", label: "The Thread", icon: Waypoints },
  { path: "/stats", label: "Stats", activePrefix: "/stats", icon: ChartColumn },
  { path: "/wrapped", label: "Wrapped", activePrefix: "/wrapped", icon: CalendarDays },
];

const MOBILE_GROUPS: { label: string; items: NavItem[] }[] = [
  {
    label: "Collection",
    items: [
      { path: "/", label: "Home" },
      ...PRIMARY,
      { path: SHUFFLE_PATH, label: "Shuffle", activePrefix: SHUFFLE_PATHS },
    ],
  },
  { label: "Browse", items: BROWSE },
  { label: "Explore", items: EXPLORE },
];

/** Scroll distance after which the header leaves the hero flood for the dark base. */
const SOLID_AFTER = 120;

export function Navigation() {
  const location = useLocation();
  const { flood, ink, cover, vinyl, ground, room } = useFloodValue();
  const markLook = useMemo(() => vinylLook(vinyl), [vinyl]);
  const [menuOpen, setMenuOpen] = useState(false);
  const [searchOverlayOpen, setSearchOverlayOpen] = useState(false);
  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);
  // The modal registers a history entry while open. Keep its close handler
  // stable when the home carousel changes the header colour.
  const closeMobileSearch = useCallback(() => setMobileSearchOpen(false), []);
  const isCompact = !useMediaQuery("(min-width: 1024px)");
  const searchIsIcon = !useMediaQuery("(min-width: 1280px)");
  const [openMenu, setOpenMenu] = useState<"Browse" | "Explore" | null>(null);
  const [searchTerm, setSearchTerm] = useState("");
  const [scrolled, setScrolled] = useState(false);
  const searchInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (isCompact) setOpenMenu(null);
    else setMenuOpen(false);
    if (searchIsIcon) setSearchOverlayOpen(false);
    else setMobileSearchOpen(false);
  }, [isCompact, searchIsIcon]);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > SOLID_AFTER);
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, []);

  // Keyed on every navigation, not just path changes, so a Shuffle link that
  // stays on the Shuffle page still closes the menus.
  useEffect(() => {
    setMenuOpen(false);
    setOpenMenu(null);
  }, [location.key]);

  useEffect(() => {
    document.body.style.overflow = menuOpen ? "hidden" : "";
    return () => {
      document.body.style.overflow = "";
    };
  }, [menuOpen]);

  // `/` focuses search. Ignored while typing or with a modifier held.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) {
        setMenuOpen(false);
        setMobileSearchOpen(false);
      }
      if (e.key !== "/" || e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (target && /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName)) return;
      if (target?.isContentEditable) return;
      e.preventDefault();
      setMenuOpen(false);
      setOpenMenu(null);
      if (searchIsIcon) setMobileSearchOpen(true);
      else searchInputRef.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [searchIsIcon]);

  const path = location.pathname.replace(/\/+$/, "") || "/";
  const isActive = (item: NavItem) => {
    if (item.path === "/explore") return path === "/explore" || (path.startsWith("/explore/") && path !== "/explore/thread");
    if (item.activePrefix) {
      const prefixes = Array.isArray(item.activePrefix) ? item.activePrefix : [item.activePrefix];
      return prefixes.some((p) => location.pathname.startsWith(p));
    }
    return path === item.path || (item.path === "/" && path === "/home");
  };

  // The TV pages (not the guide) and pages that open on a listening room (album,
  // home) run their room photo up under the header, so at the top it is
  // see-through with cream text instead of the flood.
  const onTv = location.pathname === "/tv" || location.pathname.startsWith("/tv/");
  const overRoom = ((onTv && location.pathname !== "/tv/guide") || !!room) && !scrolled && !menuOpen;
  // An artist page runs its portrait up under the header too, but keeps the flood's ink.
  const overPortrait = !overRoom && /^\/artist\/[^/]+\/*$/.test(location.pathname) && !scrolled && !menuOpen;
  const solid = scrolled || menuOpen;
  // Over the portrait the header is see-through, so the photo runs up under it
  // untouched (a scrim of the flood tinted a box across the top of the photo).
  // The logo and links keep the flood's ink, haloed in the flood colour so
  // they read over the photo without a band behind them (.nav-halo: only
  // those, so the search results that open under the header stay crisp); the
  // outlined controls (search, Shuffle, Last.fm, menu) get their own pill of
  // the flood (.nav-over-photo).
  const bg = overPortrait || overRoom ? "transparent" : menuOpen ? flood : scrolled ? "var(--ground)" : flood;
  // A soft shadow and a fading top shade keep links legible over pale walls.
  const halo = overPortrait
    ? `0 0 2px ${flood}, 0 0 10px ${flood}, 0 0 22px color-mix(in oklab, ${flood} 70%, transparent)`
    : overRoom
      ? "0 1px 2px rgba(11,9,7,.7), 0 0 12px rgba(11,9,7,.6), 0 0 28px rgba(11,9,7,.45)"
      : undefined;
  // The browser's own toolbar follows the header: the flood, or the page's dark once scrolled.
  const tint = overRoom ? ground ?? GROUND : menuOpen || !scrolled ? flood : ground ?? GROUND;
  // Desktop Safari 26+ ignores theme-color and tints its toolbar from the <body> background,
  // which it watches live. The page itself is painted by the app root, so the body's colour only
  // shows when overscrolling; giving it the header's colour makes the toolbar follow the header.
  // theme-color still covers older Safari, iOS and Chrome on Android.
  useEffect(() => {
    document.body.style.backgroundColor = tint;
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", tint);
  }, [tint]);
  useEffect(() => () => void document.body.style.removeProperty("background-color"), []);
  const fg = overRoom ? CREAM : menuOpen ? ink : scrolled ? CREAM : ink;
  const activeFacet = BROWSE.find(isActive);
  const hasFlood = flood !== GROUND;
  // The logo's label is the page colour; on plain pages it is cream.
  const markLabel = hasFlood ? flood : CREAM;
  // The current page's pill: ink on the flood, then the flood itself once the
  // header has scrolled onto the dark ground, so the colour follows you down.
  // It is solid, so it drops the halo the links get over a photo.
  const activePill = overRoom
    ? { background: CREAM, color: INK, textShadow: "none" }
    : scrolled && !menuOpen
      ? { background: hasFlood ? flood : CREAM, color: hasFlood ? ink : INK }
      : { background: fg, color: hasFlood ? flood : "var(--ground)", textShadow: "none" };

  return (
    <>
      <header
        className={cn(
          "site-header sticky top-0 z-50 w-full transition-[background-color,color,box-shadow] duration-700",
          solid && !menuOpen && "shadow-[0_1px_0_rgba(251,247,239,.08)]",
          overPortrait && "nav-over-photo",
          overRoom && "nav-over-room",
        )}
        style={{ background: bg, color: fg, "--nav-flood": flood, "--nav-halo": halo } as CSSProperties}
      >
        <div className="mx-auto flex h-16 w-full max-w-[1640px] items-center gap-4 px-5 md:px-10 lg:px-14 xl:gap-7">
          <Link to="/" className="nav-halo flex shrink-0 items-center gap-2.5" aria-label="russ.fm — home">
            {onTv ? (
              <TvMark size={isCompact ? 36 : 40} cover={cover} screen={hasFlood ? flood : INK} />
            ) : (
              <SpinningMark size={isCompact ? 36 : 40} label={markLabel} cover={cover} look={markLook} />
            )}
            <span className="t-disp text-[22px] tracking-[-0.04em] md:text-[24px]">russ.fm</span>
          </Link>

          <nav aria-label="Primary" className="nav-halo hidden flex-1 items-center gap-1 lg:flex">
            {PRIMARY.map((item) => (
              <NavLink key={item.path} item={item} active={isActive(item)} activeStyle={activePill} />
            ))}
            {(["Browse", "Explore"] as const).map((label) => {
              const open = openMenu === label;
              const active = label === "Browse" ? !!activeFacet : EXPLORE.some(isActive);
              return (
                <DropdownMenu key={label} open={open} onOpenChange={(next) => setOpenMenu(next ? label : null)}>
                  <DropdownMenuTrigger asChild>
                    <button
                      type="button"
                      className={cn(
                        "inline-flex h-10 items-center gap-1 rounded-full border-2 px-3 text-[15px] font-bold transition-colors",
                        open ? "border-current" : "border-transparent",
                        !open && !active && "opacity-90 hover:opacity-100",
                      )}
                      style={active && !open ? activePill : undefined}
                    >
                      {label}
                      <ChevronDown className={cn("h-4 w-4 transition-transform", open && "rotate-180")} aria-hidden />
                    </button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    align="start"
                    sideOffset={12}
                    collisionPadding={24}
                    className={cn(
                      "max-h-[var(--radix-dropdown-menu-content-available-height)] overflow-y-auto",
                      label === "Browse" ? "w-[min(1200px,calc(100vw-48px))] rounded-[26px] p-3" : "w-56",
                    )}
                  >
                    {label === "Browse" ? (
                      <BrowseMenuCards isActive={(path) => activeFacet?.path === path} />
                    ) : (
                      EXPLORE.map(({ icon: Icon, ...item }) => (
                        <DropdownMenuItem key={item.path} asChild>
                          <Link to={item.path} aria-current={isActive(item) ? "page" : undefined} className="gap-3 aria-[current=page]:bg-[color:var(--ground-3)]">
                            <Icon size={18} aria-hidden />
                            {item.label}
                          </Link>
                        </DropdownMenuItem>
                      ))
                    )}
                  </DropdownMenuContent>
                </DropdownMenu>
              );
            })}
          </nav>

          <div className="ml-auto flex items-center gap-2 md:gap-3">
            <div className="relative hidden xl:block">
              <label className="nav-search flex h-11 w-[248px] items-center gap-2.5 rounded-full border-2 border-current px-4">
                <Search className="h-[18px] w-[18px] shrink-0" aria-hidden />
                <input
                  ref={searchInputRef}
                  type="text"
                  value={searchTerm}
                  placeholder="Search the collection"
                  onFocus={() => setSearchOverlayOpen(true)}
                  onChange={(e) => {
                    setSearchTerm(e.target.value);
                    if (!searchOverlayOpen) setSearchOverlayOpen(true);
                  }}
                  className="min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-current placeholder:opacity-90"
                  aria-label="Search the collection"
                />
                {searchTerm ? (
                  <button
                    type="button"
                    onClick={() => {
                      setSearchTerm("");
                      searchInputRef.current?.focus();
                    }}
                    aria-label="Clear search"
                  >
                    <X className="h-4 w-4" />
                  </button>
                ) : (
                  <kbd className="t-mono rounded border border-current px-1.5 text-[11px] opacity-60">/</kbd>
                )}
              </label>
              <SearchOverlay
                isVisible={searchOverlayOpen}
                onClose={() => {
                  setSearchOverlayOpen(false);
                  setSearchTerm("");
                }}
                searchTerm={searchTerm}
                setSearchTerm={setSearchTerm}
                anchorRef={searchInputRef}
              />
            </div>

            <Link {...shuffleLink(location.pathname)} className="pill pill-sm hidden md:inline-flex" aria-label="Shuffle — a random record">
              <Shuffle className="h-4 w-4" aria-hidden />
              <span>Shuffle</span>
            </Link>

            <button
              type="button"
              aria-label="Search"
              onClick={() => { setMenuOpen(false); setMobileSearchOpen(true); }}
              className="icon-btn border-2 border-current xl:hidden"
            >
              <Search className="h-5 w-5" />
            </button>

            <div className="hidden md:block">
              <UserProfileMenu />
            </div>

            <button
              type="button"
              aria-label={menuOpen ? "Close menu" : "Open menu"}
              aria-expanded={menuOpen}
              aria-controls={menuOpen ? "mobile-menu" : undefined}
              onClick={() => setMenuOpen((v) => !v)}
              className={cn("icon-btn border-2 border-current lg:hidden", menuOpen && "border-transparent")}
              style={menuOpen ? { background: ink, color: flood === GROUND ? "var(--ground-2)" : flood } : undefined}
            >
              {menuOpen ? <X className="h-5 w-5" /> : <Menu className="h-5 w-5" />}
            </button>
          </div>
        </div>
      </header>

      {menuOpen && (
        <MobileMenu
          background={flood === GROUND ? "var(--ground-2)" : flood}
          ink={ink}
          isActive={isActive}
        />
      )}

      <MobileSearchModal isOpen={mobileSearchOpen} onClose={closeMobileSearch} />
    </>
  );
}

type Counts = Record<NonNullable<NavItem["count"]>, number>;

/** Counts beside each menu entry. Built only while the menu is open. */
function useMenuCounts(): Counts | null {
  const { albums: raw } = useCollection();
  return useMemo(() => {
    if (!raw.length) return null;
    const albums = excludeBoxsetMembers(raw);
    return {
      records: albums.length,
      artists: new Set(albums.flatMap((album) =>
        (album.artists ?? []).filter((artist) => artist.uri_artist && artist.name !== "Various").map((artist) => artist.uri_artist),
      )).size,
      genres: groupByFacet(FACETS.genre, albums).size,
      labels: groupByFacet(FACETS.label, albums).size,
      decades: groupByFacet(FACETS.decade, albums).size,
      countries: groupByFacet(FACETS.country, albums).size,
      coloured: albums.filter((a) => a.vinyl_colours?.length).length,
    };
  }, [raw]);
}

function MobileMenu({ background, ink, isActive }: { background: string; ink: string; isActive: (item: NavItem) => boolean }) {
  const counts = useMenuCounts();
  const { pathname } = useLocation();
  return (
    <div className="flood-surface fixed inset-0 z-40 overflow-y-auto overscroll-contain pt-16 lg:hidden" style={{ background, color: ink }}>
      <nav id="mobile-menu" aria-label="Menu" className="mx-auto flex max-w-[680px] flex-col gap-6 px-5 pb-12 pt-4 md:px-10">
        {MOBILE_GROUPS.map(({ label, items }) => (
          <section key={label} aria-label={label}>
            <h2 className="t-mono mb-2 text-xs font-bold uppercase tracking-widest opacity-75">{label}</h2>
            <div className="grid grid-cols-2 gap-x-3 gap-y-1">
              {items.map((item) => {
                const active = isActive(item);
                const count = item.count && counts ? counts[item.count] : null;
                return (
                  <Link
                    key={item.path}
                    {...(item.path === SHUFFLE_PATH ? shuffleLink(pathname) : { to: item.path })}
                    aria-current={active ? "page" : undefined}
                    className="flex min-h-11 items-center justify-between gap-1 rounded-xl px-2.5 text-[15px] font-bold sm:text-lg"
                    style={{ background: active ? ink : "color-mix(in oklab, currentColor 8%, transparent)", color: active ? background : ink }}
                  >
                    {item.label}
                    {count != null && <span className="t-mono hidden text-[11px] opacity-75 min-[380px]:inline">{count.toLocaleString()}</span>}
                  </Link>
                );
              })}
            </div>
          </section>
        ))}
        <div className="md:hidden">
          <UserProfileMenu />
        </div>
      </nav>
    </div>
  );
}

function NavLink({ item, active, activeStyle }: { item: NavItem; active: boolean; activeStyle: { background: string; color: string } }) {
  return (
    <Link
      to={item.path}
      aria-current={active ? "page" : undefined}
      className={cn(
        "inline-flex h-10 items-center rounded-full px-3 text-[15px] font-bold transition-[opacity,background-color,color] duration-300",
        !active && "opacity-90 hover:opacity-100",
      )}
      style={active ? activeStyle : undefined}
    >
      {item.label}
    </Link>
  );
}
