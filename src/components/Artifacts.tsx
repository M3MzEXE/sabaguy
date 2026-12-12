import { useMemo, useState } from "react";
import type { Message } from "../api";
import { Markdown } from "./Markdown";

export interface Artifact {
  id: string;
  language: string;
  code: string;
  messageId: number;
}

const FENCE = /```([a-zA-Z0-9+#._-]*)[ \t]*\r?\n([\s\S]*?)```/g;

/// Collect code blocks long enough to be worth an artifact.
export function extractArtifacts(messages: Message[]): Artifact[] {
  const out: Artifact[] = [];
  for (const m of messages) {
    if (m.role !== "assistant") continue;
    let index = 0;
    for (const match of m.content.matchAll(FENCE)) {
      const language = (match[1] || "text").toLowerCase();
      const code = match[2];
      if (code.split("\n").length < 5) continue;
      out.push({ id: `${m.id}-${index++}`, language, code, messageId: m.id });
    }
  }
  return out;
}

const PREVIEWABLE = new Set(["html", "svg", "md", "markdown", "xml"]);

export function canPreview(language: string): boolean {
  return PREVIEWABLE.has(language);
}

function ArtifactPreview({ artifact }: { artifact: Artifact }) {
  const [tab, setTab] = useState<"preview" | "code">(
    canPreview(artifact.language) ? "preview" : "code"
  );
  const htmlDoc = useMemo(() => {
    if (artifact.language === "html") return artifact.code;
    if (artifact.language === "svg")
      return `<!doctype html><html><body style="margin:0;display:grid;place-items:center;min-height:100vh;background:#fff">${artifact.code}</body></html>`;
    if (artifact.language === "xml")
      return `<!doctype html><html><body style="margin:0;padding:16px;font-family:monospace">${artifact.code.replace(/</g, "&lt;")}</body></html>`;
    return "";
  }, [artifact]);

  return (
    <div className="artifact-detail">
      <div className="artifact-tabs">
        {canPreview(artifact.language) && (
          <button className={tab === "preview" ? "active" : ""} onClick={() => setTab("preview")}>
            Preview
          </button>
        )}
        <button className={tab === "code" ? "active" : ""} onClick={() => setTab("code")}>
          Code
        </button>
        <span className="spacer" style={{ flex: 1 }} />
        <span className="mono faint" style={{ fontSize: 10 }}>
          {artifact.language}
        </span>
        <button
          onClick={() => navigator.clipboard.writeText(artifact.code)}
          title="Copy code"
        >
          Copy
        </button>
      </div>
      {tab === "code" && <pre className="artifact-code">{artifact.code}</pre>}
      {tab === "preview" && (
        <>
          {(artifact.language === "md" || artifact.language === "markdown") && (
            <div className="artifact-md">
              <Markdown text={artifact.code} />
            </div>
          )}
          {htmlDoc && (
            <iframe
              title={`artifact-${artifact.id}`}
              sandbox="allow-scripts"
              srcDoc={htmlDoc}
              className="artifact-frame"
            />
          )}
        </>
      )}
    </div>
  );
}

export function ArtifactPanel({
  artifacts,
  onClose,
}: {
  artifacts: Artifact[];
  onClose?: () => void;
}) {
  const [activeId, setActiveId] = useState<string | null>(artifacts[0]?.id ?? null);
  const active = artifacts.find((a) => a.id === activeId) ?? artifacts[0];

  return (
    <aside className="artifact-panel">
      <div className="artifact-head">
        <span className="mono" style={{ fontSize: 10, letterSpacing: "0.12em" }}>
          ARTIFACTS · {artifacts.length}
        </span>
        {onClose && (
          <button className="ghost" onClick={onClose}>
            ×
          </button>
        )}
      </div>
      <div className="artifact-list">
        {artifacts.map((a) => (
          <button
            key={a.id}
            className={`artifact-item ${a.id === active?.id ? "active" : ""}`}
            onClick={() => setActiveId(a.id)}
          >
            <span className="mono" style={{ fontSize: 10.5 }}>
              {a.language}
            </span>
            <span className="artifact-snippet">
              {a.code.trim().split("\n")[0]?.slice(0, 40) || "(empty)"}
            </span>
          </button>
        ))}
      </div>
      {active ? (
        <ArtifactPreview artifact={active} />
      ) : (
        <div className="faint" style={{ padding: 16, fontSize: 12 }}>
          Code blocks of 5+ lines in this thread appear here.
        </div>
      )}
    </aside>
  );
}
