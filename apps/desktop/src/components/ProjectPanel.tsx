import { useEffect, useState } from "react";
import { useStore } from "../state/store";
import { baseName, comparisonLabel, formatBytes, reviewProgress, settingsTags } from "../state/project";

/** Project name, its comparisons and its report settings. */
export function ProjectPanel() {
  const project = useStore((s) => s.project);
  const current = useStore((s) => s.result?.comparison_id ?? null);
  const running = useStore((s) => s.phase === "running");
  const { selectComparison, removeComparison, editProject } = useStore.getState();
  const [name, setName] = useState(project?.name ?? "");
  // Removing reviewed work takes a second click (no blocking browser dialogs).
  const [armed, setArmed] = useState<string | null>(null);
  useEffect(() => setName(project?.name ?? ""), [project?.name]);
  if (!project) return null;
  const commitName = () => {
    if (name.trim() && name.trim() !== project.name) void editProject({ name: name.trim() });
    else setName(project.name);
  };
  return (
    <section className="project">
      <h3>Project</h3>
      <input
        className="project-name"
        dir="auto"
        aria-label="Project name"
        value={name}
        maxLength={200}
        onChange={(e) => setName(e.target.value)}
        onBlur={commitName}
        onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
      />
      <div className="meta" title={project.path ?? undefined}>
        {project.path ? baseName(project.path) : "Not saved yet"}
        {project.dirty && project.comparisons.length > 0 ? " · unsaved changes" : ""}
      </div>
      {project.comparisons.length > 0 ? (
        <ul className="comparisons" aria-label="Comparisons in this project">
          {project.comparisons.map((c) => {
            const { decided, total } = reviewProgress(c);
            const on = c.comparison_id === current;
            return (
              <li key={c.comparison_id} className={on ? "on" : ""}>
                <button className="cmp" disabled={running} aria-current={on} onClick={() => void selectComparison(c.comparison_id)} title={comparisonLabel(c)}>
                  <span className="cmp-label">{comparisonLabel(c)}</span>
                  <span className="cmp-meta">{total} change{total === 1 ? "" : "s"} · {decided}/{total} reviewed{settingsTags(c).map((t) => ` · ${t}`).join("")}</span>
                </button>
                <button
                  className={`btn ghost sm${armed === c.comparison_id ? " danger" : ""}`}
                  disabled={running}
                  aria-label={`Remove ${comparisonLabel(c)} from the project`}
                  title={armed === c.comparison_id ? "Click again to remove this comparison and its review decisions" : "Remove from project"}
                  onBlur={() => setArmed(null)}
                  onClick={() => {
                    if (decided > 0 && armed !== c.comparison_id) return setArmed(c.comparison_id);
                    setArmed(null);
                    void removeComparison(c.comparison_id);
                  }}
                >{armed === c.comparison_id ? "Remove?" : "×"}</button>
              </li>
            );
          })}
        </ul>
      ) : (
        <div className="muted small">Compare two drawings to add the first comparison.</div>
      )}
      {project.comparisons.length > 0 && (
        <details className="report-settings">
          <summary>Report settings</summary>
          <label className="field">
            Report author (printed on PDF and Excel reports)
            <input
              key={project.projectId}
              defaultValue={project.report.author}
              maxLength={80}
              onBlur={(e) => { if (e.target.value.trim() !== project.report.author) void editProject({ report: { ...project.report, author: e.target.value } }); }}
            />
          </label>
          <label className="field-inline">
            <input
              type="checkbox"
              checked={project.report.include_dismissed}
              onChange={(e) => void editProject({ report: { ...project.report, include_dismissed: e.target.checked } })}
            />
            Include dismissed changes in reports
          </label>
          <div className="muted small">Embedded drawings: {formatBytes(project.embeddedBytes)}</div>
        </details>
      )}
    </section>
  );
}
