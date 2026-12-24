import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type {
  AudioDeviceOption,
  HotkeyFieldErrors,
  HotkeysConfig,
  ModelsOverview,
  SaveConfigOutcome,
  SystemInfo,
  WhispeRRustConfig,
} from "../types/engine";

export type SettingsTab =
  | "model"
  | "audio"
  | "hotkeys"
  | "overlay"
  | "system";

const EMPTY_HOTKEY_ERRORS: HotkeyFieldErrors = {
  ptt: null,
  toggle: null,
  cancel: null,
  load_model_key: null,
};

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected error";
}

export function formatToggleInput(toggle: string | string[]): string {
  return Array.isArray(toggle) ? toggle.join("+") : toggle;
}

export function resolveToggleValue(
  inputText: string,
  originalToggle: string | string[],
): string | string[] {
  if (
    Array.isArray(originalToggle) &&
    inputText.trim() === originalToggle.join("+")
  ) {
    return originalToggle;
  }
  return inputText.trim();
}

export function hasSettingsChanges(
  savedConfig: WhispeRRustConfig | null,
  draft: WhispeRRustConfig | null,
  toggleText: string,
  savedAutostart: boolean,
  autostart: boolean,
): boolean {
  if (!savedConfig || !draft) {
    return false;
  }

  return (
    autostart !== savedAutostart ||
    draft.app.load_on_start !== savedConfig.app.load_on_start ||
    draft.model.name !== savedConfig.model.name ||
    draft.model.device.toLowerCase() !== savedConfig.model.device.toLowerCase() ||
    draft.transcription.language !== savedConfig.transcription.language ||
    draft.transcription.prompt !== savedConfig.transcription.prompt ||
    draft.audio.device !== savedConfig.audio.device ||
    draft.audio.notification_sounds !== savedConfig.audio.notification_sounds ||
    draft.hotkeys.ptt !== savedConfig.hotkeys.ptt ||
    toggleText !== formatToggleInput(savedConfig.hotkeys.toggle) ||
    draft.hotkeys.cancel !== savedConfig.hotkeys.cancel ||
    draft.hotkeys.load_model_key !== savedConfig.hotkeys.load_model_key ||
    draft.overlay.enabled !== savedConfig.overlay.enabled ||
    draft.overlay.position !== savedConfig.overlay.position ||
    Math.round(draft.overlay.opacity * 100) !==
      Math.round(savedConfig.overlay.opacity * 100) ||
    draft.overlay.font_size !== savedConfig.overlay.font_size
  );
}

export interface UseSettingsResult {
  draft: WhispeRRustConfig | null;
  toggleText: string;
  autostart: boolean;
  modelsOverview: ModelsOverview | null;
  audioDevices: AudioDeviceOption[];
  systemInfo: SystemInfo | null;
  hotkeyErrors: HotkeyFieldErrors;
  isLoading: boolean;
  isSaving: boolean;
  loadError: string | null;
  saveError: string | null;
  saveOutcome: SaveConfigOutcome | null;
  didSave: boolean;
  isDirty: boolean;
  updateDraft: (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => void;
  setToggleText: (next: string) => void;
  setAutostart: (next: boolean) => void;
  save: () => Promise<boolean>;
  resetDraft: () => void;
  reload: () => Promise<void>;
  openConfigFolder: () => Promise<void>;
  restartApp: () => Promise<void>;
}

/**
 * Container hook managing Settings state, backend metadata loading, inline hotkey validation,
 * atomic persistence via `save_config`, and Windows autostart synchronization.
 */
export function useSettings(isOpen: boolean): UseSettingsResult {
  const [savedConfig, setSavedConfig] = useState<WhispeRRustConfig | null>(null);
  const [draft, setDraft] = useState<WhispeRRustConfig | null>(null);
  const [toggleText, setToggleTextState] = useState<string>("f10");
  const [savedAutostart, setSavedAutostart] = useState<boolean>(false);
  const [autostart, setAutostartState] = useState<boolean>(false);
  const [modelsOverview, setModelsOverview] = useState<ModelsOverview | null>(null);
  const [audioDevices, setAudioDevices] = useState<AudioDeviceOption[]>([
    { value: "", label: "System default" },
  ]);
  const [systemInfo, setSystemInfo] = useState<SystemInfo | null>(null);
  const [hotkeyErrors, setHotkeyErrors] =
    useState<HotkeyFieldErrors>(EMPTY_HOTKEY_ERRORS);
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [isSaving, setIsSaving] = useState<boolean>(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saveOutcome, setSaveOutcome] = useState<SaveConfigOutcome | null>(null);
  const [didSave, setDidSave] = useState<boolean>(false);

  const reload = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    setSaveError(null);
    setSaveOutcome(null);
    setDidSave(false);
    try {
      const [cfg, models, devices, autostartEnabled, sysInfo] = await Promise.all([
        invoke<WhispeRRustConfig>("get_config"),
        invoke<ModelsOverview>("get_models_overview"),
        invoke<AudioDeviceOption[]>("list_audio_input_devices"),
        invoke<boolean>("get_autostart"),
        invoke<SystemInfo>("get_system_info"),
      ]);
      const normalizedCfg: WhispeRRustConfig = {
        ...cfg,
        app: {
          ...cfg.app,
          load_on_start: cfg.app?.load_on_start ?? true,
        },
      };
      setSavedConfig(normalizedCfg);
      setDraft(normalizedCfg);
      setToggleTextState(formatToggleInput(normalizedCfg.hotkeys.toggle));
      setSavedAutostart(autostartEnabled);
      setAutostartState(autostartEnabled);
      setModelsOverview(models);
      setAudioDevices(devices);
      setSystemInfo(sysInfo);
      setHotkeyErrors(EMPTY_HOTKEY_ERRORS);
    } catch (err) {
      setLoadError(formatError(err));
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    if (isOpen) {
      void reload();
    }
  }, [isOpen, reload]);

