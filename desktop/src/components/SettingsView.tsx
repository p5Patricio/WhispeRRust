import { useState } from "react";
import type { SettingsTab, UseSettingsResult } from "../hooks/useSettings";
import { AudioSection } from "./settings/AudioSection";
import { HotkeysSection } from "./settings/HotkeysSection";
import { ModelSection } from "./settings/ModelSection";
import { OverlaySection } from "./settings/OverlaySection";
import { SystemSection } from "./settings/SystemSection";

const SECTION_META: Record<
  SettingsTab,
  { title: string; description: string }
> = {
  model: {
    title: "Model",
    description: "Speech model, compute device, language, and prompt",
  },
  audio: {
    title: "Audio",
    description: "Microphone input and notification sounds",
  },
  hotkeys: {
    title: "Hotkeys",
    description: "Global keyboard shortcuts for dictation and Game Mode",
  },
  overlay: {
    title: "Overlay",
    description: "Floating status pill position, opacity, and text size",
  },
  system: {
    title: "System",
    description: "Startup behavior, version, and configuration file",
  },
};

export type PendingNavigationTarget = "dictate" | "history" | "welcome";

export interface SettingsViewProps {
  section: SettingsTab;
  settings: UseSettingsResult;
  pendingNavigation: PendingNavigationTarget | null;
  onSaveAndNavigate: () => Promise<void>;
  onDiscardAndNavigate: () => void;
  onShowWelcomeTour: () => void;
}

