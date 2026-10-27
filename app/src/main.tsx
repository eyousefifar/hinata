import React from "react";
import ReactDOM from "react-dom/client";
import { configureMobx } from "./core/mobx-config";
import { App } from "./App";
import "./App.css";

configureMobx();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
