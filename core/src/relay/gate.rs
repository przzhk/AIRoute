//! Заслонка релея: пускать ли соединения с сервисами ИИ в прокси. Решает связь (core::link), релей только спрашивает.
//! Пока заслонка открыта, соединению это стоит одного атомарного чтения.

use crate::config::ProxyEntry;
use crate::hosts::{GROUPS, PRESETS};
use crate::route::{Route, Rules};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Сколько соединение ждёт решения, пока связь проверяется.
pub const HOLD: Duration = Duration::from_secs(5);
/// Насколько свежим должен быть ответ о стране, чтобы пустить новое соединение, мс. Открытое соединение страну выхода
/// сменить не может, поэтому утечь могут только новые: каждое либо застаёт свежий ответ, либо ждёт своего.
const FRESH: u64 = 250;
/// Сколько соединение ждёт ответа о стране.
const PROOF_WAIT: Duration = Duration::from_secs(8);
/// Прокси закрыл два соединения почти сразу или последнее из открытых: похоже на конец прокси, а не сайта, мс.
const TOGETHER: u64 = 300;
/// Сбои соединений обесценивают прежние ответы о стране не чаще, мс: иначе под градом сбоев ни один ответ не успел бы
/// пригодиться.
const DOUBT_AGAIN: u64 = 2_000;

/// Отличает прокси от прокси: правка адреса или пароля — уже другой.
pub(crate) fn identity(e: &ProxyEntry) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let p = &e.proxy;
    (&e.id, &p.scheme, &p.host, p.port, &p.user, &p.pass).hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GateState {
    /// Соединения идут в прокси.
    #[default]
    Open,
    /// Идёт проверка: новые ждут до `HOLD`, открытые туннели живут.
    Hold,
    /// Новые получают отказ сразу, открытые туннели закрываются.
    Shut,
}

impl GateState {
    fn from_u8(v: u8) -> GateState {
        match v {
            1 => GateState::Hold,
            2 => GateState::Shut,
            _ => GateState::Open,
        }
    }
}

/// Что релей сообщает связи.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Report {
    /// Соединение через прокси не открылось или оборвалось: пора проверить связь, не дожидаясь очереди.
    Failure,
    /// Новое соединение через этот прокси (`identity`) ждёт свежего ответа о стране.
    Unproven(u64),
    /// К сервисам ИИ снова пошли после долгой тишины.
    Traffic,
    /// Прокси открыл настоящее соединение за столько миллисекунд: это и есть задержка, пробовать отдельно незачем.
    Opened(u64),
}

/// Сколько после соединения считается, что сервисами ИИ пользуются.
pub const TRAFFIC: Duration = Duration::from_secs(300);

type Hook = Arc<dyn Fn(Report) + Send + Sync>;

#[derive(Clone, Copy)]
struct Position {
    state: GateState,
    /// Сколько раз заслонка закрывалась: туннель, открытый до закрытия, узнаёт о нём, даже если она уже снова открыта.
    shuts: u64,
}

/// Когда страну выхода спросили в последний раз и услышали «можно», мс от `born`.
#[derive(Clone, Copy, Default)]
struct Proof {
    since: u64,
    /// Вопросы, заданные раньше, уже ничего не доказывают: с тех пор что-то оборвалось или сменился прокси.
    floor: u64,
    /// О каком прокси речь (`identity`).
    of: u64,
}

pub struct Gate {
    fast: AtomicU8,
    position: watch::Sender<Position>,
    /// Когда последний раз проходило соединение с сервисом ИИ, мс от `born`; 0 — ни разу.
    used: AtomicU64,
    /// Когда последний раз что-то пришло от прокси по соединению с сервисом ИИ, мс от `born`; 0 — ни разу.
    heard: AtomicU64,
    /// Номер выбранного прокси: соединения, открытые через прежний, о новом ничего не говорят.
    route: AtomicU64,
    /// Открытые туннели к сервисам ИИ.
    open: AtomicUsize,
    /// Спрашивать ли страну перед новым соединением.
    strict: AtomicBool,
    proof: watch::Sender<Proof>,
    /// Когда прокси в последний раз сам закрыл соединение, мс от `born`.
    ended: AtomicU64,
    born: Instant,
    hook: Mutex<Option<Hook>>,
}

