import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { takeToken } from "./api/client.ts";
import { App } from "./App.tsx";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("the page has no #root element");

createRoot(root).render(
  <StrictMode>
    <App token={takeToken()} />
  </StrictMode>,
);
