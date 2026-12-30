import { historyEntries } from "../lib/history";

export function UpdateHistory({ filter, current }: { filter: string; current: string }) {
  const query = filter.trim().toLowerCase();
  const entries = historyEntries.filter(({ version, date, notes }) =>
    ("v" + version + " " + date + " " + notes).toLowerCase().includes(query)
  );
  return (
    <section className="release-list" aria-label="版本记录">
      <div className="release-count" role="status">
        {query ? `找到 ${entries.length} 个版本` : `共 ${entries.length} 个版本 · 由新到旧`}
      </div>
      {!entries.length && <p>没有匹配的记录，请尝试其他版本号或关键词。</p>}
      {entries.map(({ version, date, notes }) => (
        <article key={version} className="release-card">
          <header>
            <strong>v{version}</strong>
            {current === version && <span>当前版本</span>}
            <time dateTime={date}>{date}</time>
          </header>
          {notes.split(/\n\n+/).map((group, index) => {
            const [kind, ...lines] = group.split("\n");
            return (
              <div key={index} className="release-group">
                <b data-kind={kind}>{kind}</b>
                <ul>{lines.map((line, i) => <li key={i}>{line.replace(/^• /, "")}</li>)}</ul>
              </div>
            );
          })}
        </article>
      ))}
    </section>
  );
}
