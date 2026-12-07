import { ChangeEvent, ClipboardEvent, Dispatch, SetStateAction } from "react";
import { AttachedFile, TYPE_PROVIDER } from "@/types";
import { CursorType, SettingChange, Settings } from "./settings";

export type IContextType = {
  settings: Settings;
  setSetting: (change: SettingChange) => Promise<void>;
  allAiProviders: TYPE_PROVIDER[];
  customAiProviders: TYPE_PROVIDER[];
  selectedAIProvider: {
    provider: string;
    variables: Record<string, string>;
  };
  onSetSelectedAIProvider: ({
    provider,
    variables,
  }: {
    provider: string;
    variables: Record<string, string>;
  }) => void;
  allSttProviders: TYPE_PROVIDER[];
  customSttProviders: TYPE_PROVIDER[];
  selectedSttProvider: {
    provider: string;
    variables: Record<string, string>;
  };
  onSetSelectedSttProvider: ({
    provider,
    variables,
  }: {
    provider: string;
    variables: Record<string, string>;
  }) => void;
  loadData: () => void;
  sttMigrationError: string | null;
  hasActiveLicense: boolean;
  setHasActiveLicense: Dispatch<SetStateAction<boolean>>;
  cursorType: CursorType;
  setCursorType: (type: CursorType) => void;

  // Shared attachment buffer (used by chat composer and listening mode)
  attachedFiles: AttachedFile[];
  addAttachedFile: (file: File) => Promise<void>;
  removeAttachedFile: (fileId: string) => void;
  clearAttachedFiles: () => void;
  handleAttachedFileSelect: (e: ChangeEvent<HTMLInputElement>) => void;
  handleAttachedPaste: (e: ClipboardEvent) => Promise<void>;
  isFilesPopoverOpen: boolean;
  setIsFilesPopoverOpen: Dispatch<SetStateAction<boolean>>;
};
