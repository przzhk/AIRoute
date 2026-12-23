import { I, Ico } from "./Ico";
import { Seg } from "./Seg";
import type { ProxyDraft, ProxyParts } from "./useProxyDraft";

function ManualFields({ draft: d }: { draft: ProxyDraft }) {
    const f = (k: keyof ProxyParts) => ({
        value: d.fields[k],
        onChange: (e: { target: { value: string } }) => d.setFields((x) => ({ ...x, [k]: e.target.value })),
    });
    return (
        <div className="pf-grid">
            <div className="field wide"><span>Тип</span>
                <Seg label="Тип прокси" value={d.fields.scheme} options={[["http", "HTTP"], ["https", "HTTPS"], ["socks5", "SOCKS5"]]}
                    onChange={(scheme) => d.setFields((x) => ({ ...x, scheme }))} /></div>
            <label className="field host"><span>Адрес</span><input className="input mono" autoFocus {...f("host")} placeholder="203.0.113.10" spellCheck={false} /></label>
            <label className="field port"><span>Порт</span><input className="input mono" inputMode="numeric" {...f("port")} placeholder="8080" /></label>
            <label className="field half"><span>Логин</span><input className="input mono" {...f("user")} autoComplete="off" spellCheck={false} /></label>
            <label className="field half"><span>Пароль</span><input className="input mono" type="password" {...f("pass")} autoComplete="off" /></label>
        </div>
    );
}

/** Что программа поняла из набранного, и переход к другому способу ввода. */
function DraftNote({ draft: d }: { draft: ProxyDraft }) {
    const hint = d.manual ? "Логин и пароль нужны не всегда" : "Подойдут HTTP, HTTPS, SOCKS5 и VLESS";
    return (
        <div className="pf-note">
            <span role="status" className={d.seen ? (d.seen.ok ? "good" : "bad") : ""}>{d.seen ? <><Ico d={d.seen.ok ? I.check : I.alert} />{d.seen.text}</> : hint}</span>
            <button type="button" className="link" onClick={() => d.setManual(!d.manual)}>{d.manual ? "Вставить одной строкой" : "Ввести по полям"}</button>
        </div>
    );
}

export function ProxyFields({ draft: d, autoFocus }: { draft: ProxyDraft; autoFocus?: boolean }) {
    return (
        <div className="pf">
            {d.manual ? <ManualFields draft={d} /> : (
                <label className="field"><span>Строка прокси или ссылка vless://</span>
                    <input className="input mono" autoFocus={autoFocus} value={d.line} onChange={(e) => d.setLine(e.target.value)}
                        placeholder="203.0.113.10:8080:login:password" spellCheck={false} autoComplete="off" /></label>
            )}
            <DraftNote draft={d} />
        </div>
    );
}
