import { ProviderSection } from "./components";
import Contribute from "@/components/Contribute";
import { PageLayout } from "@/layouts";

const DevSpace = () => {
  return (
    <PageLayout title="Dev Space" description="Manage your dev space">
      <Contribute />
      <ProviderSection kind="ai" />
      <ProviderSection kind="stt" />
    </PageLayout>
  );
};

export default DevSpace;
