import { useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AudioLevelEventPayload } from "../types/engine";

export const WAVEFORM_BAR_BASE = [
  0.1, 0.2, 0.3, 0.5, 0.9, 0.4, 0.25, 0.3, 0.55, 0.3, 0.6, 1.0, 0.65, 1.2, 1.9,
  1.4, 0.7, 0.9, 0.6, 0.3, 0.55, 0.3, 0.25, 0.6, 1.0, 0.7, 0.35, 0.2, 0.1,
] as const;

const BAR_COUNT = WAVEFORM_BAR_BASE.length;
const CENTER_INDEX = Math.floor(BAR_COUNT / 2);
const ZERO_LEVELS = new Array<number>(BAR_COUNT).fill(0);

export function scaleRms(rms: number): number {
  if (!Number.isFinite(rms) || rms <= 0) {
    return 0;
  }
  return Math.min(1, Math.pow(Math.min(1, rms * 6.5), 0.72));
}

export interface AudioSignal {
  levels: number[];
  level: number;
}

/**
 * Listens once to throttled `audio-level` events while `active`, returning
 * both a scalar normalized level (`0..1`) and 29 symmetrical bar levels.
 * When `reducedMotion` is true, only the scalar level updates.
 */
export function useAudioSignal(active: boolean, reducedMotion: boolean): AudioSignal {
  const [levels, setLevels] = useState<number[]>(ZERO_LEVELS);
  const [level, setLevel] = useState<number>(0);
  const levelsRef = useRef<number[]>(ZERO_LEVELS);
  const levelRef = useRef<number>(0);

  useEffect(() => {
    if (!active) {
      levelsRef.current = ZERO_LEVELS;
      levelRef.current = 0;
      setLevels(ZERO_LEVELS);
      setLevel(0);
      return;
    }

    if (reducedMotion) {
      levelsRef.current = ZERO_LEVELS;
      setLevels(ZERO_LEVELS);
    }

    let cancelled = false;
    let unlisten: UnlistenFn | undefined;
    let lastEventAt = Date.now();

    async function subscribe() {
      try {
        const fn = await listen<AudioLevelEventPayload>("audio-level", (event) => {
          if (cancelled || !event.payload) return;
          lastEventAt = Date.now();
          const energy = scaleRms(event.payload.rms);
          levelRef.current = energy;
          setLevel(energy);

          if (reducedMotion) {
            return;
          }

          const prev = levelsRef.current;
          const next = new Array<number>(BAR_COUNT);
          next[CENTER_INDEX] = energy;
          for (let offset = 1; offset <= CENTER_INDEX; offset++) {
            const leftPrev = prev[CENTER_INDEX - offset + 1] ?? 0;
            const rightPrev = prev[CENTER_INDEX + offset - 1] ?? 0;
            const blended = Math.max(energy * 0.22, leftPrev * 0.88);
            const blendedRight = Math.max(energy * 0.22, rightPrev * 0.88);
            if (CENTER_INDEX - offset >= 0) {
              next[CENTER_INDEX - offset] = blended;
            }
            if (CENTER_INDEX + offset < BAR_COUNT) {
              next[CENTER_INDEX + offset] = blendedRight;
            }
          }
          levelsRef.current = next;
          setLevels(next);
        });
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      } catch {
        // Ignore outside Tauri runtime.
      }
    }

    void subscribe();

    // Smooth decay if no audio-level event arrives for >90ms (silence or pause).
    const decayId = setInterval(() => {
      if (Date.now() - lastEventAt < 90) {
        return;
      }
      if (levelRef.current >= 0.01) {
        const nextLevel = levelRef.current < 0.02 ? 0 : levelRef.current * 0.65;
        levelRef.current = nextLevel;
        setLevel(nextLevel);
      }
      if (reducedMotion) {
        return;
      }
      const prev = levelsRef.current;
      if (prev.every((v) => v < 0.01)) {
        return;
      }
      const decayed = prev.map((v) => (v < 0.02 ? 0 : v * 0.65));
      levelsRef.current = decayed;
      setLevels(decayed);
    }, 60);

    return () => {
      cancelled = true;
      unlisten?.();
      clearInterval(decayId);
      levelsRef.current = ZERO_LEVELS;
      levelRef.current = 0;
    };
  }, [active, reducedMotion]);

  return { levels, level };
}

/**
 * Listens to throttled `audio-level` events while `active && !reducedMotion` and
 * returns 29 normalized bar levels (`0..1`) radiating symmetrically from center.
 */
export function useAudioLevel(active: boolean, reducedMotion: boolean): number[] {
  return useAudioSignal(active && !reducedMotion, false).levels;
}
