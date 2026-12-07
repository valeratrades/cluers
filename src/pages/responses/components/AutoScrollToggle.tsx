import { Switch, Label, Header } from "@/components";
import { useState } from "react";
import { safeLocalStorage } from "@/lib";
import { STORAGE_KEYS } from "@/config";

export const AutoScrollToggle = () => {
  const [autoScroll, setAutoScroll] = useState<boolean>(
    () => safeLocalStorage.getItem(STORAGE_KEYS.AUTO_SCROLL) !== "false"
  );

  const handleSwitchChange = (checked: boolean) => {
    setAutoScroll(checked);
    safeLocalStorage.setItem(STORAGE_KEYS.AUTO_SCROLL, String(checked));
  };

  return (
    <div className="space-y-4">
      <Header
        title="Auto-Scroll Behavior"
        description="Control whether responses automatically scroll to the bottom. This setting applies immediately and controls whether responses automatically scroll to the latest content as it streams"
        isMainTitle
      />

      <div className="flex items-center justify-between p-4 border rounded-xl">
        <div className="flex items-center space-x-3">
          <div>
            <Label className="text-sm font-medium">
              {autoScroll ? "Auto-Scroll Enabled" : "Auto-Scroll Disabled"}
            </Label>
            <p className="text-xs text-muted-foreground mt-1">
              {autoScroll
                ? "Responses will automatically scroll to the bottom as they arrive"
                : "Responses will stay at your current scroll position"}
            </p>
          </div>
        </div>
        <Switch
          checked={autoScroll}
          onCheckedChange={handleSwitchChange}
          title={`Toggle to ${!autoScroll ? "enable" : "disable"} auto-scroll`}
          aria-label={`Toggle to ${
            autoScroll ? "disable" : "enable"
          } auto-scroll`}
        />
      </div>
    </div>
  );
};