impl Default for Gate {
    fn default() -> Self {
        Gate {
            fast: AtomicU8::new(GateState::Open as u8),
            position: watch::Sender::new(Position { state: GateState::Open, shuts: 0 }),
            used: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            route: AtomicU64::new(0),
            open: AtomicUsize::new(0),
            strict: AtomicBool::new(false),
            proof: watch::Sender::new(Proof::default()),
            ended: AtomicU64::new(0),
            born: Instant::now(),
            hook: Mutex::new(None),
        }
    }
}

impl Gate {
    pub fn state(&self) -> GateState {
        GateState::from_u8(self.fast.load(Ordering::Acquire))
    }

    pub fn set(&self, state: GateState) {
        self.position.send_if_modified(|p| {
            if p.state == state {
                return false;
            }
            if state == GateState::Shut {
                p.shuts += 1;
            }
            p.state = state;
            // внутри замка канала: тот, кто увидел новое значение здесь, увидит его и в канале
            self.fast.store(state as u8, Ordering::Release);
            true
        });
    }

    /// Номер последнего закрытия: берётся до открытия туннеля и отдаётся в `closed`.
    pub fn mark(&self) -> u64 {
        self.position.borrow().shuts
    }

    /// true — можно идти в прокси. Пока идёт проверка, ждёт решения не дольше `hold`.
    pub async fn pass(&self, hold: Duration) -> bool {
        match self.state() {
            GateState::Open => true,
            GateState::Shut => false,
            GateState::Hold => {
                let mut rx = self.position.subscribe();
                let decided = tokio::time::timeout(hold, rx.wait_for(|p| p.state != GateState::Hold)).await;
                matches!(decided, Ok(Ok(p)) if p.state == GateState::Open)
            }
        }
    }

    /// Заканчивается, когда заслонка закрылась после отметки `mark`.
    pub async fn closed(&self, mark: u64) {
        let mut rx = self.position.subscribe();
        let _ = rx.wait_for(|p| p.shuts != mark).await;
    }

    /// Мс от создания, с единицы: ноль значит «ни разу».
    pub(crate) fn now(&self) -> u64 {
        self.born.elapsed().as_millis() as u64 + 1
    }

    /// Требовать ли перед новым соединением свежий ответ о стране.
    pub(crate) fn strict(&self, on: bool) {
        if self.strict.swap(on, Ordering::AcqRel) && !on {
            self.proof.send_modify(|_| {});
        }
    }

    /// Прокси подтвердил разрешённую страну; `since` — когда был задан вопрос, `good` — на сколько дольше обычного верить
    /// ответу, мс.
    pub(crate) fn prove(&self, since: u64, good: u64) {
        // будит ждущих и тогда, когда ответ им не подошёл: им нужен новый вопрос
        self.proof.send_modify(|p| {
            if since >= p.floor {
                p.since = p.since.max(since + good);
            }
        });
    }

    /// Прежние ответы о стране больше ничего не значат.
    pub(crate) fn unprove(&self) {
        let now = self.now();
        self.proof.send_modify(|p| (p.since, p.floor) = (0, now));
    }

    /// То же по сбою одного соединения.
    pub(crate) fn doubt(&self) {
        let now = self.now();
        self.proof.send_if_modified(|p| {
            let again = p.floor == 0 || now - p.floor >= DOUBT_AGAIN;
            if again {
                (p.since, p.floor) = (0, now);
            }
            again
        });
    }

    /// true — страна выхода прокси `of` только что подтверждена. Иначе просит связь спросить и ждёт ответа.
    pub(super) async fn proven(&self, of: u64) -> bool {
        let need = self.now().saturating_sub(FRESH).max(1);
        let mut proof = self.proof.subscribe();
        let mut position = self.position.subscribe();
        let answered = async {
            let mut ours = false;
            loop {
                let known = *proof.borrow_and_update();
                if !self.strict.load(Ordering::Acquire) || known.of == of && known.since >= need {
                    return true;
                }
                // выбран другой прокси: об этом больше не спросят (а вот новый релей может узнать раньше связи)
                if ours && known.of != of {
                    return false;
                }
                ours |= known.of == of;
                if position.borrow_and_update().state == GateState::Shut {
                    return false;
                }
                self.report(Report::Unproven(of));
                let alive = tokio::select! {
                    changed = proof.changed() => changed.is_ok(),
                    changed = position.changed() => changed.is_ok(),
                };
                if !alive {
                    return false;
                }
            }
        };
        tokio::time::timeout(PROOF_WAIT, answered).await.unwrap_or(false)
    }

