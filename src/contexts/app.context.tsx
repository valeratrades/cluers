import {
  AI_PROVIDERS,
  SPEECH_TO_TEXT_PROVIDERS,
  STORAGE_KEYS,
} from "@/config";
import {
  getPlatform,
  safeLocalStorage,
  trackAppStart,
  pluelySelectedModelGet,
} from "@/lib";
import { getCustomProviders, migrateSttLegacyStorage } from "@/lib/storage";
import { importLegacySettings } from "@/lib/settings";
import {
  AttachedFile,
  CursorType,
  IContextType,
  SettingChange,
  Settings,
  TYPE_PROVIDER,
} from "@/types";
import { MAX_FILES } from "@/config";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ChangeEvent,
  ClipboardEvent,
  ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
} from "react";

// Create the context
const AppContext = createContext<IContextType | undefined>(undefined);

// Create the provider component
export const AppProvider = ({ children }: { children: ReactNode }) => {
  const [settings, setSettings] = useState<Settings | null>(null);
  const setSetting = useCallback(
    (change: SettingChange) => invoke<void>("set_setting", { change }),
    []
  );

  // AI Providers
  const [customAiProviders, setCustomAiProviders] = useState<TYPE_PROVIDER[]>(
    []
  );
  const [selectedAIProvider, setSelectedAIProvider] = useState<{
    provider: string;
    variables: Record<string, string>;
  }>({
    provider: "",
    variables: {},
  });

  // STT Providers
  const [customSttProviders, setCustomSttProviders] = useState<TYPE_PROVIDER[]>(
    []
  );
  const [selectedSttProvider, setSelectedSttProvider] = useState<{
    provider: string;
    variables: Record<string, string>;
  }>({
    provider: "",
    variables: {},
  });
  const [sttMigrationError, setSttMigrationError] = useState<string | null>(
    null
  );
  // rethrown during render so the root error boundary shows it
  const [fatal, setFatal] = useState<Error | null>(null);

  const [cursorType, setCursorTypeState] = useState<CursorType>(
    () =>
      (safeLocalStorage.getItem(STORAGE_KEYS.CURSOR_TYPE) as CursorType | null) ??
      "invisible"
  );
  const [hasActiveLicense, setHasActiveLicense] = useState<boolean>(true);

  // Shared attachment buffer (chat composer + listening mode)
  const [attachedFiles, setAttachedFiles] = useState<AttachedFile[]>([]);
  const [isFilesPopoverOpen, setIsFilesPopoverOpen] = useState(false);

  const fileToBase64 = useCallback(async (file: File): Promise<string> => {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.readAsDataURL(file);
      reader.onload = () => {
        const base64 = (reader.result as string)?.split(",")[1] || "";
        resolve(base64);
      };
      reader.onerror = reject;
    });
  }, []);

  const addAttachedFile = useCallback(
    async (file: File) => {
      try {
        const base64 = await fileToBase64(file);
        const attached: AttachedFile = {
          id: Date.now().toString() + Math.random().toString(36).slice(2, 6),
          name: file.name,
          type: file.type,
          base64,
          size: file.size,
        };
        setAttachedFiles((prev) => [...prev, attached]);
      } catch (error) {
        console.error("Failed to process file:", error);
      }
    },
    [fileToBase64]
  );

  const removeAttachedFile = useCallback((fileId: string) => {
    setAttachedFiles((prev) => prev.filter((f) => f.id !== fileId));
  }, []);

  const clearAttachedFiles = useCallback(() => {
    setAttachedFiles([]);
  }, []);

  const handleAttachedFileSelect = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => {
      const files = Array.from(e.target.files || []);
      files.forEach((file) => {
        // .md/.txt fall back to extension match — some platforms report an
        // empty mime for them.
        const accepted =
          file.type.startsWith("image/") ||
          file.type === "application/pdf" ||
          file.type.startsWith("text/") ||
          /\.(md|markdown|txt)$/i.test(file.name);
        if (accepted && attachedFiles.length < MAX_FILES) {
          addAttachedFile(file);
        }
      });
      e.target.value = "";
    },
    [attachedFiles.length, addAttachedFile]
  );

  const handleAttachedPaste = useCallback(
    async (e: ClipboardEvent) => {
      const items = e.clipboardData?.items;
      if (!items) return;

      const hasImages = Array.from(items).some((item) =>
        item.type.startsWith("image/")
      );

      if (hasImages) {
        e.preventDefault();
        const processed: File[] = [];
        Array.from(items).forEach((item) => {
          if (
            item.type.startsWith("image/") &&
            attachedFiles.length + processed.length < MAX_FILES
          ) {
            const file = item.getAsFile();
            if (file) processed.push(file);
          }
        });
        await Promise.all(processed.map((f) => addAttachedFile(f)));
      }
    },
    [attachedFiles.length, addAttachedFile]
  );

  // Function to load AI and STT providers from storage
  const loadData = () => {
    try {
      setCustomAiProviders(getCustomProviders("ai"));
      setCustomSttProviders(getCustomProviders("stt"));
    } catch (e) {
      setFatal(e as Error);
    }

    // Load selected AI provider
    const savedSelectedAi = safeLocalStorage.getItem(
      STORAGE_KEYS.SELECTED_AI_PROVIDER
    );
    if (savedSelectedAi) {
      setSelectedAIProvider(JSON.parse(savedSelectedAi));
    }

    // Load selected STT provider
    const savedSelectedStt = safeLocalStorage.getItem(
      STORAGE_KEYS.SELECTED_STT_PROVIDER
    );
    if (savedSelectedStt) {
      setSelectedSttProvider(JSON.parse(savedSelectedStt));
    }
  };

  const updateCursor = (type: CursorType) => {
    try {
      const currentWindow = getCurrentWindow();
      const platform = getPlatform();
      // For Linux, always use default cursor
      if (platform === "linux") {
        document.documentElement.style.setProperty("--cursor-type", "default");
        return;
      }
      const windowLabel = currentWindow.label;

      if (windowLabel === "dashboard") {
        // For dashboard, always use default cursor
        document.documentElement.style.setProperty("--cursor-type", "default");
        return;
      }

      // For overlay windows (main, capture-overlay-*)
      const cursorValue = type === "invisible" ? "none" : type;
      document.documentElement.style.setProperty("--cursor-type", cursorValue);
    } catch (error) {
      document.documentElement.style.setProperty("--cursor-type", "default");
    }
  };

  // Load data on mount
  useEffect(() => {
    const initializeApp = async () => {
      // Track app start
      try {
        const appVersion = await invoke<string>("get_app_version");
        await trackAppStart(appVersion);
      } catch (error) {
        console.debug("Failed to track app start:", error);
      }
    };
    loadData();
    migrateSttLegacyStorage().then(loadData, (e) =>
      setSttMigrationError(String(e))
    );
    initializeApp();
    updateCursor(cursorType);
  }, []);

  useEffect(() => {
    const unlisten = listen<Settings>("settings-changed", (e) =>
      setSettings(e.payload)
    );
    const imported =
      getCurrentWindow().label === "main"
        ? importLegacySettings()
        : Promise.resolve();
    imported
      .then(() => invoke<Settings>("get_settings"))
      .then(
        (s) => setSettings((prev) => prev ?? s), // a newer settings-changed may have landed first
        (e) => setFatal(e instanceof Error ? e : new Error(String(e)))
      );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  // Listen to storage events for real-time sync (e.g., multi-tab)
  useEffect(() => {
    const handleStorageChange = (e: StorageEvent) => {
      if (e.key === STORAGE_KEYS.CURSOR_TYPE && e.newValue !== null) {
        setCursorTypeState(e.newValue as CursorType);
        updateCursor(e.newValue as CursorType);
      }
      if (
        e.key === STORAGE_KEYS.CUSTOM_AI_PROVIDERS ||
        e.key === STORAGE_KEYS.SELECTED_AI_PROVIDER ||
        e.key === STORAGE_KEYS.CUSTOM_SPEECH_PROVIDERS ||
        e.key === STORAGE_KEYS.SELECTED_STT_PROVIDER
      ) {
        loadData();
      }
    };
    window.addEventListener("storage", handleStorageChange);
    return () => window.removeEventListener("storage", handleStorageChange);
  }, []);

  // Check if the current AI provider/model supports images
  useEffect(() => {
    if (!settings) return;
    const imageSupport = async () => {
      if (settings.pluelyApiEnabled) {
        const model = await pluelySelectedModelGet();
        return model?.modality?.includes("image") ?? false;
      }
      const provider = allAiProviders.find(
        (p) => p.id === selectedAIProvider.provider
      );
      return provider ? provider.curl.includes("{{IMAGE}}") : true;
    };
    imageSupport()
      .catch(() => false) // the Pluely model lookup failed: treat as text-only, as before
      .then((value) =>
        value === settings.supportsImages
          ? undefined
          : setSetting({ key: "supportsImages", value })
      )
      .catch((e) => console.error("Failed to store image support:", e));
  }, [settings?.pluelyApiEnabled, selectedAIProvider.provider]);

  // Sync selected AI to localStorage
  useEffect(() => {
    if (selectedAIProvider.provider) {
      safeLocalStorage.setItem(
        STORAGE_KEYS.SELECTED_AI_PROVIDER,
        JSON.stringify(selectedAIProvider)
      );
    }
  }, [selectedAIProvider]);

  // Sync selected STT to localStorage
  useEffect(() => {
    if (selectedSttProvider.provider) {
      safeLocalStorage.setItem(
        STORAGE_KEYS.SELECTED_STT_PROVIDER,
        JSON.stringify(selectedSttProvider)
      );
    }
  }, [selectedSttProvider]);

  // Computed all AI providers
  const allAiProviders: TYPE_PROVIDER[] = [
    ...AI_PROVIDERS,
    ...customAiProviders,
  ];

  // Computed all STT providers
  const allSttProviders: TYPE_PROVIDER[] = [
    ...SPEECH_TO_TEXT_PROVIDERS,
    ...customSttProviders,
  ];

  const onSetSelectedAIProvider = ({
    provider,
    variables,
  }: {
    provider: string;
    variables: Record<string, string>;
  }) => {
    if (provider && !allAiProviders.some((p) => p.id === provider)) {
      console.warn(`Invalid AI provider ID: ${provider}`);
      return;
    }

    setSelectedAIProvider((prev) => ({
      ...prev,
      provider,
      variables,
    }));
  };

  // Setter for selected STT with validation
  const onSetSelectedSttProvider = ({
    provider,
    variables,
  }: {
    provider: string;
    variables: Record<string, string>;
  }) => {
    if (provider && !allSttProviders.some((p) => p.id === provider)) {
      console.warn(`Invalid STT provider ID: ${provider}`);
      return;
    }

    setSelectedSttProvider((prev) => ({ ...prev, provider, variables }));
  };

  const setCursorType = (type: CursorType) => {
    setCursorTypeState(type);
    updateCursor(type);
    safeLocalStorage.setItem(STORAGE_KEYS.CURSOR_TYPE, type);
  };

  if (fatal) throw fatal;
  if (!settings) return null;

  const value: IContextType = {
    settings,
    setSetting,
    allAiProviders,
    customAiProviders,
    selectedAIProvider,
    onSetSelectedAIProvider,
    allSttProviders,
    customSttProviders,
    selectedSttProvider,
    onSetSelectedSttProvider,
    sttMigrationError,
    loadData,
    hasActiveLicense,
    setHasActiveLicense,
    cursorType,
    setCursorType,
    attachedFiles,
    addAttachedFile,
    removeAttachedFile,
    clearAttachedFiles,
    handleAttachedFileSelect,
    handleAttachedPaste,
    isFilesPopoverOpen,
    setIsFilesPopoverOpen,
  };

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
};

// Create a hook to access the context
export const useApp = () => {
  const context = useContext(AppContext);

  if (!context) {
    throw new Error("useApp must be used within a AppProvider");
  }

  return context;
};
