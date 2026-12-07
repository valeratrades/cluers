import { Button, Header, Input, Selection } from "@/components";
import { ProviderKind } from "@/types";
import { invoke } from "@tauri-apps/api/core";
import { KeyIcon, TrashIcon } from "lucide-react";
import { useEffect, useState } from "react";
import {
  setProviderSecret,
  deleteProviderSecret,
  listProviderSecretNames,
} from "@/lib";
import { useProviders } from "@/hooks";

/** Mirrors `commands::Template`. */
interface Template {
  method: string;
  url: string;
  variables: string[];
}

/** Local while typing: a store write per keystroke would race the `settings-changed` echo. */
const VariableInput = ({
  value,
  placeholder,
  onCommit,
}: {
  value: string;
  placeholder: string;
  onCommit: (value: string) => void;
}) => {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <Input
      placeholder={placeholder}
      value={draft}
      onChange={(v) => setDraft(typeof v === "string" ? v : v.target.value)}
      onBlur={() => draft !== value && onCommit(draft)}
      className="h-11 border-1 border-input/50 focus:border-primary/50 transition-colors"
    />
  );
};

export const Providers = ({ kind }: { kind: ProviderKind }) => {
  const label = kind === "ai" ? "AI" : "STT";
  const { providers, save } = useProviders(kind);
  const selected = providers.saved.find((p) => p.id === providers.selected);
  const [template, setTemplate] = useState<Template | null>(null);
  // The secret value lives in the OS keychain and is never read back into JS.
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [apiKeyStored, setApiKeyStored] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setTemplate(null);
    if (!selected) return;
    invoke<Template>("provider_template", { curl: selected.curl }).then(
      setTemplate,
      (e) => setError(String(e))
    );
  }, [selected?.curl]);

  useEffect(() => {
    setApiKeyInput("");
    setApiKeyStored(false);
    setKeyError(null);
    if (!selected) return;
    listProviderSecretNames(kind, selected.id)
      .then((names) => setApiKeyStored(names.includes("API_KEY")))
      .catch((e) => setKeyError(String(e)));
  }, [kind, selected?.id]);

  const submitApiKey = () => {
    if (!selected || !apiKeyInput.trim()) return;
    setProviderSecret(kind, selected.id, "API_KEY", apiKeyInput.trim())
      .then(() => {
        setApiKeyInput("");
        setApiKeyStored(true);
        setKeyError(null);
      })
      .catch((e) => setKeyError(String(e)));
  };

  const clearApiKey = () => {
    if (!selected) return;
    deleteProviderSecret(kind, selected.id, "API_KEY")
      .then(() => {
        setApiKeyInput("");
        setApiKeyStored(false);
        setKeyError(null);
      })
      .catch((e) => setKeyError(String(e)));
  };

  const setVariable = (name: string, value: string) =>
    save({
      ...providers,
      saved: providers.saved.map((p) =>
        p.id === selected?.id
          ? { ...p, variables: { ...p.variables, [name]: value } }
          : p
      ),
    }).catch((e) => setError(String(e)));

  const providerName = selected?.name;
  const hasApiKey = template?.variables.includes("API_KEY");

  return (
    <div className="space-y-3">
      <div className="space-y-2">
        <Header
          title={`Select ${label} Provider`}
          description={`Select your preferred ${label} service provider or custom providers to get started.`}
        />
        <Selection
          selected={providers.selected ?? undefined}
          options={providers.saved.map((p) => ({ label: p.name, value: p.id }))}
          placeholder={`Choose your ${label} provider`}
          onChange={(value: string) =>
            save({ ...providers, selected: value }).catch((e) =>
              setError(String(e))
            )
          }
        />
        {error && <p className="text-xs text-red-500">{error}</p>}
      </div>

      {template ? (
        <Header
          title={`Method: ${template.method}, Endpoint: ${template.url}`}
          description={`If you want to use different url or method, you can always create a custom provider.`}
        />
      ) : null}

      {hasApiKey ? (
        <div className="space-y-2">
          <Header
            title="API Key"
            description={`Enter your ${providerName} API key to authenticate and access ${label} models. Your key is stored in the system keychain and never shared.`}
          />

          <div className="space-y-2">
            <div className="flex gap-2">
              <Input
                type="password"
                placeholder={apiKeyStored ? "•••••••• (stored)" : "**********"}
                value={apiKeyInput}
                onChange={(value) => {
                  setApiKeyInput(
                    typeof value === "string" ? value : value.target.value
                  );
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") submitApiKey();
                }}
                disabled={false}
                className="flex-1 h-11 border-1 border-input/50 focus:border-primary/50 transition-colors"
              />
              {!apiKeyStored ? (
                <Button
                  onClick={submitApiKey}
                  disabled={!apiKeyInput.trim()}
                  size="icon"
                  className="shrink-0 h-11 w-11"
                  title="Submit API Key"
                >
                  <KeyIcon className="h-4 w-4" />
                </Button>
              ) : (
                <Button
                  onClick={clearApiKey}
                  size="icon"
                  variant="destructive"
                  className="shrink-0 h-11 w-11"
                  title="Remove API Key"
                >
                  <TrashIcon className="h-4 w-4" />
                </Button>
              )}
            </div>
            {keyError && (
              <p className="text-xs text-red-500">Keychain error: {keyError}</p>
            )}
          </div>
        </div>
      ) : null}

      <div className="space-y-4 mt-2">
        {selected &&
          template?.variables
            .filter((name) => name !== "API_KEY")
            .map((name) => {
              const words = name.toLowerCase().replace(/_/g, " ");
              return (
                <div className="space-y-1" key={name}>
                  <Header
                    title={name}
                    description={`add your preferred ${words} for ${providerName}`}
                  />
                  <VariableInput
                    placeholder={`Enter ${providerName} ${words}`}
                    value={selected.variables[name] ?? ""}
                    onCommit={(value) => setVariable(name, value)}
                  />
                </div>
              );
            })}
      </div>
    </div>
  );
};
