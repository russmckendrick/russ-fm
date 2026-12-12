import { useState } from 'react';

export function BiographyText({ text }: { text: string }) {
  const paragraphs = text.split('\n').map(p => p.trim()).filter(Boolean);
  return (
    <div className="biography-copy">
      {paragraphs.map((p, i) => <p key={i}>{p}</p>)}
    </div>
  );
}

export function ArtistBiography({ name, text, photo }: { name: string; text: string; photo?: string }) {
  const [failed, setFailed] = useState(false);
  return (
    <section className="shelf-biography">
      <div className="biography-heading">
        {photo && !failed && (
          <img src={photo} alt="" loading="lazy"
            onError={() => setFailed(true)} />
        )}
        <div>
          <p className="t-kicker mb-2 text-[color:var(--cream-dim)]">Biography</p>
          <h2 className="t-disp">{name}</h2>
        </div>
      </div>
      <BiographyText text={text} />
    </section>
  );
}
