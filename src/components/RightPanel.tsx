import type { PlanStepState, PermissionRequest, ToolActivity } from "../api";

interface Props {
  open: boolean;
  steps: PlanStepState[];
  tools: ToolActivity[];
  permission: PermissionRequest | null;
  runState: string | null;
  model: string | null;
  browserThumb: string | null;
  terminalLine: string | null;
  paused: boolean;
  headed: boolean;
  onTogglePause: () => void;
  onToggleHeaded: () => void;
  onRespond: (approved: boolean) => void;
  onAbort: () => void;
}

export function RightPanel({
  open,
  steps,
  tools,
  permission,
  runState,
  model,
  browserThumb,
  terminalLine,
  paused,
  headed,
  onTogglePause,
  onToggleHeaded,
  onRespond,
  onAbort,
}: Props) {
  return (
    <>
      <aside className={`right-panel ${open ? "" : "collapsed"}`}>
        <div className="panel-section">
          <div className="panel-title">
            <span>Run state</span>
            <span className={`chip ${runState === "running" ? "accent" : runState === "error" ? "danger" : "sage"}`}>
              {runState ?? "idle"}
            </span>
          </div>
          {model && <div className="mono faint" style={{ fontSize: 11 }}>model · {model}</div>}
        </div>

        <div className="panel-section">
          <div className="panel-title">
            <span>Task steps</span>
            <span className="mono faint">{steps.length}</span>
          </div>
          {steps.length === 0 ? (
            <div className="faint" style={{ fontSize: 12 }}>No active plan.</div>
          ) : (
            steps.map((s) => (
              <div key={s.index} className={`step-row ${s.status}`}>
                <span className="step-idx">{String(s.index + 1).padStart(2, "0")}</span>
                <span className="step-title">{s.title}</span>
                <span className="step-dot" />
              </div>
            ))
          )}
        </div>

        <div className="panel-section">
          <div className="panel-title">
            <span>Tool activity</span>
            <span className="mono faint">{tools.length}</span>
          </div>
          {tools.length === 0 ? (
            <div className="faint" style={{ fontSize: 12 }}>No tool calls yet.</div>
          ) : (
            [...tools].reverse().slice(0, 12).map((t, i) => (
              <div key={i} className="step-row">
                <span className="step-idx">{t.phase === "done" ? "✓" : t.phase === "error" ? "✕" : "›"}</span>
                <span className="step-title">
                  <span className="mono" style={{ fontSize: 11.5 }}>{t.name}</span>
                </span>
                <span className="mono faint" style={{ fontSize: 9.5 }}>
                  {new Date(t.at).toLocaleTimeString()}
                </span>
              </div>
            ))
          )}
        </div>

        <div className="panel-section">
          <div className="panel-title">
            <span>Computer</span>
            <span className={`chip ${paused ? "danger" : "sage"}`}>{paused ? "paused" : "agent"}</span>
          </div>
          {browserThumb ? (
            <img className="computer-thumb" src={browserThumb} alt="browser" />
          ) : (
            <div className="computer-line">browser idle</div>
          )}
          <div className="computer-line" style={{ marginTop: 6, borderLeftColor: "var(--clay)" }}>
            {terminalLine ?? "terminal idle"}
          </div>
          <div className="computer-controls">
            <button onClick={onTogglePause}>{paused ? "Resume agent" : "Pause agent"}</button>
            <button onClick={onToggleHeaded}>{headed ? "Hide browser" : "Show browser"}</button>
          </div>
          <div className="field-help" style={{ marginTop: 6 }}>
            Pause to take over the browser yourself (CAPTCHAs, getting unstuck). Every
            terminal command asks for approval.
          </div>
        </div>

        <div className="panel-section">
          <div className="panel-title">
            <span>Safety</span>
          </div>
          <button className="danger" style={{ width: "100%" }} onClick={onAbort}>
            Abort current action
          </button>
          <div className="field-help" style={{ marginTop: 8 }}>
            Physical input requires approval. Abort cancels pending mouse/keyboard actions.
          </div>
        </div>
      </aside>

      {permission && (
        <div className="permission-backdrop">
          <div className="permission-card">
            <h2>Approve this action?</h2>
            <p className="faint" style={{ fontSize: 12.5, margin: 0 }}>
              The agent wants to control your computer.
            </p>
            <div className="permission-preview">{permission.preview}</div>
            <div className="permission-actions">
              <button onClick={() => onRespond(false)}>Deny</button>
              <button className="primary" onClick={() => onRespond(true)}>
                Allow once
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
