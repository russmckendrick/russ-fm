import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter, useLocation, useNavigate } from 'react-router-dom';
import { ArrowUp, Layers } from 'lucide-react';
import App from '@/App';
import { preloadAlbumColors } from '@/hooks/useAlbumColors';
import { useMediaQuery } from '@/hooks/useMediaQuery';
import '@/index.css';
import '@/styles/brand-colors.css';
import './motion.css';

const scenes = {
  '/': 'Home',
  '/album/never-loved-elvis-39404770/': 'Bedroom',
  '/album/the-seeds-of-love-38736864/': 'Basement',
  '/album/schubert-dip-39200505/': 'Loft',
  '/album/the-warner-reprise-years-34349962/': 'Box set',
  '/artist/the-wonder-stuff/': 'Poster wall',
  '/artist/jean-michel-jarre/': 'Neon wall',
  '/browse': 'Browse',
  '/albums': 'Albums',
  '/artists': 'Artists',
  '/stats': 'Stats',
  '/genres': 'Genres',
  '/genre/rock': 'Shop window',
  '/coloured-vinyl': 'Coloured vinyl',
  '/search': 'Search',
  '/tv/guide': 'TV guide',
  '/tv': 'TV room',
  '/shuffle': 'Shuffle',
};

function Preview() {
  const { pathname } = useLocation();
  const current = pathname.startsWith('/tv/') && pathname !== '/tv/guide' ? '/tv' : pathname;
  const navigate = useNavigate();
  const [mode, setMode] = useState('Full');
  const reduced = useMediaQuery('(prefers-reduced-motion: reduce)');
  const active = reduced ? 'Still' : mode;

  return (
    <div data-preview={active}>
      <App />
      <aside className="motion-controls" aria-label="Header preview">
        <Layers size={17} aria-hidden />
        <select aria-label="Preview page" value={scenes[current] ? current : ''}
          onChange={event => navigate(event.target.value)}>
          {!scenes[current] && <option value="" disabled>Pick a header</option>}
          {Object.entries(scenes).map(([path, name]) => <option key={path} value={path}>{name}</option>)}
        </select>
        {reduced ? <span>Reduced motion</span> : (
          <div role="group" aria-label="Effect">
            {['Still', 'Scroll', 'Full'].map(name => (
              <button key={name} type="button" aria-pressed={active === name}
                onClick={() => setMode(name)}>{name}</button>
            ))}
          </div>
        )}
        <button type="button" aria-label="Back to top" title="Back to top"
          onClick={() => window.scrollTo({ top: 0, behavior: reduced ? 'instant' : 'smooth' })}>
          <ArrowUp size={16} aria-hidden />
        </button>
      </aside>
    </div>
  );
}

void preloadAlbumColors();
createRoot(document.getElementById('root')).render(
  <MemoryRouter initialEntries={[location.search === '?home' ? '/' : '/browse']}><Preview /></MemoryRouter>,
);
