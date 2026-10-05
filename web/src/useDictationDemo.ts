import { useCallback, useEffect, useRef, useState } from 'react';

const TYPING_INTERVAL_MS = 26;

export type DictationStatus = 'listening' | 'transcribing' | 'ready';

/**
 * Fake push-to-talk loop for the landing demo: hold to "record", release to
 * type a sample sentence. F9 (keydown/keyup) mirrors the on-screen button.
 */
export function useDictationDemo(samples: readonly string[]) {
  const [recording, setRecording] = useState(false);
  const [typing, setTyping] = useState(false);
  const [text, setText] = useState(samples[0]);

  // Refs hold the source of truth so start/stop stay idempotent even when
  // key repeat or pointer-leave fire several times for one gesture.
  const recordingRef = useRef(false);
  const nextSampleRef = useRef(1);
  const timerRef = useRef<number | undefined>(undefined);

  const start = useCallback(() => {
    if (recordingRef.current) return;
    recordingRef.current = true;
    window.clearInterval(timerRef.current);
    setRecording(true);
    setTyping(false);
    setText('');
  }, []);

  const stop = useCallback(() => {
    if (!recordingRef.current) return;
    recordingRef.current = false;
    setRecording(false);

    const target = samples[nextSampleRef.current % samples.length];
    nextSampleRef.current += 1;

    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setText(target);
      return;
    }

    setTyping(true);
    let i = 0;
    timerRef.current = window.setInterval(() => {
      i += 1;
      setText(target.slice(0, i));
      if (i >= target.length) {
        window.clearInterval(timerRef.current);
        setTyping(false);
      }
    }, TYPING_INTERVAL_MS);
  }, [samples]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.code !== 'F9') return;
      e.preventDefault();
      start();
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code !== 'F9') return;
      e.preventDefault();
      stop();
    };
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', onKeyUp);
      window.clearInterval(timerRef.current);
    };
  }, [start, stop]);

  const status: DictationStatus = recording ? 'listening' : typing ? 'transcribing' : 'ready';

  return { status, text, start, stop };
}
