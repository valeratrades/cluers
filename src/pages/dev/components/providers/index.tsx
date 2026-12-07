import { Header } from "@/components";
import { ProviderKind } from "@/types";
import { Providers } from "./Providers";
import { CustomProviders } from "./CustomProviders";

export const ProviderSection = ({ kind }: { kind: ProviderKind }) => {
  const label = kind === "ai" ? "AI" : "STT";

  return (
    <div id={`${kind}-providers`} className="space-y-3">
      <Header
        title={`${label} Providers`}
        description={`Select your preferred ${label} service provider to get started.`}
        isMainTitle
      />
      <CustomProviders kind={kind} />
      <Providers kind={kind} />
    </div>
  );
};
