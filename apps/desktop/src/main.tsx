import React from "react";
import ReactDOM from "react-dom/client";
import "@anything/ui/src/theme.css";
import { App } from "./App";
import { createDesktopBridge } from "./bridge";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App bridge={createDesktopBridge()} />
  </React.StrictMode>
);
