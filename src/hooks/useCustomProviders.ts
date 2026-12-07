import { useState } from "react";
import { Provider, ProviderKind, Providers } from "@/types";
import { AI_PROVIDERS, SPEECH_TO_TEXT_PROVIDERS } from "@/config";
import { useApp } from "@/contexts";
import { deleteAllProviderSecrets } from "@/lib";

type Form = Omit<Provider, "id" | "variables">;

const EMPTY_FORM: Form = {
  name: "",
  curl: "",
  responseContentPath: "",
  streaming: false,
};

/** The saved providers of `kind`; `save` is rejected with Rust's validation error. */
export function useProviders(kind: ProviderKind) {
  const { settings, setSetting } = useApp();
  return {
    providers: kind === "ai" ? settings.aiProviders : settings.sttProviders,
    save: (value: Providers) =>
      setSetting(
        kind === "ai"
          ? { key: "aiProviders", value }
          : { key: "sttProviders", value }
      ),
  };
}

export function useCustomProviders(kind: ProviderKind) {
  const { providers, save } = useProviders(kind);
  const [showForm, setShowForm] = useState(false);
  const [editingProvider, setEditingProvider] = useState<string | null>(null);
  const [formData, setFormData] = useState<Form>(EMPTY_FORM);
  const [error, setError] = useState<string | null>(null);
  const [deleteConfirm, setDeleteConfirm] = useState<string | null>(null);

  const handleEdit = (providerId: string) => {
    const provider = providers.saved.find((p) => p.id === providerId);
    if (!provider) throw new Error(`unknown ${kind} provider: ${providerId}`);
    const { name, curl, responseContentPath, streaming } = provider;
    setFormData({ name, curl, responseContentPath, streaming });
    setEditingProvider(providerId);
    setShowForm(!showForm);
    setError(null);
  };

  const handleAutoFill = (presetId: string) => {
    const presets = kind === "ai" ? AI_PROVIDERS : SPEECH_TO_TEXT_PROVIDERS;
    const preset = presets.find((p) => p.id === presetId);
    if (!preset) throw new Error(`unknown ${kind} preset: ${presetId}`);
    setFormData({
      name: preset.id,
      curl: preset.curl,
      responseContentPath: preset.responseContentPath,
      streaming: preset.streaming,
    });
    setError(null);
  };

  const handleDelete = (providerId: string) => {
    setDeleteConfirm(providerId);
  };

  const confirmDelete = async () => {
    if (!deleteConfirm) return;
    // secrets first: a re-added provider with the same id must not inherit them
    await deleteAllProviderSecrets(kind, deleteConfirm);
    await save({
      saved: providers.saved.filter((p) => p.id !== deleteConfirm),
      selected: providers.selected === deleteConfirm ? null : providers.selected,
    });
    setDeleteConfirm(null);
  };

  const cancelDelete = () => {
    setDeleteConfirm(null);
  };

  const handleSave = async () => {
    const id = editingProvider ?? `custom-${crypto.randomUUID()}`;
    const saved = editingProvider
      ? providers.saved.map((p) => (p.id === id ? { ...p, ...formData } : p))
      : [...providers.saved, { id, variables: {}, ...formData }];
    try {
      await save({ saved, selected: providers.selected ?? id });
    } catch (e) {
      setError(String(e));
      return;
    }
    setError(null);
    setEditingProvider(null);
    setShowForm(false);
    setFormData(EMPTY_FORM);
  };

  return {
    providers,
    error,
    setError,
    showForm,
    setShowForm,
    editingProvider,
    setEditingProvider,
    deleteConfirm,
    formData,
    setFormData,
    handleSave,
    handleAutoFill,
    handleEdit,
    handleDelete,
    confirmDelete,
    cancelDelete,
  };
}
