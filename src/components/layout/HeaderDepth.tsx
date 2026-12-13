import { useState, type CSSProperties } from 'react';
import available from '@/config/header-depth.json';
import { getHeaderDepthUrl, type HeaderFamily } from '@/lib/image-utils';

interface DepthProps {
  family: HeaderFamily;
  room: string;
  /** Omit when the parent already has the photo's exact dimensions. */
  bounds?: { left: number; top: number; width: number; height: number };
}

/**
 * The foreground matte leaves the original keyed photo, its links and
 * playback surfaces untouched. Until the two planes load, that photo fills
 * the entire frame. CSS masks also hide the planes if the mask fails.
 */
export function HeaderDepth({ family, room, bounds }: DepthProps) {
  const [back, setBack] = useState(false);
  const [middle, setMiddle] = useState(false);
  const rooms: string[] = available[family];
  if (!rooms.includes(room)) return null;
  const mask = `url(${getHeaderDepthUrl(family, room, 'mask')})`;
  // Keep the fair's light string in the gap above the crates on wide displays.
  const offset = room === 'browse' && bounds ? Math.max(0, Math.min(-bounds.top, 90 - bounds.top - bounds.height * 0.16)) : 0;
  const style: CSSProperties & { '--depth-offset': string } = {
    ...(bounds ?? { inset: 0 }),
    WebkitMaskImage: mask,
    maskImage: mask,
    '--depth-offset': `${offset}px`,
  };
  return (
    <div
      aria-hidden
      className="header-depth"
      data-ready={back && middle}
      style={style}
    >
      <img alt="" src={getHeaderDepthUrl(family, room, 'back')} decoding="async" fetchPriority="low" onLoad={() => setBack(true)} />
      <img alt="" src={getHeaderDepthUrl(family, room, 'middle')} decoding="async" fetchPriority="low" onLoad={() => setMiddle(true)} />
    </div>
  );
}
