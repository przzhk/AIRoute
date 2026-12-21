import { useEffect, useState } from "react";
import { api } from "./api";
import { errText, I, Ico, Seg } from "./ui";

type Fields = { scheme: string; host: string; port: string; user: string; pass: string };
const EMPTY: Fields = { scheme: "http", host: "", port: "", user: "", pass: "" };
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

const join = (f: Fields) => {
  if (!f.host.trim() || !f.port.trim()) return "";
  const auth = f.user ? `${encodeURIComponent(f.user)}:${encodeURIComponent(f.pass)}@` : "";
  return `${f.scheme}://${auth}${f.host.trim()}:${f.port.trim()}`;
};

/** Черновик прокси: одной строкой или по полям. Разбирает и проверяет строку сама программа. */
export function useProxyDraft() {
  const [manual, setManual] = useState(false);
  const [line, setLine] = useState("");
  const [fields, setFields] = useState(EMPTY);
  const [seen, setSeen] = useState<{ raw: string; ok: boolean; text: string } | null>(null);
  const raw = manual ? join(fields) : line.trim();
  useEffect(() => {
    if (!raw) return setSeen(null);
    let live = true;
    const t = setTimeout(() => api.parse(raw)
      .then((p) => live && setSeen({ raw, ok: true, text: `Распознано: ${p.display}` }))
      .catch((e) => live && setSeen({ raw, ok: false, text: cap(errText(e)) })), 200);
    return () => { live = false; clearTimeout(t); };
  }, [raw]);
  const now = seen?.raw === raw ? seen : null;
  return { raw, manual, setManual, line, setLine, fields, setFields, seen: now, ok: !!now?.ok, reset: () => { setLine(""); setFields(EMPTY); } };
}

export function ProxyFields({ draft: d, autoFocus }: { draft: ReturnType<typeof useProxyDraft>; autoFocus?: boolean }) {
  const f = (k: keyof Fields) => ({ value: d.fields[k], onChange: (e: { target: { value: string } }) => d.setFields((x) => ({ ...x, [k]: e.target.value })) });
  return (
    <div className="pf">
      {d.manual ? (
        <div className="pf-grid">
          <div className="field wide"><span>Тип</span><Seg label="Тип прокси" value={d.fields.scheme} options={[["http", "HTTP"], ["https", "HTTPS"], ["socks5", "SOCKS5"]]} onChange={(scheme) => d.setFields((x) => ({ ...x, scheme }))} /></div>
          <label className="field host"><span>Адрес</span><input className="input mono" autoFocus {...f("host")} placeholder="203.0.113.10" spellCheck={false} /></label>
          <label className="field port"><span>Порт</span><input className="input mono" inputMode="numeric" {...f("port")} placeholder="8080" /></label>
          <label className="field half"><span>Логин</span><input className="input mono" {...f("user")} autoComplete="off" spellCheck={false} /></label>
          <label className="field half"><span>Пароль</span><input className="input mono" type="password" {...f("pass")} autoComplete="off" /></label>
        </div>
      ) : (
        <label className="field"><span>Строка прокси или ссылка vless://</span>
          <input className="input mono" autoFocus={autoFocus} value={d.line} onChange={(e) => d.setLine(e.target.value)} placeholder="203.0.113.10:8080:login:password" spellCheck={false} autoComplete="off" /></label>
      )}
      <div className="pf-note">
        <span role="status" className={d.seen ? (d.seen.ok ? "good" : "bad") : ""}>{d.seen ? <><Ico d={d.seen.ok ? I.check : I.alert} />{d.seen.text}</> : d.manual ? "Логин и пароль нужны не всегда" : "Подойдут HTTP, HTTPS, SOCKS5 и VLESS"}</span>
        <button type="button" className="link" onClick={() => d.setManual(!d.manual)}>{d.manual ? "Вставить одной строкой" : "Ввести по полям"}</button>
      </div>
    </div>
  );
}
