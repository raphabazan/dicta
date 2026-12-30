import { useEffect, useState } from "react";
import { call } from "./desktop";
import { dateTime, duration, errorMessage, modelLabel } from "./format";
import { sessionBusy } from "./session";
import type { Dicta } from "./useDicta";

function RecordingPlayer({ app, entryId }: { app: Dicta; entryId: number }) {
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let disposed = false;
    let source = "";
    void call<ArrayBuffer>("history_audio", { entryId })
      .then((data) => {
        if (disposed) return;
        source = URL.createObjectURL(new Blob([data], { type: "audio/wav" }));
        setUrl(source);
      })
      .catch((reason) => { if (!disposed) setError(errorMessage(reason)); });
    return () => {
      disposed = true;
      if (source) URL.revokeObjectURL(source);
    };
  }, [entryId]);

  if (error) return <p className="notice" role="alert">{error}</p>;
  if (!url) return <p className="caption muted" role="status">Abrindo gravação…</p>;
  return (
    <div className="recording-player">
      <audio controls autoPlay src={url} aria-label="Gravação original"
        controlsList="nodownload" onError={() => setError("Não foi possível reproduzir o áudio.")} />
      <button
        disabled={app.pending.has("export-audio")}
        title="Salvar uma cópia em Downloads, fora da limpeza automática"
        onClick={() => void app.action("export-audio", async () => {
          const path = await call<string>("export_history_audio", { entryId });
          app.setMessage("Cópia salva em " + path);
        })}
      >
        {app.pending.has("export-audio") ? "Salvando…" : "Salvar WAV"}
      </button>
    </div>
  );
}

