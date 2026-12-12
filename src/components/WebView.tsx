import { useState } from "react";
import { api, type SearchResult, type PageData } from "../api";
import { Notice } from "./ui";

export function WebView() {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchResult[]>([]);
  const [page, setPage] = useState<PageData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [url, setUrl] = useState("");

  const doSearch = async () => {
    if (!query.trim()) return;
    setBusy(true);
    setError(null);
    try {
      setResults(await api.webSearch(query, 8));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const doFetch = async (target: string) => {
    if (!target.trim()) return;
    setBusy(true);
    setError(null);
    try {
      setPage(await api.webFetch(target));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="web-layout">
      <div className="web-col scroll">
        <div className="section-head" style={{ marginBottom: 6 }}>
          <div>
            <h2>Search</h2>
            <p>Uses the provider configured in Settings → Web.</p>
          </div>
        </div>
        <div style={{ display: "flex", gap: 6 }}>
          <input
            value={query}
            placeholder="Search the web…"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && doSearch()}
          />
          <button className="primary" onClick={doSearch} disabled={busy}>
            Go
          </button>
        </div>

        <div className="section-head" style={{ margin: "14px 0 6px" }}>
          <div>
            <h2>Scrape</h2>
            <p>Fetch and extract a page.</p>
          </div>
        </div>
        <div style={{ display: "flex", gap: 6 }}>
          <input
            value={url}
            placeholder="https://…"
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && doFetch(url)}
          />
          <button onClick={() => doFetch(url)} disabled={busy}>
            Fetch
          </button>
        </div>

        {error && (
          <div style={{ marginTop: 10 }}>
            <Notice kind="error">{error}</Notice>
          </div>
        )}

        <div style={{ marginTop: 10, display: "flex", flexDirection: "column", gap: 8 }}>
          {results.map((r) => (
            <div key={r.url} className="result-item" onClick={() => { setUrl(r.url); doFetch(r.url); }}>
              <div className="title">{r.title || "(untitled)"}</div>
              <div className="url">{r.url}</div>
              {r.snippet && <div className="snippet">{r.snippet}</div>}
            </div>
          ))}
        </div>
      </div>

      <div className="web-col">
        <div className="section-head" style={{ marginBottom: 0 }}>
          <div>
            <h2>{page ? page.title || "Page" : "Preview"}</h2>
            <p className="mono" style={{ fontSize: 10.5 }}>
              {page ? `${page.status} · ${page.finalUrl}` : "Fetch a page to inspect extracted content."}
            </p>
          </div>
        </div>
        <div className="page-preview">
          {page ? (
            <>
              {page.truncated && <Notice>Content was truncated at the configured byte limit.</Notice>}
              {Object.keys(page.meta).length > 0 && (
                <div style={{ marginBottom: 12, display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {Object.entries(page.meta).slice(0, 8).map(([k, v]) => (
                    <span key={k} className="chip" title={v}>{k}</span>
                  ))}
                </div>
              )}
              {page.tables.length > 0 && (
                <>
                  <div className="mono faint" style={{ fontSize: 10, marginBottom: 4 }}>TABLES · {page.tables.length}</div>
                  {page.tables.slice(0, 2).map((t, i) => (
                    <table key={i} style={{ borderCollapse: "collapse", fontSize: 11.5, marginBottom: 12 }}>
                      <tbody>
                        {t.slice(0, 6).map((row, ri) => (
                          <tr key={ri}>
                            {row.map((cell, ci) => (
                              <td key={ci} style={{ border: "1px solid var(--line)", padding: "3px 7px" }}>{cell}</td>
                            ))}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  ))}
                </>
              )}
              <div className="mono faint" style={{ fontSize: 10, marginBottom: 4 }}>MARKDOWN EXTRACT</div>
              <pre>{page.markdown.slice(0, 20000)}</pre>
              {page.links.length > 0 && (
                <>
                  <div className="mono faint" style={{ fontSize: 10, margin: "14px 0 4px" }}>LINKS · {page.links.length}</div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
                    {page.links.slice(0, 40).map((l, i) => (
                      <a
                        key={i}
                        href={l.href}
                        onClick={(e) => { e.preventDefault(); setUrl(l.href); doFetch(l.href); }}
                        className="mono"
                        style={{ fontSize: 11, color: "var(--clay)", cursor: "pointer", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
                        title={l.href}
                      >
                        {l.text || l.href}
                      </a>
                    ))}
                  </div>
                </>
              )}
            </>
          ) : (
            <div className="faint" style={{ fontSize: 12.5 }}>
              Nothing loaded yet. Search or paste a URL on the left.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
