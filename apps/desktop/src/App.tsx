import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

const PIPELINE = ["Ideia", "Roteiro", "Narração", "Visuais", "Render", "Preview", "Upload"];

export default function App() {
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    invoke<string>("app_version").then(setVersion).catch(() => setVersion(null));
  }, []);

  return (
    <main className="shell">
      <header>
        <h1>Shortwright</h1>
        <span className="version">{version ? `v${version}` : "…"}</span>
      </header>
      <p className="lede">Da ideia ao Short publicado, com você aprovando cada etapa.</p>
      <ol className="pipeline" aria-label="Etapas">
        {PIPELINE.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      <p className="status">M0 · esqueleto. As telas de roteiro chegam no M1.</p>
    </main>
  );
}
