/**
 * Frontend entry point. The same bundle serves three window kinds:
 * the main app, the picture-in-picture window (`#/pip`) and monitor dimming overlays (`#/dim`).
 * @module main
 */
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { DimApp, PipApp } from "./windows/PipApp";
import "@fontsource-variable/onest";
import "./styles/tokens.css";
import "./styles/app.css";
import "./styles/player.css";
import "./styles/refine.css";
import "./styles/watch.css";
import "./styles/extra.css";
import "./styles/clips.css";
import "./styles/surface.css";
import "./styles/features.css";
import "./styles/onboarding.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root element is missing");
const hash = window.location.hash;
const view = hash.startsWith("#/pip") ? <PipApp /> : hash.startsWith("#/dim") ? <DimApp /> : <App />;
createRoot(root).render(<StrictMode>{view}</StrictMode>);
