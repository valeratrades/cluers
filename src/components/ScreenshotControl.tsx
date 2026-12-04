import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, CameraIcon, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverAnchor, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import { jsLog } from "@/lib/log";
import type { UseScreenshots } from "@/hooks/useCompletionCore";

/** Camera (on/off, takes a shot), the current shot's thumbnail (preview + delete), and the feature's error. */
export const ScreenshotControl = ({
  state,
  error,
  taking,
  take,
  remove,
  onPopover,
  className,
}: UseScreenshots & {
  onPopover?: (open: boolean) => void; // the overlay window must grow to show a popover
  className?: string;
}) => {
  const [monitors, setMonitors] = useState<string[] | null>(null);
  const [pickError, setPickError] = useState<string | null>(null);
  const [preview, setPreview] = useState(false);
  const on = state?.kind === "on";
  const shot = state?.kind === "on" ? state.shot : null;

  const pick = async () => {
    setPickError(null);
    try {
      setMonitors(await invoke<string[]>("list_monitors"));
      onPopover?.(true);
    } catch (e) {
      setPickError(`Listing monitors failed: ${e}`);
      void jsLog("error", "list_monitors failed:", e);
    }
  };
  const shown = error ?? pickError;

  return (
    <div data-input-region className="flex items-center gap-2">
      <Popover
        open={monitors !== null}
        onOpenChange={(open) => {
          if (!open) setMonitors(null);
          onPopover?.(open);
        }}
      >
        <PopoverAnchor asChild>
          <Button
            size="icon"
            variant={on ? "default" : "ghost"}
            className={cn(
              "cursor-pointer",
              on ? "ring-2 ring-primary ring-offset-1" : "text-muted-foreground",
              className
            )}
            title={`Take screenshot (screenshots ${on ? "on" : "off"})`}
            disabled={state === null || taking}
            onClick={() => void (state?.monitor ? take() : pick())}
          >
            {taking ? <Loader2 className="h-4 w-4 animate-spin" /> : <CameraIcon className="h-4 w-4" />}
          </Button>
        </PopoverAnchor>
        <PopoverContent align="start" side="bottom" className="w-56 p-2">
          <div className="text-xs text-muted-foreground px-1 pb-1 select-none">Monitor to screenshot</div>
          {monitors?.map((m) => (
            <Button
              key={m}
              variant="ghost"
              className="w-full justify-start cursor-pointer"
              onClick={() => {
                setMonitors(null);
                void take(m);
              }}
            >
              {m}
            </Button>
          ))}
        </PopoverContent>
      </Popover>

      {shot && state?.kind === "on" ? (
        <Popover
          open={preview}
          onOpenChange={(open) => {
            setPreview(open);
            onPopover?.(open);
          }}
        >
          <PopoverTrigger asChild>
            <button
              className="h-9 w-12 shrink-0 cursor-pointer overflow-hidden rounded-md border"
              title="Screenshot preview"
            >
              <img src={`data:image/png;base64,${shot.pngB64}`} className="h-full w-full object-cover" alt="" />
            </button>
          </PopoverTrigger>
          <PopoverContent align="start" side="bottom" className="w-[28rem] p-2 flex flex-col gap-2">
            <img src={`data:image/png;base64,${shot.pngB64}`} className="w-full rounded-md" alt={`screenshot of ${state.monitor}`} />
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs text-muted-foreground select-none">
                {state.monitor} · {new Date(shot.takenAtMs).toLocaleTimeString()}
              </span>
              <Button
                size="sm"
                variant="destructive"
                className="cursor-pointer"
                onClick={() => {
                  setPreview(false);
                  void remove();
                }}
              >
                Delete (turns screenshots off)
              </Button>
            </div>
          </PopoverContent>
        </Popover>
      ) : null}

      {shown ? (
        <Button size="icon" variant="destructive" title={shown}>
          <AlertCircle className="h-4 w-4" />
        </Button>
      ) : null}
    </div>
  );
};