    /// Прокси сам закрыл соединение. Сайты делают так постоянно, а вот несколько сразу или последнее из открытых —
    /// повод проверить прокси, не дожидаясь срока.
    pub(super) fn ended_by_proxy(&self) {
        let now = self.now();
        let before = self.ended.swap(now, Ordering::Relaxed);
        if self.open_tunnels() == 0 || before > 0 && now - before <= TOGETHER {
            self.report(Report::Failure);
        }
    }

    /// Прошло соединение с сервисом ИИ.
    pub(super) fn touch(&self) {
        let quiet = !self.used_within(TRAFFIC);
        self.used.store(self.born.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
        if quiet {
            self.report(Report::Traffic);
        }
    }

    /// Номер прокси для `received`: берётся до открытия соединения.
    pub(super) fn route(&self) -> u64 {
        self.route.load(Ordering::Relaxed)
    }

    /// Выбран другой прокси (`identity`).
    pub(crate) fn new_route(&self, of: u64) {
        self.route.fetch_add(1, Ordering::Relaxed);
        self.heard.store(0, Ordering::Relaxed);
        let now = self.now();
        self.proof.send_modify(|p| *p = Proof { since: 0, floor: now, of });
    }

    /// Прокси прислал данные по соединению, открытому при номере `route`: он жив.
    pub(super) fn received(&self, route: u64) {
        self.touch();
        if route == self.route() {
            self.heard.store(self.born.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
        }
    }

    /// Присылал ли прокси что-нибудь после этого момента.
    pub(crate) fn heard_since(&self, at: Instant) -> bool {
        self.heard.load(Ordering::Relaxed) > at.saturating_duration_since(self.born).as_millis() as u64 + 1
    }

    /// Сколько прошло с последних данных от прокси.
    pub fn heard_ago(&self) -> Option<Duration> {
        let at = self.heard.load(Ordering::Relaxed);
        (at > 0).then(|| Duration::from_millis((self.born.elapsed().as_millis() as u64 + 1).saturating_sub(at)))
    }

    /// Туннель к сервису ИИ открыт, пока жив возвращённый сторож.
    pub(super) fn hold_open(&self) -> Open<'_> {
        self.open.fetch_add(1, Ordering::Relaxed);
        Open(self)
    }

    pub fn open_tunnels(&self) -> usize {
        self.open.load(Ordering::Relaxed)
    }

    /// Были ли соединения с сервисами ИИ за последнее время `within`.
    pub fn used_within(&self, within: Duration) -> bool {
        let used = self.used.load(Ordering::Relaxed);
        used > 0 && (self.born.elapsed().as_millis() as u64 + 1).saturating_sub(used) <= within.as_millis() as u64
    }

    /// Подписка связи на то, что происходит с настоящими соединениями.
    pub fn on_report(&self, f: impl Fn(Report) + Send + Sync + 'static) {
        *crate::lock(&self.hook) = Some(Arc::new(f));
    }

    pub(super) fn report(&self, what: Report) {
        let hook = crate::lock(&self.hook).clone();
        if let Some(hook) = hook {
            hook(what);
        }
    }
}

/// Открытый туннель в счёте заслонки.
pub(super) struct Open<'a>(&'a Gate);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Ждёт ли адрес проверки страны: всё, что идёт через прокси по настройкам, и адреса программ из списка (основные
/// группы, Cursor и Grok) — даже выключенные: инструменты с прописанным прокси всё равно к ним ходят.
pub fn gated(rules: &Rules, host: &str) -> bool {
    if rules.of(host) == Some(Route::Proxy) {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let within = |domain: &&str| host.strip_suffix(*domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    GROUPS.iter().chain(PRESETS.iter().filter(|g| g.id == "cursor" || g.id == "grok")).any(|g| g.domains.iter().any(within))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn open_passes_shut_refuses_and_hold_waits_for_the_decision() {
        let gate = Arc::new(Gate::default());
        assert!(gate.pass(HOLD).await);
        gate.set(GateState::Shut);
        let t = Instant::now();
        assert!(!gate.pass(HOLD).await);
        assert!(t.elapsed() < Duration::from_millis(200));
        for (decision, passes) in [(GateState::Open, true), (GateState::Shut, false)] {
            gate.set(GateState::Hold);
            let waiter = tokio::spawn({
                let gate = gate.clone();
                async move { gate.pass(HOLD).await }
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(!waiter.is_finished(), "на удержании соединение ждёт");
            gate.set(decision);
            assert_eq!(waiter.await.unwrap(), passes, "{decision:?}");
        }
        gate.set(GateState::Hold);
        let t = Instant::now();
        assert!(!gate.pass(Duration::from_millis(100)).await, "не дождались решения — отказ");
        assert!(t.elapsed() >= Duration::from_millis(100));
    }

    #[tokio::test]
    async fn a_shut_is_seen_even_if_the_gate_opened_again_at_once() {
        let gate = Gate::default();
        let mark = gate.mark();
        gate.set(GateState::Hold);
        assert!(tokio::time::timeout(Duration::from_millis(50), gate.closed(mark)).await.is_err(), "удержание туннели не рвёт");
        gate.set(GateState::Shut);
        gate.set(GateState::Open);
        assert!(tokio::time::timeout(Duration::from_secs(1), gate.closed(mark)).await.is_ok());
    }

    /// Пустит ли заслонка соединение через прокси `of` прямо сейчас, без нового ответа.
    async fn proven_now(gate: &Gate, of: u64) -> bool {
        tokio::time::timeout(Duration::from_millis(20), gate.proven(of)).await.unwrap_or(false)
    }

    #[tokio::test]
    async fn only_a_fresh_answer_about_the_same_proxy_counts() {
        let gate = Gate::default();
        gate.strict(true);
        gate.new_route(1);
        assert!(!proven_now(&gate, 1).await);
        gate.prove(gate.now(), 0);
        assert!(proven_now(&gate, 1).await);
        assert!(!proven_now(&gate, 2).await, "страну спросили у другого прокси");
        gate.new_route(2);
        assert!(!proven_now(&gate, 2).await, "ответ прежнего прокси");
        gate.prove(gate.now(), 0);
        tokio::time::sleep(Duration::from_millis(FRESH + 50)).await;
        assert!(!proven_now(&gate, 2).await, "ответ устарел");
    }

    /// Службы промолчали, и прежней стране верят ещё полминуты; но вопрос был задан до сна или обрыва.
    #[tokio::test]
    async fn an_answer_asked_before_a_break_proves_nothing_however_long_it_is_good() {
        let gate = Gate::default();
        gate.strict(true);
        gate.new_route(1);
        let asked = gate.now();
        tokio::time::sleep(Duration::from_millis(10)).await;
        gate.unprove();
        gate.prove(asked, 30_000);
        assert!(!proven_now(&gate, 1).await);
        gate.prove(gate.now(), 30_000);
        tokio::time::sleep(Duration::from_millis(FRESH + 50)).await;
        assert!(proven_now(&gate, 1).await);
    }

    /// Сбои соединений идут градом: ответы между ними всё равно пригождаются.
    #[tokio::test]
    async fn a_storm_of_failures_does_not_spoil_every_answer() {
        let gate = Gate::default();
        gate.strict(true);
        gate.new_route(1);
        tokio::time::sleep(Duration::from_millis(DOUBT_AGAIN + 10)).await;
        gate.doubt();
        assert!(!proven_now(&gate, 1).await);
        for _ in 0..5 {
            let asked = gate.now();
            tokio::time::sleep(Duration::from_millis(5)).await;
            gate.doubt();
            gate.prove(asked, 0);
            assert!(proven_now(&gate, 1).await);
        }
    }

    #[test]
    fn usage_is_remembered_for_a_while() {
        let gate = Gate::default();
        assert!(!gate.used_within(Duration::from_secs(60)));
        gate.touch();
        assert!(gate.used_within(Duration::from_secs(60)));
    }

    #[test]
    fn ai_hosts_are_gated_even_when_their_switch_is_off() {
        let mut c = crate::config::Config::default();
        c.groups.insert("claude".into(), false);
        c.extra_domains = vec!["example.org".into()];
        let rules = Rules::new(&c);
        for host in ["api.anthropic.com", "claude.ai", "chatgpt.com", "api.openai.com.", "example.org", "a.example.org"] {
            assert!(gated(&rules, host), "{host}");
        }
        for host in ["github.com", "notanthropic.com", "127.0.0.1", "example.com"] {
            assert!(!gated(&rules, host), "{host}");
        }
    }

    /// Было: ждавший ответа о прокси, с которого уже ушли, восемь секунд вызывал вопрос за вопросом.
    #[tokio::test]
    async fn a_waiter_for_a_proxy_switched_away_is_refused_at_once() {
        let gate = Arc::new(Gate::default());
        gate.strict(true);
        gate.new_route(1);
        let waiter = tokio::spawn({
            let gate = gate.clone();
            async move { gate.proven(1).await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        gate.new_route(2);
        assert!(!tokio::time::timeout(Duration::from_secs(1), waiter).await.expect("сразу").unwrap());
    }
}
