import { Switch, Label, Header } from "@/components";
import { useApp } from "@/contexts";

interface AlwaysOnTopToggleProps {
  className?: string;
}

export const AlwaysOnTopToggle = ({ className }: AlwaysOnTopToggleProps) => {
  const { settings, setSetting } = useApp();
  const enabled = settings.alwaysOnTop;

  const handleSwitchChange = (checked: boolean) =>
    setSetting({ key: "alwaysOnTop", value: checked }).catch((e) =>
      console.error("Failed to set always on top:", e)
    );

  return (
    <div id="always-on-top" className={`space-y-2 ${className}`}>
      <Header
        title="Always On Top Mode"
        description="Control whether the window stays above all other applications"
        isMainTitle
      />
      <div className="flex items-center justify-between">
        <div className="flex items-center space-x-3">
          <div>
            <Label className="text-sm font-medium">
              {enabled
                ? "Disable Always On Top"
                : "Enable Always On Top"}
            </Label>
            <p className="text-xs text-muted-foreground mt-1">
              {enabled
                ? "Window stays above all other applications (default)"
                : "Window behaves like normal applications"}
            </p>
          </div>
        </div>
        <Switch
          checked={enabled}
          onCheckedChange={handleSwitchChange}
          title={`Toggle to ${
            !enabled ? "Enabled" : "Disabled"
          } always on top`}
          aria-label={`Toggle to ${
            enabled ? "Enabled" : "Disabled"
          } always on top`}
        />
      </div>
    </div>
  );
};
