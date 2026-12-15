import { AbsoluteFill, Html5Audio, Sequence, staticFile, useVideoConfig } from "remotion";

import { Captions } from "./Captions.tsx";
import type { ShortProps } from "./props.ts";
import { SceneView } from "./SceneView.tsx";

export const Short = ({ audio, scenes, words }: ShortProps) => {
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b0b0f" }}>
      {scenes.map((scene, index) => {
        const from = Math.round(scene.start * fps);
        const duration = Math.max(1, Math.round((scene.end - scene.start) * fps));
        return (
          <Sequence key={index} from={from} durationInFrames={duration}>
            <SceneView scene={scene} index={index} />
          </Sequence>
        );
      })}
      <Captions words={words} />
      <Html5Audio src={staticFile(audio)} />
    </AbsoluteFill>
  );
};
