import { AbsoluteFill, interpolate, useCurrentFrame, useVideoConfig } from "remotion";

import { activeWordIndex, groupIntoPages } from "./captions.ts";
import type { Word } from "./props.ts";

const PAGING = { maxWords: 3, maxGap: 0.5 };
const HIGHLIGHT = "#ffd400";

/** Big word-by-word captions: the word being spoken is highlighted and pops. */
export const Captions = ({ words }: { words: Word[] }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const time = frame / fps;

  const pages = groupIntoPages(words, PAGING);
  // Keep a page on screen until the next one starts, so captions don't flicker.
  const page = pages.findLast((p) => p.start <= time);
  if (!page) {
    return null;
  }
  const active = activeWordIndex(page.words, time);

  return (
    <AbsoluteFill
      style={{ justifyContent: "flex-end", alignItems: "center", paddingBottom: 520 }}
    >
      <div
        style={{
          display: "flex",
          flexWrap: "wrap",
          justifyContent: "center",
          gap: "0 28px",
          maxWidth: 940,
          fontFamily: "'Arial Black', 'Helvetica Neue', Arial, sans-serif",
          fontWeight: 900,
          fontSize: 104,
          lineHeight: 1.1,
          textTransform: "uppercase",
          textAlign: "center",
        }}
      >
        {page.words.map((word, i) => {
          const isActive = i === active;
          const sinceStart = time - word.start;
          const pop = isActive
            ? interpolate(sinceStart, [0, 0.08, 0.16], [0.9, 1.12, 1], {
                extrapolateLeft: "clamp",
                extrapolateRight: "clamp",
              })
            : 1;
          return (
            <span
              key={`${word.start}-${i}`}
              style={{
                color: isActive ? HIGHLIGHT : "white",
                transform: `scale(${pop})`,
                display: "inline-block",
                WebkitTextStroke: "10px black",
                paintOrder: "stroke fill",
                textShadow: "0 8px 24px rgba(0,0,0,0.6)",
              }}
            >
              {word.text}
            </span>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};
