import {
  AbsoluteFill,
  Img,
  interpolate,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";

import type { SceneProps } from "./props.ts";

const FADE_FRAMES = 8;

/**
 * One scene: its image slowly zooming and panning ("Ken Burns" effect) so a
 * still photo feels alive, with a dark gradient that keeps captions readable.
 */
export const SceneView = ({ scene, index }: { scene: SceneProps; index: number }) => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  const progress = frame / Math.max(1, durationInFrames);
  // Alternate the motion so consecutive scenes don't move the same way.
  const zoomIn = index % 2 === 0;
  const scale = zoomIn
    ? interpolate(progress, [0, 1], [1.05, 1.2])
    : interpolate(progress, [0, 1], [1.2, 1.05]);
  const panX = interpolate(progress, [0, 1], index % 3 === 0 ? [-2, 2] : [2, -2]);
  const opacity = interpolate(frame, [0, FADE_FRAMES], [0, 1], {
    extrapolateRight: "clamp",
  });

  return (
    <AbsoluteFill style={{ opacity }}>
      {scene.image ? (
        <Img
          src={staticFile(scene.image)}
          style={{
            width: "100%",
            height: "100%",
            objectFit: "cover",
            transform: `scale(${scale}) translateX(${panX}%)`,
          }}
        />
      ) : (
        <AbsoluteFill
          style={{ background: "radial-gradient(circle at 50% 35%, #2a2a3a, #0b0b0f 70%)" }}
        />
      )}
      <AbsoluteFill
        style={{
          background:
            "linear-gradient(180deg, rgba(0,0,0,0.35) 0%, rgba(0,0,0,0) 30%, rgba(0,0,0,0) 45%, rgba(0,0,0,0.75) 100%)",
        }}
      />
    </AbsoluteFill>
  );
};
