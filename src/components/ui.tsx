import type { ReactNode } from "react";

interface Props {
  title: string;
  meta?: ReactNode;
  children: ReactNode;
}

export function Section({ title, meta, children }: Props) {
  return (
    <div className="settings-group">
      <div className="settings-group-head">
        <h2>{title}</h2>
        {meta && <span className="mono faint" style={{ fontSize: 10 }}>{meta}</span>}
      </div>
      <div className="settings-group-body">{children}</div>
    </div>
  );
}

export function Field({
  label,
  help,
  children,
}: {
  label: string;
  help?: string;
  children: ReactNode;
}) {
  return (
    <div className="field">
      <label>{label}</label>
      {children}
      {help && <div className="field-help">{help}</div>}
    </div>
  );
}

export function Notice({ kind = "info", children }: { kind?: "info" | "error" | "ok"; children: ReactNode }) {
  return <div className={`notice ${kind === "info" ? "" : kind}`}>{children}</div>;
}

export function Chip({ tone, children }: { tone?: "accent" | "sage" | "danger"; children: ReactNode }) {
  return <span className={`chip ${tone ?? ""}`}>{children}</span>;
}
