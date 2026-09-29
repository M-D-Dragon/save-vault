import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/sora";
import "@fontsource-variable/manrope";
import "./index.css";
import App from "./App";
import { applyTheme, loadTheme } from "./lib/theme";

// Applique le thème enregistré avant le premier rendu : pas de flash clair/sombre au démarrage.
applyTheme(loadTheme());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
