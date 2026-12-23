import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { isTauri } from "./lib/api";
import "./index.css";

// The native window is translucent; the browser preview has nothing behind it to show.
if (isTauri) document.documentElement.dataset.native = "";
// On a right-to-left macOS the window buttons sit at the top right.
if (isTauri && /mac/i.test(navigator.userAgent) && /^(he|iw|ar|fa|ur|yi)\b/i.test(navigator.language)) document.documentElement.dataset.lights = "right";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
