import { bytes, count, number, words } from "../format";
import { describe } from "../graph/model";
import { reveal, show, useWorkspace } from "../state/workspace";

export function Overview() {
  const overview = useWorkspace((s) => s.overview);
  if (!overview) return null;
  const { summary } = overview;
  if (summary.source_files === 0) {
    return (
      <div className="page">
        <h1>{overview.name}</h1>
        <p>
          No supported source files were found among {count(summary.total_files, "file")}. CodeAtlas analyzes
          TypeScript, JavaScript, Python, and Rust. Check the exclusions in Settings if you expected some.
        </p>
      </div>
    );
  }
  const totalLines = Math.max(1, summary.languages.reduce((sum, l) => sum + l.code_lines, 0));
  const facts: [string, string][] = [
    ["Source files", `${number.format(summary.source_files)} of ${number.format(summary.total_files)}`],
    ["Lines of code", number.format(summary.code_lines)],
    ["Size", bytes(summary.total_bytes)],
    ["Symbols", number.format(summary.symbols)],
    ["File dependencies", number.format(summary.file_dependencies)],
    ["Symbol relationships", number.format(summary.symbol_dependencies)],
  ];
  const problems = (["error", "warning", "info"] as const).map((s) => [s, summary.diagnostics[s] ?? 0] as const);
  return (
    <div className="page">
      <h1>{overview.name}</h1>
      <p className="muted">
        {overview.root}. {count(overview.parsed_files, "file")} parsed, {number.format(overview.cached_files)} from
        cache.{overview.config_file && ` Configured by ${overview.config_file}.`}
      </p>
      <dl className="figures">
        {facts.map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <div className="columns">
        <section>
          <h2>Languages</h2>
          <table>
            <thead>
              <tr>
                <th>Language</th>
                <th className="num">Files</th>
                <th className="num">Lines</th>
                <th className="num">Share</th>
              </tr>
            </thead>
            <tbody>
              {summary.languages.map((l) => (
                <tr key={l.language}>
                  <td>{l.label}</td>
                  <td className="num">{number.format(l.files)}</td>
                  <td className="num">{number.format(l.code_lines)}</td>
                  <td className="num">{((l.code_lines / totalLines) * 100).toFixed(1)}%</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
        <section>
          <h2>Findings</h2>
          <table>
            <tbody>
              <tr>
                <td>Circular dependency groups</td>
                <td className="num">{summary.cycles}</td>
              </tr>
              {problems.map(([severity, n]) => (
                <tr key={severity}>
                  <td>
                    <span className={`severity severity-${severity}`}>{words(severity)}</span>
                  </td>
                  <td className="num">{n}</td>
                </tr>
              ))}
              <tr>
                <td>Files with syntax errors</td>
                <td className="num">{summary.files_with_syntax_errors}</td>
              </tr>
            </tbody>
          </table>
          <button type="button" onClick={() => show("diagnostics")}>
            Review diagnostics
          </button>
        </section>
        <section>
          <h2>Most connected files</h2>
          <table>
            <thead>
              <tr>
                <th>File</th>
                <th className="num">Dependents</th>
                <th className="num">Dependencies</th>
              </tr>
            </thead>
            <tbody>
              {overview.most_connected.map((row) => (
                <tr key={row.file}>
                  <td>
                    <button type="button" className="link-button" onClick={() => void reveal(row.file)}>
                      {row.file}
                    </button>
                  </td>
                  <td className="num">{row.fan_in}</td>
                  <td className="num">{row.fan_out}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
        <section>
          <h2>Most complex functions</h2>
          <table>
            <thead>
              <tr>
                <th>Function</th>
                <th className="num">Complexity</th>
                <th className="num">Lines</th>
              </tr>
            </thead>
            <tbody>
              {overview.most_complex.map((row) => (
                <tr key={row.id}>
                  <td>
                    <button
                      type="button"
                      className="link-button"
                      title={describe(row.id).context}
                      onClick={() => void reveal(row.id)}
                    >
                      {row.name}
                    </button>
                  </td>
                  <td className="num">{row.metrics.cyclomatic}</td>
                  <td className="num">{row.metrics.lines}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
        <section>
          <h2>How references were linked</h2>
          <table>
            <tbody>
              {(["resolved", "inferred", "ambiguous"] as const).map((r) => (
                <tr key={r}>
                  <td>{words(r)}</td>
                  <td className="num">{number.format(summary.resolutions[r] ?? 0)}</td>
                </tr>
              ))}
              {Object.entries(summary.unresolved).map(([reason, n]) => (
                <tr key={reason}>
                  <td className="muted">Not linked: {words(reason).toLowerCase()}</td>
                  <td className="num">{number.format(n ?? 0)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      </div>
    </div>
  );
}
