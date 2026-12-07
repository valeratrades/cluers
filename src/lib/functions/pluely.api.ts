import { invoke } from "@tauri-apps/api/core";
import type { Settings } from "@/types";

/**
 * Sets `isPluelyHosted` on the next `streamChat` request; Rust picks the transport from it.
 */
export async function shouldUsePluelyAPI(): Promise<boolean> {
  return (await invoke<Settings>("get_settings")).pluelyApiEnabled;
}
