export interface ShortcutAction {
  id: string;
  name: string;
  description: string;
}

export interface ShortcutBinding {
  action: string;
  key: string;
  enabled: boolean;
}

export interface ShortcutsConfig {
  bindings: Record<string, ShortcutBinding>;
}
