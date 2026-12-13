import { useEffect, useState } from "react";
import { api, type DirEntry } from "../api";
import { Notice } from "./ui";

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function FilesView() {
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<DirEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [openFile, setOpenFile] = useState<string | null>(null);
  const [content, setContent] = useState("");
  const [dirty, setDirty] = useState(false);
  const [saved, setSaved] = useState(false);
  const [gitRepo, setGitRepo] = useState("");
  const [gitOutput, setGitOutput] = useState("");

  const browse = async (target: string) => {
    setError(null);
    try {
      const list = await api.filesList(target);
      setEntries(list);
      setPath(target || entries[0]?.path?.split("\\").slice(0, -1).join("\\") || "");
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    browse("");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const openEntry = async (entry: DirEntry) => {
    if (dirty && !window.confirm("Discard unsaved changes?")) return;
    if (entry.isDir) {
      browse(entry.path);
      return;
    }
    setError(null);
    try {
      const text = await api.filesRead(entry.path);
      setOpenFile(entry.path);
      setContent(text);
      setDirty(false);
      setSaved(false);
      if (!gitRepo) setGitRepo(entry.path.split("\\").slice(0, -1).join("\\"));
    } catch (e) {
      setError(String(e));
    }
  };

  const save = async () => {
    if (!openFile) return;
    try {
      await api.filesWrite(openFile, content);
      setDirty(false);
      setSaved(true);
      setTimeout(() => setSaved(false), 1500);
    } catch (e) {
      setError(String(e));
    }
  };

  const runGit = async (what: "status" | "diff" | "log") => {
    if (!gitRepo.trim()) return;
    const out =
      what === "status"
        ? await api.gitStatus(gitRepo)
        : what === "diff"
          ? await api.gitDiff(gitRepo, openFile ?? undefined)
          : await api.gitLog(gitRepo);
    setGitOutput(
      [`$ ${out.command}`, out.stdout, out.stderr].filter((s) => s && s.trim()).join("\n") ||
        "(no output)"
    );
  };

  const parent = path ? path.split("\\").slice(0, -1).join("\\") : "";

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Files</h2>
          <p>Browse, read and edit files. The agent sees the same roots (files.allowed_roots).</p>
        </div>
        <span className="mono faint" style={{ fontSize: 10 }}>{path || "home"}</span>
      </div>

      {error && <Notice kind="error">{error}</Notice>}

      <div className="files-layout">
        <div className="files-list">
          <div style={{ display: "flex", gap: 6, marginBottom: 8 }}>
            <button onClick={() => browse(parent)} disabled={!path}>↑</button>
            <input
              value={path}
              onChange={(e) => setPath(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && browse(path)}
              placeholder="Path to browse…"
            />
            <button onClick={() => browse(path)}>Go</button>
          </div>
          <div className="files-entries">
            {entries.map((entry) => (
              <button
                key={entry.path}
                className={`file-entry ${openFile === entry.path ? "active" : ""}`}
                onClick={() => openEntry(entry)}
              >
                <span className="mono" style={{ width: 14 }}>{entry.isDir ? "▸" : "·"}</span>
                <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {entry.name}
                </span>
                {!entry.isDir && (
                  <span className="mono faint" style={{ fontSize: 10 }}>{formatSize(entry.size)}</span>
                )}
              </button>
            ))}
            {entries.length === 0 && <div className="faint" style={{ fontSize: 12, padding: 8 }}>Empty directory.</div>}
          </div>
        </div>

        <div className="files-editor">
          {openFile ? (
            <>
              <div className="files-editor-head">
                <span className="mono" style={{ fontSize: 11, overflow: "hidden", textOverflow: "ellipsis" }}>{openFile}</span>
                <span style={{ flex: 1 }} />
                {saved && <span className="mono faint" style={{ fontSize: 10 }}>saved</span>}
                <button className="primary" onClick={save} disabled={!dirty}>Save</button>
              </div>
              <textarea
                className="files-textarea mono"
                value={content}
                onChange={(e) => {
                  setContent(e.target.value);
                  setDirty(true);
                }}
                spellCheck={false}
              />
            </>
          ) : (
            <div className="faint" style={{ fontSize: 12.5 }}>
              Pick a file on the left to view or edit it.
            </div>
          )}

          <div className="git-panel">
            <div style={{ display: "flex", gap: 6, marginBottom: 8 }}>
              <input
                value={gitRepo}
                onChange={(e) => setGitRepo(e.target.value)}
                placeholder="Repository path"
              />
              <button onClick={() => runGit("status")}>Status</button>
              <button onClick={() => runGit("diff")}>Diff</button>
              <button onClick={() => runGit("log")}>Log</button>
            </div>
            {gitOutput && <pre className="git-output mono">{gitOutput}</pre>}
          </div>
        </div>
      </div>
    </div>
  );
}
