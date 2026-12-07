import { ChangeEvent, ClipboardEvent, Dispatch, SetStateAction } from "react";
import { AttachedFile } from "@/types";
import { CursorType, SettingChange, Settings } from "./settings";

export type IContextType = {
  settings: Settings;
  setSetting: (change: SettingChange) => Promise<void>;
  supportsImages: boolean; // derived from the selected AI provider / Pluely model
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
