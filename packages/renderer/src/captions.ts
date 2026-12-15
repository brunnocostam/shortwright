import type { Word } from "./props.ts";

/** A group of words shown on screen together. */
export type CaptionPage = {
  words: Word[];
  start: number;
  end: number;
};

export type PagingOptions = {
  /** Most words on screen at once (Shorts read best with 2–4). */
  maxWords: number;
  /** A silence longer than this (seconds) starts a new page. */
  maxGap: number;
};

export function groupIntoPages(words: Word[], options: PagingOptions): CaptionPage[] {
  const pages: CaptionPage[] = [];
  let current: Word[] = [];
  const flush = () => {
    if (current.length > 0) {
      pages.push({
        words: current,
        start: current[0].start,
        end: current[current.length - 1].end,
      });
      current = [];
    }
  };
  for (const word of words) {
    const previous = current[current.length - 1];
    const pause = previous ? word.start - previous.end : 0;
    if (current.length >= options.maxWords || pause > options.maxGap) {
      flush();
    }
    current.push(word);
  }
  flush();
  return pages;
}

/** Index of the word being spoken at `time`; between words, the last one spoken. */
export function activeWordIndex(words: Word[], time: number): number {
  let active = -1;
  for (let i = 0; i < words.length; i++) {
    if (words[i].start <= time) {
      active = i;
    } else {
      break;
    }
  }
  return active;
}
