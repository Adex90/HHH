import React, { Suspense } from "react";
import { VerifyView } from "@/components/VerifyView";

export default function VerifyPage() {
  return (
    <Suspense
      fallback={
        <div className="panel-swiss p-6 font-mono text-xs text-ink-subtle">
          Loading verifier...
        </div>
      }
    >
      <VerifyView />
    </Suspense>
  );
}