export function HistoryView({ app }: { app: Dicta }) {
  const [listening, setListening] = useState<number | null>(null);
  const busy = sessionBusy(app.session);
  useEffect(() => { if (busy) setListening(null); }, [busy]);
  return (
    <section className="page scroll-area">
      <div className="page-heading">
        <div>
          <h1>Histórico</h1>
          <p>Os áudios mais recentes dividem 200 MB com a fila. Salve uma cópia para guardar por mais tempo.</p>
        </div>
      </div>
      {!app.history.length ? (
        <p className="empty-state">Os ditados concluídos aparecerão aqui.</p>
      ) : (
        <div className="entry-list">
          {app.history.map((entry) => (
            <article className="history-entry" key={entry.id}>
              <div className="history-entry-heading">
                <div className="entry-meta">
                  <time>{dateTime(entry.timestamp)}</time>
                  <span>{modelLabel(entry.model)}</span>
                  {entry.mode === "partial" && <span>Prévia parcial</span>}
                  {Boolean(entry.duration_ms) && (
                    <span>{duration(entry.duration_ms!)}</span>
                  )}
                </div>
                <div className="history-actions">
                  {entry.has_audio && (
                    <button
                      type="button"
                      className="quiet recording-toggle"
                      disabled={busy}
                      aria-pressed={entry.id === listening}
                      aria-label={`${entry.id === listening ? "Fechar" : "Ouvir"} gravação de ${dateTime(entry.timestamp)}`}
                      title={busy ? "Conclua o ditado para ouvir" : "Gravação original"}
                      onClick={() => setListening(entry.id === listening ? null : entry.id)}
                    >
                      <svg viewBox="0 0 20 20" aria-hidden="true">
                        <path d="M2 8v4m4-8v12m4-14v16m4-13v10m4-7v4" />
                      </svg>
                      Áudio
                    </button>
                  )}
                  <button
                    type="button"
                    className="quiet entry-copy"
                    title={entry.mode === "partial" ? "Copiar prévia" : "Copiar texto completo"}
                    aria-label={`Copiar texto de ${dateTime(entry.timestamp)}`}
                    disabled={app.pending.has("copy")}
                    onClick={() => void app.copy(entry.text)}
                  >
                    <svg viewBox="0 0 24 24" fill="none" aria-hidden="true">
                      <rect x="8" y="8" width="12" height="12" rx="2" />
                      <path d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3" />
                    </svg>
                  </button>
                </div>
              </div>
              {entry.has_audio && listening === entry.id && !busy && (
                <RecordingPlayer app={app} entryId={entry.id} />
              )}
              <details className="text-entry">
                <summary>
                  <div className="entry-summary">
                    <p className="text-clamp">{entry.text}</p>
                  </div>
                  <span className="chevron" aria-hidden="true">
                    ⌄
                  </span>
                </summary>
                <div className="entry-expanded">
                  <p className="preserve-text">{entry.text}</p>
                  <button
                    disabled={app.pending.has("copy")}
                    onClick={() => void app.copy(entry.text)}
                  >
                    Copiar texto
                  </button>
                </div>
              </details>
            </article>
          ))}
        </div>
      )}
      {app.hasMore && (
        <button
          className="load-more"
          disabled={app.pending.has("history")}
          onClick={() => void app.loadMore()}
        >
          {app.pending.has("history") ? "Carregando…" : "Carregar anteriores"}
        </button>
      )}
    </section>
  );
}
export function QueueView({ app }: { app: Dicta }) {
  const busy = sessionBusy(app.session);
  const count = app.queue.length + app.recoveries.length;
  return (
    <section className="page scroll-area">
      <div className="page-heading">
        <div>
          <h1>Fila</h1>
          <p>
            {count
              ? `${count} ${count === 1 ? "item para retomar" : "itens para retomar"}. A fila e o histórico compartilham 200 MB de áudio. As gravações mais antigas são removidas primeiro. Os textos permanecem.`
              : "Tudo em dia. Nenhum item pendente."}
          </p>
        </div>
      </div>
      {!count && (
        <div className="empty-state">
          <span className="empty-check" aria-hidden="true">
            ✓
          </span>
          <p>
            Os áudios e comandos que precisarem de outra tentativa aparecem
            aqui.
          </p>
        </div>
      )}
      {app.recoveries.length > 0 && (
        <div className="entry-list">
          {app.recoveries.map((item) => (
            <article className="queue-entry" key={item.id}>
              <div className="entry-main">
                <div className="entry-meta">
                  <time>{dateTime(item.created_at)}</time>
                  <span>{duration(item.duration_ms)}</span>
                </div>
                <h2>Sessão preservada</h2>
                <p className="caption muted">
                  {item.status === "incomplete"
                    ? "A captura foi interrompida. Confira o texto ao retomar."
                    : "O áudio ou comando pode ser retomado."}
                </p>
              </div>
              <div className="row gap queue-actions">
                <button
                  disabled={busy || app.pending.has(item.id)}
                  onClick={() =>
                    void app.queueAction(item.id, "retry_session", {
                      id: item.id,
                    })
                  }
                >
                  {app.pending.has(item.id) ? "Retomando…" : "Retomar"}
                </button>
                <button
                  className="quiet danger-text"
                  disabled={busy || app.pending.has(item.id)}
                  onClick={() => {
                    if (
                      confirm(
                        "Descartar o áudio ou comando pendente desta sessão?",
                      )
                    )
                      void app.queueAction(item.id, "discard_session", {
                        id: item.id,
                      });
                  }}
                >
                  Descartar
                </button>
              </div>
            </article>
          ))}
        </div>
      )}
      {app.queue.length > 0 && (
        <div className="entry-list">
          {app.queue.map((item) => (
            <article className="queue-entry" key={item.id}>
              <div className="entry-main">
                <div className="entry-meta">
                  <time>{dateTime(item.created_at)}</time>
                  <span>{modelLabel(item.model)}</span>
                </div>
                <h2>
                  {item.audio_path ? "Áudio pendente" : "Comando pendente"}
                </h2>
                {item.prompt_text && (
                  <details className="inline-details">
                    <summary>Ver texto</summary>
                    <p className="preserve-text">{item.prompt_text}</p>
                  </details>
                )}
                {item.last_error && (
                  <p className="queue-error">{errorMessage(item.last_error)}</p>
                )}
                <p className="caption muted">
                  {item.auto_retry_disabled
                    ? "Aguardando tentativa manual"
                    : "Nova tentativa automática quando possível"}{" "}
                  · {item.retry_count}{" "}
                  {item.retry_count === 1 ? "tentativa" : "tentativas"}
                </p>
              </div>
              <div className="row gap queue-actions">
                <button
                  disabled={busy || app.pending.has(`queue:${item.id}`)}
                  onClick={() =>
                    void app.queueAction(
                      `queue:${item.id}`,
                      "retry_single_queue_item",
                      { id: item.id },
                    )
                  }
                >
                  Tentar novamente
                </button>
                {item.audio_path && (
                  <button
                    className="quiet"
                    onClick={() =>
                      void app.queueAction(
                        `audio:${item.id}`,
                        "play_queue_audio",
                        { audioPath: item.audio_path },
                      )
                    }
                  >
                    Ouvir
                  </button>
                )}
                <button
                  className="quiet danger-text"
                  disabled={busy || app.pending.has(`queue:${item.id}`)}
                  onClick={() => {
                    if (confirm("Excluir este item e o áudio pendente?"))
                      void app.queueAction(
                        `queue:${item.id}`,
                        "delete_single_queue_item",
                        { id: item.id },
                      );
                  }}
                >
                  Excluir
                </button>
              </div>
            </article>
          ))}
        </div>
      )}
      {busy && count > 0 && (
        <p className="caption muted">
          Conclua o ditado atual para retomar ou descartar sessões.
        </p>
      )}
    </section>
  );
}