export function SettingsView({
  section,
  settings,
  pendingNavigation,
  onSaveAndNavigate,
  onDiscardAndNavigate,
  onShowWelcomeTour,
}: SettingsViewProps) {
  const [resetSignal, setResetSignal] = useState(0);

  const {
    draft,
    toggleText,
    autostart,
    modelsOverview,
    audioDevices,
    systemInfo,
    hotkeyErrors,
    isLoading,
    isSaving,
    loadError,
    saveError,
    saveOutcome,
    didSave,
    isDirty,
    updateDraft,
    setToggleText,
    setAutostart,
    save,
    resetDraft,
    reload,
    openConfigFolder,
    restartApp,
  } = settings;

  const meta = SECTION_META[section];

  const handleReset = () => {
    setResetSignal((prev) => prev + 1);
    resetDraft();
  };

  const showUnsavedPrompt = pendingNavigation !== null && isDirty;
  const showSaveBar = isDirty && !showUnsavedPrompt;
  const showFooter =
    Boolean(saveError) || didSave || showSaveBar || showUnsavedPrompt;

  return (
    <div
      className={`grid h-full min-h-0 ${
        showFooter ? "grid-rows-[auto_1fr_auto]" : "grid-rows-[auto_1fr]"
      }`}
    >
      <header className="flex items-center justify-between gap-4 border-b border-rim px-7 py-[18px]">
        <div className="flex items-baseline gap-3">
          <h1 className="font-display text-[17px] font-semibold tracking-[-0.01em] text-ink">
            {meta.title}
          </h1>
          <span className="text-[13px] text-mist">{meta.description}</span>
        </div>
      </header>

      <section
        aria-label={meta.title}
        className="min-h-0 overflow-y-auto px-7 py-6"
      >
        {isLoading ? (
          <div className="flex h-full items-center justify-center rounded-xl border border-rim bg-deck/45 p-6">
            <p className="text-sm text-mist">Loading settings…</p>
          </div>
        ) : loadError ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 rounded-xl border border-bad/40 bg-bad/10 p-6 text-center">
            <p className="text-sm text-ink">{loadError}</p>
            <button
              type="button"
              onClick={() => void reload()}
              className="wk-btn-ghost"
            >
              Retry
            </button>
          </div>
        ) : draft ? (
          <div className="flex w-full max-w-[680px] flex-col gap-4 pb-2">
            {section === "model" ? (
              <ModelSection
                draft={draft}
                modelsOverview={modelsOverview}
                updateDraft={updateDraft}
              />
            ) : section === "audio" ? (
              <AudioSection
                draft={draft}
                audioDevices={audioDevices}
                updateDraft={updateDraft}
              />
            ) : section === "hotkeys" ? (
              <HotkeysSection
                draft={draft}
                toggleText={toggleText}
                hotkeyErrors={hotkeyErrors}
                updateDraft={updateDraft}
                setToggleText={setToggleText}
                resetSignal={resetSignal}
              />
            ) : section === "overlay" ? (
              <OverlaySection draft={draft} updateDraft={updateDraft} />
            ) : (
              <SystemSection
                draft={draft}
                autostart={autostart}
                systemInfo={systemInfo}
                updateDraft={updateDraft}
                setAutostart={setAutostart}
                openConfigFolder={openConfigFolder}
                onShowWelcomeTour={onShowWelcomeTour}
              />
            )}
          </div>
        ) : null}
      </section>

      {showFooter ? (
        <footer className="flex flex-col gap-2.5 border-t border-rim bg-night px-7 py-3.5">
          {saveError ? (
            <div
              role="alert"
              className="rounded-xl border border-bad/40 bg-bad/10 px-4 py-2 text-[13px] text-ink"
            >
              {saveError}
            </div>
          ) : null}

          {didSave ? (
            <div
              role="status"
              className={`flex flex-col gap-1.5 rounded-xl border px-4 py-2.5 text-[13px] text-ink ${
                saveOutcome && saveOutcome.restart_required.length > 0
                  ? "border-warn/40 bg-warn/10"
                  : "border-ok/40 bg-ok/10"
              }`}
            >
              {saveOutcome && saveOutcome.restart_required.length > 0 ? (
                <div className="flex items-center justify-between gap-3">
                  <p className="leading-snug">
                    Restart required for:{" "}
                    <span className="font-semibold">
                      {saveOutcome.restart_required.join(", ")}
                    </span>
                    .
                  </p>
                  <button
                    type="button"
                    onClick={() => void restartApp()}
                    className="wk-btn-primary shrink-0"
                  >
                    Restart now
                  </button>
                </div>
              ) : (
                <p>Settings saved.</p>
              )}
              {saveOutcome && saveOutcome.next_load_changes.length > 0 ? (
                <p className="text-[12.5px] text-mist">
                  {saveOutcome.next_load_changes.join(", ")} changes apply on the
                  next model load.
                </p>
              ) : null}
            </div>
          ) : null}

          {showUnsavedPrompt ? (
            <div
              role="region"
              aria-label="Unsaved changes"
              className="flex items-center justify-between gap-4 rounded-xl border border-warn/40 bg-warn/10 px-4 py-2.5"
            >
              <span role="alert" className="text-sm font-medium text-ink">
                You have unsaved changes
              </span>
              <div className="flex shrink-0 items-center gap-2.5">
                <button
                  type="button"
                  disabled={isSaving}
                  onClick={onDiscardAndNavigate}
                  className="wk-btn-ghost"
                >
                  Discard
                </button>
                <button
                  type="button"
                  disabled={!draft || isLoading || isSaving}
                  onClick={() => void onSaveAndNavigate()}
                  className="wk-btn-primary"
                >
                  {isSaving ? "Saving…" : "Save changes"}
                </button>
              </div>
            </div>
          ) : showSaveBar ? (
            <div className="flex items-center justify-end gap-2.5">
              <button
                type="button"
                disabled={!draft || isLoading || isSaving}
                onClick={handleReset}
                className="wk-btn-ghost"
              >
                Reset
              </button>
              <button
                type="button"
                disabled={!draft || isLoading || isSaving}
                onClick={() => void save()}
                className="wk-btn-primary"
              >
                {isSaving ? "Saving…" : "Save changes"}
              </button>
            </div>
          ) : null}
        </footer>
      ) : null}
    </div>
  );
}
