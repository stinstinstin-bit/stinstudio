/** A stem's name with its part first: "Song – Drums #2" reads "Drums #2" (the song is the same on every one, and names are
 *  cut at their end). Anything else stays; the full name is on hover. */
export const partName = (name: string): string => { const i = name.lastIndexOf(' – '); return i > 0 && i + 3 < name.length ? name.slice(i + 3) : name; };
