import { Composition } from "remotion";

import type { ShortProps } from "./props.ts";
import { Short } from "./Short.tsx";

export const FPS = 30;

/** Shown in `pnpm studio` when no props file is given. */
const preview: ShortProps = {
  audio: "audio.mp3",
  durationSeconds: 4,
  scenes: [
    { kind: "TitleCard", start: 0, end: 2, image: null },
    { kind: "Photo", start: 2, end: 4, image: null },
  ],
  words: [
    { text: "Maio", start: 0.1, end: 0.4 },
    { text: "de", start: 0.5, end: 0.6 },
    { text: "2005", start: 0.6, end: 1.2 },
    { text: "Batalha", start: 2.1, end: 2.6 },
    { text: "dos", start: 2.6, end: 2.8 },
    { text: "Aflitos", start: 2.8, end: 3.4 },
  ],
};

export const Root = () => (
  <Composition
    id="Short"
    component={Short}
    width={1080}
    height={1920}
    fps={FPS}
    durationInFrames={preview.durationSeconds * FPS}
    defaultProps={preview}
    // The real length comes from the narration, so it is set per render.
    calculateMetadata={({ props }) => ({
      durationInFrames: Math.max(1, Math.ceil(props.durationSeconds * FPS)),
    })}
  />
);
