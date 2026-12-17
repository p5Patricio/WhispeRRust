import { useEffect, useRef, useState } from "react";
import type { TranscriptEntry } from "../types/engine";
import { countWords, formatRelativeTime } from "../utils/formatters";

interface TranscriptCardProps {
  transcript: TranscriptEntry | null;
  onOpenHistory: () => void;
}

export function TranscriptCard({ transcript, onOpenHistory }: TranscriptCardProps) {
  const [copied, setCopied] = useState<boolean>(false);
  const [, setTick] = useState<number>(0);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    const id = setInterval(() => {
      setTick((t) => t + 1);
    }, 30_000);
    return () => {
      clearInterval(id);
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const handleCopy = async () => {
    if (!transcript?.text) return;
    try {
      await navigator.clipboard.writeText(transcript.text);
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
      setCopied(true);
      copyTimerRef.current = setTimeout(() => {
        copyTimerRef.current = null;
        setCopied(false);
      }, 1500);
    } catch {
      // Clipboard write may be unavailable outside secure context.
    }
  };

  const wordCount = transcript ? countWords(transcript.text) : 0;
  const wordLabel = wordCount === 1 ? "word" : "words";
  const relative = transcript ? formatRelativeTime(transcript.receivedAtMs) : null;

  return (
    <section
      aria-label="Last dictation"
      className="mx-7 mb-6 grid grid-cols-[1fr_auto] items-start gap-x-4 gap-y-1 rounded-xl border border-rim px-4 py-3.5"
    >
      <div className="col-start-1 text-[12.5px] text-mist">
        {transcript
          ? `Last dictation, ${relative} · ${wordCount} ${wordLabel}`
          : "Last dictation"}
      </div>

      {transcript ? (
        <p className="col-start-1 line-clamp-2 max-w-[75ch] break-words text-ink select-text">
          {transcript.text}
        </p>
      ) : (
        <p className="col-start-1 max-w-[75ch] text-mist">
          Your latest dictation will appear here.
        </p>
      )}

      <div className="col-start-2 row-span-2 row-start-1 flex items-center gap-2 self-center">
        {transcript ? (
          <button
            type="button"
            onClick={() => void handleCopy()}
            className="wk-btn-ghost"
          >
            {copied ? "Copied" : "Copy"}
          </button>
        ) : null}
        <button
          type="button"
          onClick={onOpenHistory}
          className="wk-btn-ghost"
        >
          Open history
        </button>
      </div>
    </section>
  );
}
