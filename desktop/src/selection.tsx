import React from "react";
import ReactDOM from "react-dom/client";
import { SelectionToolbar } from "./components/SelectionToolbar";
import "./styles/theme.css";
import "./styles/clipboard.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <SelectionToolbar />
  </React.StrictMode>
);
