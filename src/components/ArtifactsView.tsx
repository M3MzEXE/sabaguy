import { useEffect, useState } from "react";
import { api, type ConversationSummary } from "../api";
import { ArtifactPanel, extractArtifacts, type Artifact } from "./Artifacts";

export function ArtifactsView({ currentConversation }: { currentConversation: string }) {
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [selected, setSelected] = useState(currentConversation);
  const [artifacts, setArtifacts] = useState<Artifact[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listConversations().then(setConversations).catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      if (!selected) {
        setArtifacts([]);
        return;
      }
      try {
        const messages = await api.loadConversation(selected);
        if (!cancelled) setArtifacts(extractArtifacts(messages));
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selected]);

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Artifacts</h2>
          <p>Every code block and rich output from a thread, in one place.</p>
        </div>
        <select
          value={selected}
          onChange={(e) => setSelected(e.target.value)}
          style={{ width: 280 }}
        >
          <option value="">pick a thread…</option>
          {conversations.map((c) => (
            <option key={c.id} value={c.id}>
              {c.title}
            </option>
          ))}
        </select>
      </div>
      {error && <div className="notice error">{error}</div>}
      {artifacts.length === 0 ? (
        <div className="faint" style={{ fontSize: 12.5 }}>
          No artifacts in this thread yet. Code blocks of 5+ lines in assistant messages become
          artifacts automatically.
        </div>
      ) : (
        <div className="artifact-full">
          <ArtifactPanel artifacts={artifacts} />
        </div>
      )}
    </div>
  );
}
