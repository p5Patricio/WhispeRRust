import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import logoUrl from "../assets/logo.svg";
import type {
  OverlayStateEventPayload,
  OverlayStateName,
  WhispeRRustConfig,
} from "../types/engine";
import "./overlay.css";

interface VisualSpec {
  fg: string;
  dotClass: string;
  pillClass: string;
  showLogo: boolean;
  dimLogo?: boolean;
}

const VISUAL_SPECS: Record<Exclude<OverlayStateName, "hidden">, VisualSpec> = {
  listening: {
    fg: "#E6EDFB",
    dotClass: "overlay-dot overlay-dot--active overlay-dot--pulse",
    pillClass: "overlay-pill overlay-pill--active",
    showLogo: true,
  },
  recording: {
    fg: "#E6EDFB",
    dotClass: "overlay-dot overlay-dot--active overlay-dot--pulse",
    pillClass: "overlay-pill overlay-pill--active",
    showLogo: true,
  },
  transcribing: {
    fg: "#E6EDFB",
    dotClass: "overlay-dot overlay-dot--transcribing",
    pillClass: "overlay-pill",
    showLogo: true,
  },
  preparing: {
    fg: "#8A96B0",
    dotClass: "overlay-dot overlay-dot--muted overlay-dot--pulse",
    pillClass: "overlay-pill",
    showLogo: true,
    dimLogo: true,
  },
  cancelled: {
    fg: "#8A96B0",
    dotClass: "overlay-dot overlay-dot--muted",
    pillClass: "overlay-pill",
    showLogo: true,
    dimLogo: true,
  },
  error: {
    fg: "#E6EDFB",
    dotClass: "overlay-dot overlay-dot--error",
    pillClass: "overlay-pill overlay-pill--error",
    showLogo: false,
  },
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
        className={visual.pillClass}
        style={{
          opacity,
          fontSize: `${fontSize}pt`,
          color: visual.fg,
        }}
      >
        {visual.showLogo ? (
          <img
            src={logoUrl}
            alt=""
            aria-hidden="true"
            className={
              visual.dimLogo ? "overlay-logo overlay-logo--dim" : "overlay-logo"
            }
          />
        ) : null}
        <span aria-hidden="true" className={visual.dotClass} />
        <span className="overlay-label">{payload.text}</span>
      </div>
    </div>
  );
}

createRoot(document.getElementById("overlay-root")!).render(
  <StrictMode>
    <OverlayApp />
  </StrictMode>,
);
