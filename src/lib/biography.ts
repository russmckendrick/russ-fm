export function cleanBiography(raw?: string): string | null {
  if (!raw) return null;
  const text = raw.replace(/<[^>]*>/g, '').replaceAll('Â£', '£')
    .split(/Read more on Last\.fm|Full Wikipedia article:/, 1)[0].trim();
  return text || null;
}