  const validateHotkeysState = useCallback(
    async (hotkeys: HotkeysConfig): Promise<HotkeyFieldErrors> => {
      try {
        const result = await invoke<HotkeyFieldErrors>("validate_hotkeys", {
          hotkeys,
        });
        setHotkeyErrors(result);
        return result;
      } catch {
        return EMPTY_HOTKEY_ERRORS;
      }
    },
    [],
  );

  const updateDraft = useCallback(
    (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => {
      setSaveError(null);
      setDidSave(false);
      setSaveOutcome(null);
      setDraft((prev) => {
        if (!prev) return prev;
        const next = updater(prev);
        if (next.hotkeys !== prev.hotkeys) {
          void validateHotkeysState({
            ...next.hotkeys,
            toggle: resolveToggleValue(toggleText, next.hotkeys.toggle),
          });
        }
        return next;
      });
    },
    [toggleText, validateHotkeysState],
  );

  const setToggleText = useCallback(
    (nextText: string) => {
      setSaveError(null);
      setDidSave(false);
      setSaveOutcome(null);
      setToggleTextState(nextText);
      if (draft) {
        void validateHotkeysState({
          ...draft.hotkeys,
          toggle: resolveToggleValue(nextText, draft.hotkeys.toggle),
        });
      }
    },
    [draft, validateHotkeysState],
  );

  const setAutostart = useCallback((next: boolean) => {
    setSaveError(null);
    setDidSave(false);
    setSaveOutcome(null);
    setAutostartState(next);
  }, []);

  const resetDraft = useCallback(() => {
    if (savedConfig) {
      setDraft(savedConfig);
      setToggleTextState(formatToggleInput(savedConfig.hotkeys.toggle));
    }
    setAutostartState(savedAutostart);
    setHotkeyErrors(EMPTY_HOTKEY_ERRORS);
    setSaveError(null);
    setSaveOutcome(null);
    setDidSave(false);
  }, [savedConfig, savedAutostart]);

  const save = useCallback(async (): Promise<boolean> => {
    if (!draft) return false;
    setIsSaving(true);
    setSaveError(null);
    setDidSave(false);

    const payload: WhispeRRustConfig = {
      ...draft,
      hotkeys: {
        ptt: draft.hotkeys.ptt.trim(),
        toggle: resolveToggleValue(toggleText, draft.hotkeys.toggle),
        cancel: draft.hotkeys.cancel.trim(),
        load_model_key: draft.hotkeys.load_model_key.trim(),
      },
      overlay: {
        ...draft.overlay,
        opacity: Math.round(draft.overlay.opacity * 100) / 100,
      },
    };

    try {
      const fieldErrors = await validateHotkeysState(payload.hotkeys);
      if (
        fieldErrors.ptt ||
        fieldErrors.toggle ||
        fieldErrors.cancel ||
        fieldErrors.load_model_key
      ) {
        setSaveError("Please fix the highlighted hotkey errors before saving.");
        return false;
      }

      const outcome = await invoke<SaveConfigOutcome>("save_config", {
        newConfig: payload,
      });

      if (autostart !== savedAutostart) {
        await invoke("set_autostart", { enabled: autostart });
        setSavedAutostart(autostart);
      }

      setSavedConfig(payload);
      setDraft(payload);
      setToggleTextState(formatToggleInput(payload.hotkeys.toggle));
      setSaveOutcome(outcome);
      setDidSave(true);
      return true;
    } catch (err) {
      setSaveError(formatError(err));
      return false;
    } finally {
      setIsSaving(false);
    }
  }, [autostart, draft, savedAutostart, toggleText, validateHotkeysState]);

  const openConfigFolder = useCallback(async () => {
    setSaveError(null);
    try {
      await invoke("open_config_folder");
    } catch (err) {
      setSaveError(formatError(err));
    }
  }, []);

  const restartApp = useCallback(async () => {
    try {
      await invoke("restart_app");
    } catch (err) {
      setSaveError(formatError(err));
    }
  }, []);

  const isDirty = useMemo(
    () =>
      hasSettingsChanges(
        savedConfig,
        draft,
        toggleText,
        savedAutostart,
        autostart,
      ),
    [savedConfig, draft, toggleText, savedAutostart, autostart],
  );

  return {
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
  };
}
