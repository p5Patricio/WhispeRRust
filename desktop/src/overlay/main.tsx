import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  OverlayStateEventPayload,
  OverlayStateName,
  WhispeRRustConfig,
} from "../types/engine";
import "./overlay.css";

interface VisualSpec {
  dot: string;
  fg: string;
  pulse: boolean;
}

const VISUAL_SPECS: Record<Exclude<OverlayStateName, "hidden">, VisualSpec> = {
  listening: { dot: "#3B82F6", fg: "#E6EDFB", pulse: true },
  recording: { dot: "#60A5FA", fg: "#E6EDFB", pulse: true },
  transcribing: { dot: "#38BDF8", fg: "#E6EDFB", pulse: false },
  preparing: { dot: "#64748B", fg: "#94A3B8", pulse: true },
  cancelled: { dot: "#64748B", fg: "#94A3B8", pulse: false },
  error: { dot: "#F87171", fg: "#E6EDFB", pulse: false },
};

const VALID_POSITIONS = new Set([
  "bottom-right",
  "bottom-left",
  "top-right",
  "top-left",
]);

function normalizePosition(position: string | undefined): string {
  if (position && VALID_POSITIONS.has(position)) {
    return position;
  }
  return "bottom-right";
}

function OverlayApp() {
  const [payload, setPayload] = useState<OverlayStateEventPayload>({
    state: "hidden",
    text: "",
    elapsed_s: null,
  });
  const [opacity, setOpacity] = useState<number>(0.85);
  const [fontSize, setFontSize] = useState<number>(14);
  const [position, setPosition] = useState<string>("bottom-right");

  useEffect(() => {
    let active = true;
    let unlisten: UnlistenFn | undefined;

    async function init() {
      try {
        unlisten = await listen<OverlayStateEventPayload>(
          "overlay-state",
          (event) => {
            if (active && event.payload) {
              setPayload(event.payload);
            }
          },
        );

        const [cfg, snapshot] = await Promise.all([
          invoke<WhispeRRustConfig>("get_config"),
          invoke<OverlayStateEventPayload>("get_overlay_state"),
        ]);

        if (!active) return;

        if (cfg?.overlay) {
          if (Number.isFinite(cfg.overlay.opacity)) {
            setOpacity(Math.min(1, Math.max(0.1, cfg.overlay.opacity)));
          }
          if (Number.isFinite(cfg.overlay.font_size) && cfg.overlay.font_size > 0) {
            setFontSize(cfg.overlay.font_size);
          }
          setPosition(normalizePosition(cfg.overlay.position));
        }

        if (snapshot) {
          setPayload(snapshot);
        }
      } catch {
        // Ignore IPC failures when previewed outside the Tauri runtime.
      }
    }

    void init();

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  if (payload.state === "hidden") {
    return <div className={`overlay-stage overlay-stage--${position}`} />;
  }

  const visual = VISUAL_SPECS[payload.state];
  if (!visual) {
    return <div className={`overlay-stage overlay-stage--${position}`} />;
  }

  return (
    <div className={`overlay-stage overlay-stage--${position}`}>
      <div
        role="status"
        aria-live="polite"
        className="overlay-pill"
        style={{
          opacity,
          fontSize: `${fontSize}pt`,
          color: visual.fg,
        }}
      >
        <span
          aria-hidden="true"
          className={visual.pulse ? "overlay-dot overlay-dot--pulse" : "overlay-dot"}
          style={{ backgroundColor: visual.dot }}
        />
        <span>{payload.text}</span>
      </div>
    </div>
  );
}

createRoot(document.getElementById("overlay-root")!).render(
  <StrictMode>
    <OverlayApp />
  </StrictMode>,
);
