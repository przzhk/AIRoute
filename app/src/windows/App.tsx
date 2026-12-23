import { I, Ico } from "../components/Ico";
import { Toasts } from "../components/Toasts";
import type { State } from "../ipc/types";
import { useTheme } from "../lib/useTheme";
import Setup from "../setup/Setup";
import { useAppState } from "../store/appState";
import { useUpdate } from "../store/update";
import Apps from "../views/Apps";
import Home from "../views/home/Home";
import Proxies from "../views/Proxies";
import Settings from "../views/Settings";
import Sites from "../views/Sites";
import { Rail } from "./Rail";
import type { Tab } from "./sections";
import { Titlebar } from "./Titlebar";
import { useRail } from "./useRail";
import { useSection } from "./useSection";
import { useSetupWizard } from "./useSetupWizard";

function Page({ tab, st, go, openSetup }: { tab: Tab; st: State; go: (tab: Tab) => void; openSetup: () => void }) {
    switch (tab) {
        case "home": return <Home st={st} go={go} openSetup={openSetup} />;
        case "proxies": return <Proxies st={st} />;
        // пока две прежние страницы стоят одна под другой; их заменяет один раздел «Программы»
        case "apps": return <div className="page stack"><Apps st={st} /><Sites st={st} /></div>;
        case "settings": return <Settings st={st} openSetup={openSetup} />;
    }
}

export default function App() {
    const st = useAppState();
    useTheme(st?.theme);
    const update = useUpdate().found?.version ?? null;
    const setup = useSetupWizard(st);
    const rail = useRail();
    const nav = !!st && !setup.inSetup;
    const { tab, go, instant } = useSection(rail.stage, nav);
    const closeSetup = () => {
        go("home", false);
        setup.close();
    };

    return (
        <div className="win" data-rail={nav ? (rail.open ? "open" : "closed") : "none"}>
            {nav && <Rail tab={tab} go={go} instant={instant} open={rail.open} toggle={rail.toggle} update={update} />}
            <div className="frame">
                <Titlebar inSetup={setup.inSetup} />
                {st?.relayError && <div className="callout" role="alert"><Ico d={I.alert} />{st.relayError.replace(/\.$/, "")}. Проверьте настройки сети.</div>}
                <div className="stage" ref={rail.stage}>
                    {!st ? null
                        : setup.inSetup ? <Setup st={st} onClose={closeSetup} />
                        : <Page tab={tab} st={st} go={go} openSetup={setup.open} />}
                </div>
            </div>
            <Toasts />
        </div>
    );
}
