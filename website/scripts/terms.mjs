// The terms Lina's repository and website must not contain: other products,
// their file types, module paths, script headers and media types.
//
// The terms are stored only as SHA-256 hashes of their normalised form, so
// this file does not spell them out. Text is checked by normalising it into
// words, hashing them, and looking the hashes up:
//
// - A word is a run of letters and digits; anything else separates words, so
//   `a::b`, `%a`, `.a`, `a/b` and `a_b` all contain the word `a`.
// - Each word is also split at camelCase boundaries (`fooBar`, `FOOBar`), so
//   a term inside an identifier is found too.
// - Words are lower-cased.
// - Two consecutive words, joined by one space, form a phrase, so a term of
//   two words is found however the words are separated or cased.
//
// To add a term, append the SHA-256 hex digest of its normalised form (one
// lower-case word, or two joined by a space) to TERM_HASHES.

import { createHash } from "node:crypto";

export const TERM_HASHES = new Set([
  "2d3d0b29320e19bfe1e64c247ba44e690fa71bf0a9542d5aa773f413f0879166",
  "26c1578aeb927b9208a0bf5285f298e84ecbaf8cd8099d435a1816a8bdf6ed75",
  "d239a300f337e9e4d44501d2650d4942d2e8da1499c9a75f53769a736d859819",
  "d7fadf9f3c25ac26cec0640417ad6b6e97b79f222395c6f46d64d625fa710601",
  "08e0e9149b7e175bb10e598a470ceaea82c3ba433de8ab9d0405c2f8dbddabaf",
  "2c9a319e3bfb3176f82733b9bc96063075215714d80ec500b17c81ff57903ab3",
  "3ccbd9105a45d8fcd4a0101c6532c599f6f59cfa4d4ce378792f547a869a4bea",
  "b2608d57488c00156d82401ba5114dc1eddbae104173c08bfa061c1a24019423",
  "51fc2f3d52ce42427e7b1bee8dbd90e927466d616bb50a7756be25c90d80261d",
]);

// Words longer than this are data (hashes, Base64), not prose or identifiers.
const MAX_WORD = 48;

const WORD = /[\p{L}\p{N}]+/gu;
// A long run of the Base64 alphabet with digits and both cases is encoded
// data, even where `+` and `/` cut it into short words.
const BLOB = /[A-Za-z0-9+/=]{49,}/g;
const isBlob = (run) => /[0-9]/.test(run) && /[A-Z]/.test(run) && /[a-z]/.test(run);
// camelCase boundaries: `aB` and the `B` of `ABc`.
const CAMEL = /(?<=[\p{Ll}\p{N}])(?=\p{Lu})|(?<=\p{Lu})(?=\p{Lu}\p{Ll})/u;

// Whether a normalised word or phrase is a term, memoised: a repository
// has far fewer distinct words than words.
const seen = new Map();
function isTerm(text) {
  let result = seen.get(text);
  if (result === undefined) {
    result = TERM_HASHES.has(createHash("sha256").update(text).digest("hex"));
    seen.set(text, result);
  }
  return result;
}

/**
 * The normalised words and phrases of `line`, each with its position:
 * `{ text, index, length }`.
 */
export function normalise(line) {
  // Blobs become one over-long word of the same length, so positions stay.
  line = line.replace(BLOB, (run) => (isBlob(run) ? "x".repeat(run.length) : run));
  const words = [];
  const parts = [];
  for (const match of line.matchAll(WORD)) {
    if (match[0].length > MAX_WORD) {
      // A data blob breaks the sequence of words.
      words.push(null);
      parts.push(null);
      continue;
    }
    words.push({ text: match[0].toLowerCase(), index: match.index, length: match[0].length });
    let offset = match.index;
    for (const piece of match[0].split(CAMEL)) {
      parts.push({ text: piece.toLowerCase(), index: offset, length: piece.length });
      offset += piece.length;
    }
  }
  const out = [];
  for (const sequence of [words, parts]) {
    sequence.forEach((token, i) => {
      if (!token) return;
      out.push(token);
      const next = sequence[i + 1];
      if (next) {
        out.push({
          text: `${token.text} ${next.text}`,
          index: token.index,
          length: next.index + next.length - token.index,
        });
      }
    });
  }
  return out;
}

/** The first forbidden word or phrase in `line`, as `{ index, length }`, or null. */
export function firstMatch(line) {
  for (const token of normalise(line)) {
    if (isTerm(token.text)) return { index: token.index, length: token.length };
  }
  return null;
}

/** Whether any line of `text` contains a forbidden term. */
export const forbidden = (text) => text.split("\n").some((line) => firstMatch(line) !== null);

// Only mask the generated hash of assets present in this Astro build.
// Keep path and text positions intact for diagnostics.
export function maskAssetHashes(line, assets) {
  return line.replace(/_astro\/([\w.-]+)\.([\w-]{8})\.(js|css)\b/g, (path, name, hash, ext) =>
    assets.has(path) ? `_astro/${name}.${"x".repeat(hash.length)}.${ext}` : path,
  );
}
