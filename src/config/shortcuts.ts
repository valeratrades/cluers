import { ShortcutAction } from "@/types";

export const DEFAULT_SHORTCUT_ACTIONS: ShortcutAction[] = [
  {
    id: "toggle_dashboard",
    name: "Toggle Dashboard",
    description: "Open/Close the dashboard window",
  },
  {
    id: "toggle_window",
    name: "Toggle Window",
    description: "Show/Hide the main window",
  },
  {
    id: "focus_input",
    name: "Refocus Input Box",
    description: "Bring Pluely forward and place the cursor in the input area",
  },
  {
    id: "move_window",
    name: "Move Window",
    description: "Move overlay with arrow keys (hold to move continuously)",
  },
  {
    id: "system_audio",
    name: "System Audio",
    description: "Toggle system audio capture",
  },
  {
    id: "audio_recording",
    name: "Voice Input",
    description: "Start voice recording",
  },
  {
    id: "screenshot",
    name: "Screenshot",
    description: "Capture screenshot",
  },
];
