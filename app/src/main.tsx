import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Foundations } from "./views/Foundations";
import "./design/tokens.css";
import "./design/base.css";
import "./design/app.css";
import "./design/fluent.css";
import "./design/prism-inspired.css";

// The token browser is a second page of the same build, not a second app:
// `/#foundations` renders it, and nothing in the window links to it.
const foundations = window.location.hash === "#foundations";

createRoot(document.getElementById("root")!).render(
  <StrictMode>{foundations ? <Foundations /> : <App />}</StrictMode>,
);
