import type { TranscriptEntry } from "../types/engine";

interface TranscriptCardProps {
  transcript: TranscriptEntry | null;
}

export function TranscriptCard({ transcript }: TranscriptCardProps) {
  return (
    <section className="flex flex-1 min-h-[84px] flex-col rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
      <div className="mb-2.5 flex items-center justify-between border-b border-white/[0.06] pb-2">
        <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
          Last Transcript
        </h2>
        {transcript ? (
          <div className="flex items-center gap-2 font-mono text-[11px] text-zinc-500">
            {typeof transcript.inferenceMs === "number" ? (
              <span className="rounded bg-white/[0.04] px-1.5 py-0.5 text-zinc-400">
                {transcript.inferenceMs} ms
              </span>
            ) : null}
            <span>{transcript.receivedAt}</span>
          </div>
        ) : null}
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto pr-1 select-text">
        {transcript ? (
          <p className="whitespace-pre-wrap text-sm leading-relaxed text-zinc-100">
            {transcript.text}
          </p>
        ) : (
          <div className="flex h-full items-center justify-center text-center">
            <p className="text-xs text-zinc-500">
              No transcript yet. Dictated text will appear here.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
