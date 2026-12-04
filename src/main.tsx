import React from "react";
import ReactDOM from "react-dom/client";
import { AppProvider, ThemeProvider } from "./contexts";
import "./global.css";
import AppRoutes from "./routes";
import { ErrorBoundary } from "react-error-boundary";
import { ErrorLayout } from "./layouts/ErrorLayout";
import { forwardConsole } from "./lib/log";

forwardConsole();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <ThemeProvider>
        <ErrorBoundary
          fallbackRender={({ error }) => (
            <ErrorLayout message={String(error?.message ?? error)} />
          )}
        >
          <AppProvider>
            <AppRoutes />
          </AppProvider>
        </ErrorBoundary>
      </ThemeProvider>
    </React.StrictMode>
  );
