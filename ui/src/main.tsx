import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { onNewToken, takeToken } from "./api/client.ts";
import { Reader } from "./api/reader.ts";
import { App } from "./components/App.tsx";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("the page has no #root element");

onNewToken(() => {
  location.reload();
});

createRoot(root).render(
  <StrictMode>
    <App reader={new Reader(takeToken())} />
  </StrictMode>,
);
