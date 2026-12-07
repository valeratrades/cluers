import { Header, Selection } from "@/components";
import { LANGUAGES } from "@/lib";
import { useMemo } from "react";
import { useApp } from "@/contexts";

export const LanguageSelector = () => {
  const { settings, setSetting } = useApp();
  const selectedLanguage = settings.language;

  const handleLanguageChange = (value: string) =>
    setSetting({ key: "language", value }).catch((e) =>
      console.error("Failed to set language:", e)
    );

  const languageOptions = useMemo(() => {
    return LANGUAGES.map((lang) => ({
      label: `${lang.flag} ${lang.name}`,
      value: lang.id,
    }));
  }, []);

  return (
    <div className="space-y-4">
      <Header
        title="Response Language"
        description="Select the language for AI responses. Setting applies globally to all providers and conversations. Language support may vary depending on your selected LLM provider"
        isMainTitle
      />

      <div className="max-w-md">
        <Selection
          selected={selectedLanguage}
          onChange={handleLanguageChange}
          options={languageOptions}
          placeholder="Select a language"
        />
      </div>
    </div>
  );
};
