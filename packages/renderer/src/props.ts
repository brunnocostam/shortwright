/**
 * Input props of the `Short` composition. The Rust renderer adapter writes
 * them to a JSON file and passes it with `--props`. Times are in seconds.
 * File names are relative to the render's public dir (`--public-dir`).
 */
export type Word = {
  text: string;
  start: number;
  end: number;
};

export type SceneProps = {
  kind: string;
  start: number;
  end: number;
  /** Image file in the public dir, or null for a text-only scene. */
  image: string | null;
};

export type ShortProps = {
  audio: string;
  durationSeconds: number;
  scenes: SceneProps[];
  words: Word[];
};
