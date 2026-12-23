import { useEffect, useState } from "react";
import { I, Ico } from "../components/Ico";
import { Toasts } from "../components/Toasts";
import { on } from "../ipc/events";
import type { State } from "../ipc/types";
import { useTheme } from "../lib/useTheme";
import Setup from "../setup/Setup";
import { useAppState } from "../store/appState";
import Apps from "../views/Apps";
import Home from "../views/home/Home";
import Proxies from "../views/Proxies";
import Settings from "../views/Settings";
import Sites from "../views/Sites";
import { Titlebar, type Tab } from "./Titlebar";
import { useSetupWizard } from "./useSetupWizard";

function Page({ tab, st, go, openSetup }: { tab: Tab; st: State; go: (tab: Tab) => void; openSetup: () => void }) {
    switch (tab) {
        case "home": return <Home st={st} go={go} openSetup={openSetup} />;
        case "proxies": return <Proxies st={st} />;
        case "apps": return <Apps st={st} />;
        case "sites": return <Sites st={st} />;
        case "settings": return <Settings st={st} openSetup={openSetup} />;
    }
}

export default function App() {
    const st = useAppState();
    useTheme(st?.theme);
    const [tab, setTab] = useState<Tab>("home");
    const [update, setUpdate] = useState<string | null>(null);
    useEffect(() => on("update", (u) => setUpdate(u.version)), []);
    const setup = useSetupWizard(st);
    const closeSetup = () => {
        setTab("home");
        setup.close();
    };

    return (
        <div className="win">
            <Titlebar nav={st && !setup.inSetup ? { tab, go: setTab } : null} inSetup={setup.inSetup} update={update} />
            {st?.relayError && <div className="callout" role="alert"><Ico d={I.alert} />{st.relayError.replace(/\.$/, "")}. Проверьте настройки сети.</div>}
            {!st ? null
                : setup.inSetup ? <Setup st={st} onClose={closeSetup} />
                : <Page tab={tab} st={st} go={setTab} openSetup={setup.open} />}
            <Toasts />
        </div>
    );
}
