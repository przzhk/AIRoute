//! Состояния связи. Здесь только решения: на входе то, что случилось, и текущее время, на выходе — что спросить,
//! что записать и что сказать человеку; заслонка и заморозка следуют из состояния. Ни сети, ни часов, ни Windows.

use super::country::{is_blocked, Verdict};
use super::{hunt_step, EventKind, LinkPhase, LinkView};
use crate::relay::GateState;
use std::collections::HashMap;
use std::time::Duration;

/// Все сроки, мс.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Проверка живости: пока к сервисам ИИ ходят (и после опасности), пока программа лишь запущена и без программ.
    /// Мёртвый прокси сам по себе ничего не выпускает (напрямую релей не ходит), поэтому в тишине можно реже. Первые
    /// два шага не чаще `dear`, где проба стоит целого соединения (`Dear`).
    pub live: i64,
    pub live_running: i64,
    pub live_idle: i64,
    pub dear: [i64; 2],
    /// Через сколько после последних настоящих данных спросить: поток, шедший секунду назад, мог и оборваться.
    pub quiet: i64,
    /// Взгляд на выход прокси: новое соединение, страна и адрес без TLS. Заодно видно, пускает ли прокси новые.
    pub glance: i64,
    pub glance_running: i64,
    pub glance_idle: i64,
    /// То же в запрещённой стране (программы заморожены и ждут): первую минуту, до десяти минут и дальше.
    pub glance_blocked: [i64; 3],
    /// Проверка страны там, где взгляд невозможен: пока к сервисам ИИ ходят, и пока программы лишь запущены. Без них по
    /// расписанию не спрашивают: только по событиям.
    pub geo_active: i64,
    pub geo_quiet: i64,
    /// Повтор, когда службы не назвали страну.
    pub geo_unknown: i64,
    /// После обрыва одного ответа «можно» мало: следующий — не раньше чем через этот срок, по новому соединению.
    pub confirm: i64,
    /// Сколько после смены сети и сна прощаются отказы: сеть должна успеть подняться.
    pub settle: i64,
    /// Проверка выбранного прокси, пока работает запасной, и сколько он должен отвечать без перебоев. Реже — когда
    /// программ ИИ нет или он выходит в запрещённой стране.
    pub home: i64,
    pub home_rarely: i64,
    pub home_steady: i64,
    /// Паузы между проверками запрещённой страны; последняя повторяется.
    pub blocked: [i64; 5],
    /// Паузы перед новым пустым соединением с прокси, когда прежние жили недолго; последняя повторяется. Прожившее
    /// `watch_long` начинает счёт заново.
    pub watch_again: [i64; 3],
    pub watch_long: i64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            live: 500,
            live_running: 5_000,
            live_idle: 30_000,
            dear: [3_000, 10_500],
            quiet: 250,
            glance: 5_000,
            glance_running: 15_000,
            glance_idle: 120_000,
            glance_blocked: [2_000, 5_000, 30_000],
            geo_active: 20_000,
            geo_quiet: 300_000,
            geo_unknown: 30_000,
            confirm: 1_500,
            settle: 500,
            home: 30_000,
            home_rarely: 300_000,
            home_steady: 60_000,
            blocked: [10_000, 20_000, 40_000, 60_000, 180_000],
            watch_again: [5_000, 15_000, 60_000],
            watch_long: 60_000,
        }
    }
}

/// Что выбрано в настройках.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    /// Главный выключатель включён и есть прокси.
    pub enabled: bool,
    pub protect: bool,
    pub freeze: bool,
    /// Отличает один прокси от другого: id и адрес.
    pub proxy: String,
    /// Есть запасные, и переход на них разрешён.
    pub backups: bool,
    /// Название выбранного прокси, пока работает запасной.
    pub home: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Setup(Setup),
    /// None — релей работает, Some — почему нет.
    Relay(Option<String>),
    /// Итог проверки живости (после второй, независимой пробы).
    Alive { epoch: u64, result: Result<(), String>, dear: Dear },
    /// Проба задумалась или отказала: идут следующие, новые соединения пока подождут.
    Doubt { epoch: u64 },
    /// Что показал взгляд на выход.
    Glance { epoch: u64, seen: Seen },
    /// Итог опроса о стране. `full` — спрашивали всех. `exits` — адреса выхода, названные службами ИИ.
    Geo { epoch: u64, full: bool, verdict: Verdict, exits: Vec<(String, String)> },
    /// Настоящее соединение через прокси не открылось.
    Suspicion,
    /// Прокси закрыл пустое соединение (`watching`): повод проверить живость, о стране это не говорит.
    Closed { epoch: u64 },
    /// Новое соединение с сервисом ИИ ждёт свежего ответа о стране.
    Unproven,
    /// Связь перешла на запасной: его название и страна, спрошенная через него.
    Switched { name: String, country: String },
    /// Поиск запасного с этим номером закончился.
    SearchOver { search: u64 },
    /// Как ответил выбранный прокси, пока работает запасной. `blocked` — ответил, но из запрещённой страны.
    Home { epoch: u64, ok: bool, blocked: bool },
    Network { up: bool },
    Suspend,
    Resume,
    Retry,
    /// Проверить сейчас (ручная проверка и автопроверка).
    Recheck,
    Release,
    /// Связь останавливали, и ответы на прежние вопросы пропали.
    Restart,
    /// Подошло время или изменилось то, как пользуются сервисами ИИ. `heard` — сколько мс назад настоящее
    /// соединение получило что-то от прокси.
    Tick { activity: Activity, heard: Option<i64> },
}

/// Когда проба стоит целого нового соединения: чаще прежнего её не повторять, чтобы трафика не стало больше.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Dear {
    #[default]
    Never,
    /// Прокси закрывает простаивающие соединения: только когда пробы редкие.
    Rare,
    /// Прокси не пускает на порт 80, держать открытым нечего.
    Always,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    Exit { country: String, ip: String },
    /// Туннель открылся, но страну так не узнать: остаётся расписание вопросов.
    Nothing,
    /// Новый туннель не открылся.
    Refused,
    /// Ответ не успел за срок: отказ это или канал забит, покажет следующий взгляд.
    Late,
}

/// Пользуются ли сейчас сервисами ИИ.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Activity {
    /// Программ ИИ нет, соединений не было.
    #[default]
    None,
    /// Программа запущена или соединение открыто.
    Running,
    /// За последние минуты через релей ходили к сервисам ИИ.
    Traffic,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// `hunt` — прокси молчал или сеть другая: искать живого, а не проверять, жив ли.
    Live { epoch: u64, hunt: Option<Hunt> },
    /// `full` — спросить всех.
    Geo { epoch: u64, full: bool },
    Glance { epoch: u64 },
    /// Прежние ответы о стране новым соединениям не годятся.
    Unprove,
    /// Найти рабочий запасной и перейти на него.
    Backups { search: u64 },
    CheckHome { epoch: u64 },
    ReturnHome,
    Event(EventKind, String),
    Notify(String, String),
}

/// Как искать ожившего прокси, мс: новая попытка раз в `every`, не дожидаясь прежних; отказы первых `forgive` ничего не
/// значат.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hunt {
    pub every: i64,
    pub forgive: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Told {
    Lost,
    Blocked,
}

/// Сколько должен длиться обрыв, чтобы говорить человеку: секундный перебой этого не стоит, а после сна сети
/// нужно время.
const TELL_AFTER: i64 = 2_000;
const TELL_AFTER_WAKE: i64 = 6_000;
/// Сколько верить, что компьютер засыпает, если он всё ещё работает и о пробуждении не сообщили.
const ASLEEP_AT_MOST: i64 = 60_000;
/// Об одном пробуждении извещают дважды (часы и Windows), но не позже чем через столько.
const SAME_WAKE: i64 = 10_000;
/// Пока попытки чаще этого, круги поиска идут подряд, без паузы между ними.
const HUNT_NONSTOP: i64 = 1_500;
/// Пробы мёртвого прокси идут часто, а поиск запасного — это опрос через каждый из них: не чаще.
const BACKUPS_AGAIN: i64 = 5_000;
/// Сколько раз подряд быстро переспрашивать промолчавшие службы.
const CONFIRM_SOON: u32 = 6;
/// Сколько ответов «можно» нужно после запрещённой страны.
const CONFIRMATIONS: u32 = 2;
/// У прокси с меняющимся выходом каждый ответ — лишь выборка.
const CONFIRMATIONS_ROTATING: u32 = 5;

/// От чего приходится отходить.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Danger {
    #[default]
    None,
    /// Прокси не отвечал или компьютер спал.
    Lost,
    /// Выход был в запрещённой стране.
    Blocked,
}

#[derive(Default)]
pub struct Machine {
    timing: Timing,
    setup: Setup,
    phase: LinkPhase,
    since: i64,
    reason: String,
    attempt: u32,
    /// Когда не ответила первая из этих попыток: от него паузы и уведомление.
    broke_at: Option<i64>,
    next_try_at: Option<i64>,
    lost_at: i64,
    /// Растёт, когда прежние ответы больше не годятся: другой прокси, другая сеть, сон.
    epoch: u64,
    relay_down: Option<String>,
    offline: bool,
    suspended: bool,
    /// Идёт первая проверка после сна: программы остаются замороженными до её конца.
    woke: bool,
    woke_at: i64,
    /// Сеть сменилась или только поднимается: прокси ищут, а не проверяют, жив ли он.
    settling: bool,
    released: bool,
    frozen: bool,
    doubt: bool,
    /// Взгляд увидел запрещённую страну: новые соединения ждут, пока её не подтвердят или не опровергнут службы.
    alarm: Option<String>,
    /// Сколько раз подряд взгляд ничего не показал. С двух он бесполезен: так страну не узнать или службы ему
    /// противоречат.
    unseen: u8,
    alive: bool,
    /// Службы промолчали, а жив ли прокси, ещё не известно.
    silent: bool,
    danger: Danger,
    /// Сколько ответов «можно» набрано после опасности и когда был последний.
    samples: u32,
    sample_at: i64,
    /// Сколько раз подряд после опасности службы промолчали.
    unanswered: u32,
    /// Адреса выхода по службам: если меняются без причины, прокси с ротацией.
    exits: HashMap<String, String>,
    rotating: bool,
    live_busy: bool,
    dear: Dear,
    /// Пустое соединение закрылось, пока шла проба: её ответ мог быть раньше.
    closed: bool,
    /// Подозрение пришло, пока шла проба: её «жив» мог быть раньше отказа.
    suspected: bool,
    geo_busy: bool,
    /// Номер идущего поиска запасного.
    searching: Option<u64>,
    searches: u64,
    backups_at: i64,
    home_busy: bool,
    next_live: Option<i64>,
    last_geo: i64,
    geo_at: Option<i64>,
    /// Вопрос о стране задан до смены выхода: его ответ не в счёт.
    geo_stale: bool,
    glance_busy: bool,
    next_glance: i64,
    /// Страна и адрес выхода, увиденные прошлым взглядом.
    glanced: (String, String),
    next_home: i64,
    home_streak: u32,
    home_first: i64,
    last_suspicion: i64,
    activity: Activity,
    /// Когда прокси в последний раз отвечал настоящему соединению.
    heard_at: Option<i64>,
    /// Последний ответ на саму пробу: по пробам строится график задержки.
    probed_at: i64,
    /// Страна выхода сейчас; пусто — не известна.
    country: String,
    /// Последняя подтверждённая страна каждого прокси.
    confirmed: HashMap<String, String>,
    told: Option<Told>,
    /// Связь падала: при восстановлении это стоит записать.
    broken: bool,
    jitter: u64,
}

impl Machine {
    /// `seed` — для разброса пауз между попытками; 0 — без разброса.
    pub fn new(timing: Timing, now: i64, seed: u64) -> Self {
        Machine { timing, since: now, jitter: seed, ..Default::default() }
    }

    pub fn phase(&self) -> LinkPhase {
        self.phase
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn country(&self) -> &str {
        &self.country
    }

    pub fn released(&self) -> bool {
        self.released
    }

    pub fn view(&self) -> LinkView {
        LinkView {
            phase: self.phase,
            since: self.since,
            reason: self.reason.clone(),
            // поиск без пауз: отсчитывать нечего
            next_try_at: self.next_try_at.filter(|&at| at > self.lost_at),
            on_backup: self.phase != LinkPhase::Off && self.setup.home.is_some(),
        }
    }

    pub fn guarding(&self) -> bool {
        self.setup.enabled && self.setup.protect
    }

    /// Пускать ли соединения с сервисами ИИ.
    pub fn gate(&self) -> GateState {
        use LinkPhase::*;
        if !self.guarding() {
            return GateState::Open;
        }
        if self.suspended {
            return GateState::Shut;
        }
        match self.phase {
            Off => GateState::Open,
            Starting | Checking => GateState::Hold,
            Online if self.doubt || self.alarm.is_some() => GateState::Hold,
            Online => GateState::Open,
            Reconnecting | Offline | Blocked => GateState::Shut,
        }
    }

    /// Должны ли программы быть заморожены.
    pub fn frozen(&self) -> bool {
        self.frozen
    }

    fn settle_frozen(&mut self) {
        use LinkPhase::*;
        let allowed = self.guarding() && self.setup.freeze && !self.released;
        self.frozen = allowed
            && match self.phase {
                Reconnecting | Offline | Blocked => true,
                // пока проверяем, всё остаётся как было; после сна — замороженным
                Checking => self.woke || self.frozen,
                Starting => self.frozen,
                // связь уже открыта, а замороженные ждут подтверждения
                Online => self.frozen && self.danger != Danger::None,
                Off => false,
            };
    }

    /// Можно ли сейчас что-то спрашивать.
    fn able(&self) -> bool {
        self.phase != LinkPhase::Off && !self.suspended && self.relay_down.is_none()
    }

    /// Держать ли пустое соединение с прокси: пока всё спокойно и есть кому это важно. Номер — чтобы его конец не
    /// приписали другому прокси или другой сети.
    pub fn watching(&self) -> Option<u64> {
        (self.phase == LinkPhase::Online && self.activity != Activity::None).then_some(self.epoch)
    }

    /// Когда звать `Tick`, если раньше ничего не случится.
    pub fn deadline(&self) -> Option<i64> {
        use LinkPhase::*;
        // о пробуждении могут не известить: раз код выполняется, компьютер не спит
        if self.suspended && self.phase != Off {
            return Some(self.since + ASLEEP_AT_MOST);
        }
        if !self.able() {
            return None;
        }
        let waiting = |busy: bool, at: Option<i64>| at.filter(|_| !busy);
        let times = match self.phase {
            Online => [
                waiting(self.live_busy, self.next_live),
                waiting(self.geo_busy, Some(self.geo_due())),
                waiting(self.glance_busy || self.geo_busy || self.blind(), Some(self.next_glance)),
                waiting(self.home_busy || self.setup.home.is_none(), Some(self.next_home)),
            ],
            Starting | Checking => [waiting(self.live_busy, self.next_live), waiting(self.geo_busy, self.geo_at), None, None],
            Reconnecting | Offline => [waiting(self.live_busy, self.next_try_at), None, None, None],
            Blocked => [
                waiting(self.live_busy || self.geo_busy, self.next_try_at),
                waiting(self.glance_busy || self.geo_busy || self.blind(), Some(self.next_glance)),
                None,
                None,
            ],
            Off => [None; 4],
        };
        times.into_iter().flatten().min()
    }

    fn geo_due(&self) -> i64 {
        if let Some(at) = self.geo_at {
            return at;
        }
        match self.activity {
            Activity::Traffic if self.blind() => self.last_geo + self.timing.geo_active,
            Activity::Traffic | Activity::Running => self.last_geo + self.timing.geo_quiet,
            Activity::None => i64::MAX,
        }
    }

    pub fn step(&mut self, now: i64, input: Input) -> Vec<Do> {
        let mut out = vec![];
        match input {
            Input::Setup(setup) => self.setup_changed(now, setup, &mut out),
            Input::Relay(down) => self.relay(now, down, &mut out),
            Input::Alive { epoch, result, dear } if epoch == self.epoch => {
                self.live_busy = false;
                self.dear = dear;
                self.alive_result(now, result, &mut out);
            }
            Input::Doubt { epoch } if epoch == self.epoch => self.doubt = self.phase == LinkPhase::Online,
            Input::Glance { epoch, seen } if epoch == self.epoch => {
                self.glance_busy = false;
                self.next_glance = now + self.glance_pace(now);
                match self.phase {
                    LinkPhase::Online => self.glanced(now, seen, &mut out),
                    LinkPhase::Blocked => self.glanced_blocked(now, seen),
                    _ => {}
                }
            }
            Input::Geo { epoch, full, verdict, exits } if epoch == self.epoch => {
                self.geo_busy = false;
                self.note_exits(exits, &mut out);
                if std::mem::take(&mut self.geo_stale) && !matches!(verdict, Verdict::Blocked(_)) {
                    self.geo(true, &mut out);
                } else {
                    self.geo_result(now, full, verdict, &mut out);
                }
            }
            Input::SearchOver { search } => {
                if self.searching == Some(search) {
                    self.searching = None;
                }
            }
            Input::Home { epoch, ok, blocked } if epoch == self.epoch => {
                self.home_busy = false;
                self.home_result(now, ok, blocked, &mut out);
            }
            Input::Closed { epoch } if epoch == self.epoch => {
                if self.phase == LinkPhase::Online && self.able() {
                    self.closed = self.live_busy;
                    self.live(now, &mut out);
                    // прокси мог перезапуститься с другим выходом
                    self.next_glance = self.next_glance.min(now);
                }
            }
            // ответы прежнего прокси или прежней сети
            Input::Alive { .. } | Input::Doubt { .. } | Input::Geo { .. } | Input::Glance { .. } | Input::Home { .. } | Input::Closed { .. } => {}
            Input::Suspicion => {
                if self.phase == LinkPhase::Online && self.able() {
                    self.suspected |= self.live_busy;
                    if now - self.last_suspicion >= 1_000 {
                        // при идущей пробе секунду отсчитает та, что пойдёт следом
                        if !self.live_busy {
                            self.last_suspicion = now;
                        }
                        self.live(now, &mut out);
                        // заодно и страна, но не на каждый сбой одного сайта
                        if now - self.last_geo >= 10_000 {
                            self.geo(false, &mut out);
                        }
                    }
                }
            }
            Input::Unproven => {
                if self.phase == LinkPhase::Online && self.able() {
                    self.geo(false, &mut out);
                    // мёртвый прокси о стране промолчит не сразу, а на пробу откажет за миллисекунды
                    self.live(now, &mut out);
                }
            }
            Input::Switched { name, country } => {
                // это уведомление заменяет «не отвечает» и последующее «снова работает»
                self.told = None;
                self.confirmed.insert(self.setup.proxy.clone(), country);
                if self.setup.enabled {
                    out.push(Do::Event(EventKind::Switched, format!("Переключился на запасной прокси «{name}»")));
                    out.push(Do::Notify("Переключился на запасной прокси".into(), format!("Теперь работает «{name}».")));
                }
            }
            Input::Network { up } => self.network(now, up, &mut out),
            Input::Suspend => self.suspend(now),
            Input::Resume => self.resume(now, &mut out),
            Input::Retry => {
                if self.able() {
                    self.count_again();
                    self.check_now(now, &mut out);
                }
            }
            Input::Recheck => {
                if self.able() {
                    self.check_now(now, &mut out);
                }
            }
            Input::Release => match self.phase {
                LinkPhase::Off => {}
                // связь уже открыта, замороженные ждут ещё ответов: отпустить их, следующий обрыв заморозит снова
                LinkPhase::Online => (self.danger, self.samples) = (Danger::None, 0),
                _ => self.released = true,
            },
            Input::Restart => {
                // конец поиска, шедшего при остановке, сюда уже не придёт
                self.searching = None;
                if self.phase != LinkPhase::Off {
                    self.verify(now, "", false, &mut out);
                }
            }
            Input::Tick { activity, heard } => {
                self.activity = activity;
                self.heard_at = heard.map(|ago| now - ago);
                // программы появились: не ждать конца редкой паузы
                let soon = now + self.pace();
                self.next_live = self.next_live.map(|at| at.min(soon));
                self.next_glance = self.next_glance.min(now + self.glance_pace(now));
                self.due(now, &mut out);
            }
        }
        self.settle_frozen();
        out
    }

    fn enter(&mut self, now: i64, phase: LinkPhase, reason: impl Into<String>) {
        if self.phase != phase {
            self.phase = phase;
            self.since = now;
        }
        self.reason = reason.into();
        if !matches!(phase, LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked) {
            self.next_try_at = None;
        }
    }

    /// Неудачные попытки считаются заново: паузы снова короткие, и человеку говорят не сразу.
    fn count_again(&mut self) {
        self.attempt = 0;
        self.broke_at = None;
    }

    /// Прежние ответы и начатые проверки больше не считаются.
    fn forget(&mut self) {
        self.epoch += 1;
        self.live_busy = false;
        self.closed = false;
        self.suspected = false;
        (self.geo_busy, self.geo_stale) = (false, false);
        self.glance_busy = false;
        self.home_busy = false;
        self.alive = false;
        self.silent = false;
        self.doubt = false;
        self.alarm = None;
        self.glanced = Default::default();
        self.settling = false;
        self.samples = 0;
        self.unanswered = 0;
        self.see_again();
        // в другой сети или после сна новый адрес выхода ничего не значит
        self.exits.clear();
        self.next_live = None;
        self.geo_at = None;
        self.home_streak = 0;
    }

    /// Пауза до следующей проверки живости.
    fn pace(&self) -> i64 {
        let often = match self.activity {
            _ if self.danger != Danger::None => self.timing.live,
            Activity::Traffic => self.timing.live,
            Activity::Running => self.timing.live_running,
            Activity::None => return self.timing.live_idle,
        };
        match self.dear {
            Dear::Always if often == self.timing.live => often.max(self.timing.dear[0]),
            Dear::Rare if often == self.timing.live => often,
            Dear::Always | Dear::Rare => often.max(self.timing.dear[1]),
            Dear::Never => often,
        }
    }

    fn glance_pace(&self, now: i64) -> i64 {
        if self.phase == LinkPhase::Blocked {
            let [soon, later, seldom] = self.timing.glance_blocked;
            return match now - self.since {
                ..60_000 => soon,
                60_000..600_000 => later,
                _ => seldom,
            };
        }
        match self.activity {
            Activity::Traffic => self.timing.glance,
            Activity::Running => self.timing.glance_running,
            Activity::None => self.timing.glance_idle,
        }
    }

    /// Искать живого прокси, когда прежние ответы ничего не значат.
    fn hunt(&self, now: i64) -> Option<Hunt> {
        use LinkPhase::*;
        match self.phase {
            Reconnecting | Offline => Some(Hunt { every: self.hunt_step(now), forgive: i64::MAX }),
            Checking if self.settling => Some(Hunt { every: self.hunt_step(now), forgive: self.timing.settle }),
            _ => None,
        }
    }

    fn hunt_step(&self, now: i64) -> i64 {
        hunt_step(Duration::from_millis((now - self.broke_at.unwrap_or(now)).max(0) as u64)).as_millis() as i64
    }

    fn live(&mut self, now: i64, out: &mut Vec<Do>) {
        if !self.live_busy {
            self.live_busy = true;
            self.next_live = None;
            out.push(Do::Live { epoch: self.epoch, hunt: self.hunt(now) });
        }
    }

    fn geo(&mut self, full: bool, out: &mut Vec<Do>) {
        if !self.geo_busy {
            self.geo_busy = true;
            self.geo_at = None;
            out.push(Do::Geo { epoch: self.epoch, full });
        }
    }

    fn check_now(&mut self, now: i64, out: &mut Vec<Do>) {
        if self.next_try_at.is_some() {
            self.next_try_at = Some(now);
        }
        self.live(now, out);
        // пока прокси молчит, о стране спрашивать нечего
        if !matches!(self.phase, LinkPhase::Reconnecting | LinkPhase::Offline) {
            self.geo(true, out);
        }
    }

    /// Начать проверку заново.
    fn verify(&mut self, now: i64, reason: &str, settling: bool, out: &mut Vec<Do>) {
        self.forget();
        self.settling = settling;
        let phase = if matches!(self.phase, LinkPhase::Off | LinkPhase::Starting) { LinkPhase::Starting } else { LinkPhase::Checking };
        self.enter(now, phase, reason);
        if self.able() {
            self.live(now, out);
            // где прокси ещё надо найти, о стране спросит удачная проба, по тому же туннелю
            if self.hunt(now).is_none() {
                self.geo(true, out);
            }
        }
    }

    fn setup_changed(&mut self, now: i64, setup: Setup, out: &mut Vec<Do>) {
        let was = std::mem::replace(&mut self.setup, setup);
        if !self.setup.enabled {
            if self.phase != LinkPhase::Off {
                self.forget();
                self.enter(now, LinkPhase::Off, "");
                self.count_again();
                self.country.clear();
                (self.woke, self.released, self.broken, self.told) = (false, false, false, None);
                (self.danger, self.rotating) = (Danger::None, false);
            }
        } else if self.phase == LinkPhase::Off {
            self.count_again();
            self.verify(now, "", false, out);
        } else if was.proxy != self.setup.proxy {
            self.count_again();
            self.rotating = false;
            self.country.clear();
            self.unseen = 0;
            self.dear = Dear::Never;
            // поиск шёл ради прежнего прокси
            self.searching = None;
            self.verify(now, "Проверяю другой прокси", false, out);
        }
    }

    fn relay(&mut self, now: i64, down: Option<String>, out: &mut Vec<Do>) {
        let was_down = self.relay_down.is_some();
        self.relay_down = down;
        if self.phase == LinkPhase::Off {
            return;
        }
        if let Some(why) = self.relay_down.clone() {
            self.forget();
            self.enter(now, LinkPhase::Starting, format!("Локальный релей не работает, запускаю заново: {why}"));
        } else if was_down {
            self.verify(now, "", false, out);
        }
    }

    fn alive_result(&mut self, now: i64, result: Result<(), String>, out: &mut Vec<Do>) {
        use LinkPhase::*;
        self.doubt = false;
        let closed = std::mem::take(&mut self.closed);
        let suspected = std::mem::take(&mut self.suspected);
        match result {
            Ok(()) => {
                self.alive = true;
                // нашёлся: дальше его проверяют обычным порядком
                self.settling = false;
                self.probed_at = now;
                match self.phase {
                    Online if closed => self.live(now, out),
                    // ещё одна, но пробы по подозрениям — не чаще раза в секунду
                    Online if suspected => {
                        self.last_suspicion = now.max(self.last_suspicion.saturating_add(1_000));
                        self.next_live = Some(self.last_suspicion);
                    }
                    Online => self.next_live = Some(now + self.pace()),
                    Reconnecting | Offline => {
                        self.enter(now, Checking, "Прокси отвечает, проверяю страну");
                        self.next_live = Some(now + self.pace());
                        self.geo(true, out);
                    }
                    Checking | Starting => {
                        self.next_live = Some(now + self.pace());
                        if self.silent {
                            self.unknown(now, out);
                        } else if self.geo_at.is_none() {
                            self.geo(true, out);
                        }
                    }
                    Blocked | Off => {}
                }
            }
            Err(why) => self.lost(now, &why, out),
        }
    }

    /// Прокси не отвечает.
    fn lost(&mut self, now: i64, why: &str, out: &mut Vec<Do>) {
        if matches!(self.phase, LinkPhase::Off) {
            return;
        }
        let fresh = !matches!(self.phase, LinkPhase::Reconnecting | LinkPhase::Offline);
        // ответы, заказанные до обрыва (страна, выбранный прокси), больше не годятся
        self.epoch += 1;
        (self.geo_busy, self.geo_stale, self.glance_busy, self.home_busy) = (false, false, false, false);
        (self.geo_at, self.alarm) = (None, None);
        self.settling = false;
        self.danger = self.danger.max(Danger::Lost);
        (self.samples, self.unanswered) = (0, 0);
        self.exits.clear();
        self.see_again();
        self.attempt += 1;
        let broken_for = now - *self.broke_at.get_or_insert(now);
        self.alive = false;
        self.silent = false;
        let phase = if self.offline { LinkPhase::Offline } else { LinkPhase::Reconnecting };
        let reason = if self.offline { "Нет сети".to_string() } else { format!("Прокси не отвечает: {why}") };
        self.enter(now, phase, reason.clone());
        self.lost_at = now;
        self.next_try_at = Some(now + self.pause(now));
        if fresh {
            self.broken = true;
            out.push(Do::Event(EventKind::Lost, reason));
        }
        if broken_for >= if self.woke { TELL_AFTER_WAKE } else { TELL_AFTER } {
            self.tell_lost(out);
        }
        self.try_backups(now, out);
    }

    fn tell_lost(&mut self, out: &mut Vec<Do>) {
        if self.told == Some(Told::Lost) {
            return;
        }
        self.told = Some(Told::Lost);
        let title = if self.offline { "Нет сети" } else { "Прокси не отвечает" };
        let body = if self.setup.protect { "Сервисы ИИ закрыты, пока связь не вернётся." } else { "AIRoute пробует подключиться снова." };
        out.push(Do::Notify(title.into(), body.into()));
    }

    fn try_backups(&mut self, now: i64, out: &mut Vec<Do>) {
        let soon = self.attempt > 1 && now - self.backups_at < BACKUPS_AGAIN;
        if self.setup.backups && !self.offline && self.searching.is_none() && !soon {
            self.searches += 1;
            self.searching = Some(self.searches);
            self.backups_at = now;
            out.push(Do::Backups { search: self.searches });
        }
    }

    /// Нужен ли ещё запасной, найденный этим поиском: пока искали, прокси мог ожить, а человек — передумать.
    pub fn wants_backup(&self, search: u64) -> bool {
        use LinkPhase::*;
        let broken = matches!(self.phase, Reconnecting | Blocked) || self.phase == Checking && self.unanswered > 0;
        self.searching == Some(search) && self.setup.enabled && self.setup.backups && !self.suspended && broken
    }

    /// Пауза перед новым кругом поиска.
    fn pause(&mut self, now: i64) -> i64 {
        let step = self.hunt_step(now);
        if step < HUNT_NONSTOP {
            return 0;
        }
        if self.jitter == 0 {
            return step;
        }
        // xorshift: разброс ±10 %, чтобы попытки не шли строем
        self.jitter ^= self.jitter << 13;
        self.jitter ^= self.jitter >> 7;
        self.jitter ^= self.jitter << 17;
        step * (900 + (self.jitter % 201) as i64) / 1000
    }

    fn blind(&self) -> bool {
        self.unseen >= 2
    }

    /// Взгляды могли остаться без ответа из-за самого сбоя. Тех, кто спорил со службами, это не касается.
    fn see_again(&mut self) {
        if self.unseen < u8::MAX {
            self.unseen = 0;
        }
    }

    /// Взгляд никем не заверен, поэтому только тревожит: «можно» скажут службы.
    fn glanced(&mut self, now: i64, seen: Seen, out: &mut Vec<Do>) {
        let (country, ip) = match seen {
            Seen::Exit { country, ip } => (country, ip),
            Seen::Nothing => return self.unseen = self.unseen.max(self.unseen.saturating_add(1).min(2)),
            Seen::Refused => return self.live(now, out),
            Seen::Late => {
                self.next_glance = now + self.timing.confirm;
                return self.live(now, out);
            }
        };
        if self.blind() || self.rotating {
            return;
        }
        self.unseen = 0;
        let (_, before) = std::mem::replace(&mut self.glanced, (country.clone(), ip.clone()));
        let moved = !before.is_empty() && before != ip && before.contains(':') == ip.contains(':');
        if is_blocked(&country) {
            self.alarm = Some(country);
        } else if !moved {
            return;
        }
        out.push(Do::Unprove);
        // идущий вопрос мог быть задан ещё прежнему выходу
        self.geo_stale = self.geo_busy;
        self.geo(true, out);
    }

    /// Выход стал другим и, похоже, годится: спросить службы сейчас, а не к сроку. О том же выходе — один раз.
    fn glanced_blocked(&mut self, now: i64, seen: Seen) {
        let Seen::Exit { country, ip } = seen else { return };
        let fits = !is_blocked(&country);
        let exit = (country, ip);
        if fits && self.glanced != exit {
            self.next_try_at = self.next_try_at.map(|at| at.min(now));
        }
        self.glanced = exit;
    }

    fn geo_result(&mut self, now: i64, full: bool, verdict: Verdict, out: &mut Vec<Do>) {
        if self.phase == LinkPhase::Off {
            return;
        }
        self.last_geo = now;
        self.next_glance = self.next_glance.max(now + self.glance_pace(now));
        match verdict {
            Verdict::Allowed(country) => {
                // службам верить больше, чем взгляду, а раз они расходятся, дальше спрашивать только их
                if self.alarm.take().is_some() {
                    self.unseen = u8::MAX;
                }
                self.sample(now, country, out);
            }
            Verdict::Blocked(country) => self.blocked(now, country, out),
            // дешёвый вопрос остался без ответа: спросить всех
            Verdict::Silent if !full => self.geo(true, out),
            Verdict::Silent if self.phase == LinkPhase::Blocked => self.blocked(now, self.country.clone(), out),
            Verdict::Silent if self.alarm.is_some() => {
                let country = self.alarm.take().unwrap_or_default();
                self.blocked(now, country, out);
            }
            Verdict::Silent => {
                self.silent = true;
                if self.phase == LinkPhase::Online || self.alive {
                    self.unknown(now, out);
                }
            }
        }
    }

    /// Ответ «можно». В спокойное время и после молчавшего прокси или сна его достаточно. После запрещённой страны и у
    /// прокси с ротацией нужны ещё: у первой заслонка открывается только по последнему, у вторых замороженные ждут его.
    fn sample(&mut self, now: i64, country: String, out: &mut Vec<Do>) {
        self.unanswered = 0;
        if self.danger != Danger::None {
            if self.samples == 0 || now - self.sample_at >= self.timing.confirm {
                self.samples += 1;
                self.sample_at = now;
            }
            let needed = match self.danger {
                _ if self.rotating => CONFIRMATIONS_ROTATING,
                Danger::Blocked => CONFIRMATIONS,
                _ => 1,
            };
            if self.samples < needed {
                let again = self.sample_at + self.timing.confirm;
                if self.danger == Danger::Blocked {
                    self.country = country;
                    self.reason = "Страна снова подходит, проверяю ещё раз".into();
                    if self.phase == LinkPhase::Blocked {
                        self.next_try_at = Some(again);
                    } else {
                        self.geo_at = Some(again);
                    }
                } else {
                    self.allowed(now, country, out);
                    self.geo_at = Some(again);
                }
                return;
            }
            (self.danger, self.samples) = (Danger::None, 0);
        }
        self.allowed(now, country, out);
    }

    /// Выход сменился, хотя ничего не менялось: прокси с ротацией.
    fn note_exits(&mut self, exits: Vec<(String, String)>, out: &mut Vec<Do>) {
        for (service, ip) in exits {
            let before = self.exits.insert(service, ip.clone());
            // IPv4 и IPv6 одного выхода — не смена
            if before.is_some_and(|old| old != ip && old.contains(':') == ip.contains(':')) && !self.rotating {
                self.rotating = true;
                out.push(Do::Notify("Адрес выхода прокси меняется".into(), "Похоже, прокси с ротацией: страну выхода AIRoute может проверять только выборочно.".into()));
            }
        }
    }

    /// Службы молчат, а прокси открывает туннели. В спокойное время верим последней подтверждённой стране этого
    /// прокси; после опасности молчание ничего не открывает: ждём ответа.
    fn unknown(&mut self, now: i64, out: &mut Vec<Do>) {
        self.silent = false;
        if self.danger != Danger::None && self.phase != LinkPhase::Online {
            self.unanswered += 1;
            self.reason = "Прокси отвечает, но службы не называют страну выхода".into();
            self.geo_at = Some(now + if self.unanswered < CONFIRM_SOON { self.timing.confirm } else { self.timing.geo_unknown });
            if self.unanswered > 1 {
                self.try_backups(now, out);
            }
            return;
        }
        if self.danger != Danger::None {
            self.geo_at = Some(now + self.timing.geo_unknown);
            return;
        }
        match self.confirmed.get(&self.setup.proxy).cloned() {
            Some(country) if is_blocked(&country) => self.blocked(now, country, out),
            Some(country) => self.allowed(now, country, out),
            None => {
                self.country.clear();
                self.online(now, "Прокси работает, но службы не назвали страну выхода".into(), out);
                self.geo_at = Some(now + self.timing.geo_unknown);
            }
        }
    }

    fn allowed(&mut self, now: i64, country: String, out: &mut Vec<Do>) {
        let before = std::mem::replace(&mut self.country, country.clone());
        self.confirmed.insert(self.setup.proxy.clone(), country.clone());
        if self.phase == LinkPhase::Online && !before.is_empty() && before != country {
            out.push(Do::Notify("Сменилась страна прокси".into(), format!("Было {before}, стало {country}.")));
        }
        self.online(now, String::new(), out);
    }

    fn online(&mut self, now: i64, warning: String, out: &mut Vec<Do>) {
        let entered = self.phase != LinkPhase::Online;
        let warning = if warning.is_empty() && self.rotating { "Адрес выхода меняется: страна проверяется выборочно".into() } else { warning };
        self.enter(now, LinkPhase::Online, warning);
        self.alive = true;
        if !entered {
            return;
        }
        self.count_again();
        (self.woke, self.released, self.doubt) = (false, false, false);
        self.next_live = Some(now + self.pace());
        self.next_home = now;
        self.next_glance = now + self.glance_pace(now);
        // поиск запасного больше не нужен
        self.searching = None;
        if std::mem::take(&mut self.broken) {
            let place = if self.country.is_empty() { String::new() } else { format!(", страна {}", self.country) };
            out.push(Do::Event(EventKind::Back, format!("Связь восстановлена{place}")));
        }
        if self.told.take().is_some() {
            let body = if self.country.is_empty() { "Связь восстановлена.".to_string() } else { format!("Страна IP: {}", self.country) };
            out.push(Do::Notify("Прокси снова работает".into(), body));
        }
    }

    fn blocked(&mut self, now: i64, country: String, out: &mut Vec<Do>) {
        let fresh = self.phase != LinkPhase::Blocked;
        if fresh {
            // счёт пауз свой, не тот, что у молчавшего прокси
            self.count_again();
        }
        self.confirmed.insert(self.setup.proxy.clone(), country.clone());
        self.country = country.clone();
        (self.doubt, self.alarm) = (false, None);
        self.woke = false;
        self.danger = Danger::Blocked;
        (self.samples, self.unanswered) = (0, 0);
        self.attempt += 1;
        let reason = format!("Прокси выходит в стране {country}: Claude, ChatGPT и Google там не работают");
        self.enter(now, LinkPhase::Blocked, reason.clone());
        if fresh {
            self.glanced = Default::default();
            self.next_glance = now + self.glance_pace(now);
        }
        let step = (self.attempt as usize).clamp(1, self.timing.blocked.len()) - 1;
        self.next_try_at = Some(now + self.timing.blocked[step]);
        if fresh {
            self.broken = true;
            out.push(Do::Event(EventKind::Blocked, reason));
        }
        if self.told != Some(Told::Blocked) {
            self.told = Some(Told::Blocked);
            let tail = if self.setup.protect { " Сервисы ИИ закрыты." } else { "" };
            out.push(Do::Notify("Страна прокси не подходит".into(), format!("{country}: Claude, ChatGPT и Google там не работают.{tail}")));
        }
        // паузы после первых раз длинные, так что поиск запасного на каждой не накладен
        self.try_backups(now, out);
    }

    fn home_result(&mut self, now: i64, ok: bool, blocked: bool, out: &mut Vec<Do>) {
        let rarely = blocked || (self.activity == Activity::None && !ok);
        self.next_home = now + if rarely { self.timing.home_rarely } else { self.timing.home };
        if !ok {
            self.home_streak = 0;
            return;
        }
        if self.home_streak == 0 {
            self.home_first = now;
        }
        self.home_streak += 1;
        if let Some(name) = self.setup.home.clone() {
            if self.home_streak >= 3 && now - self.home_first >= self.timing.home_steady {
                self.home_streak = 0;
                out.push(Do::Event(EventKind::Returned, format!("Вернулся на прокси «{name}»")));
                out.push(Do::ReturnHome);
            }
        }
    }

    fn network(&mut self, now: i64, up: bool, out: &mut Vec<Do>) {
        self.offline = !up;
        if self.phase == LinkPhase::Off || self.suspended {
            return;
        }
        // Windows присылает несколько извещений подряд: запись в журнале одна
        if up && self.phase != LinkPhase::Checking {
            out.push(Do::Event(EventKind::Network, "Сменилась сеть, проверяю связь".into()));
        }
        self.count_again();
        // прокси в своей сети может отвечать и без пути наружу: решает проверка, без него она не займёт и мига
        self.verify(now, if up { "Сменилась сеть, проверяю связь" } else { "Нет пути в сеть, проверяю связь" }, up, out);
    }

    fn suspend(&mut self, now: i64) {
        self.suspended = true;
        if self.phase == LinkPhase::Off {
            return;
        }
        self.forget();
        self.woke = true;
        self.danger = self.danger.max(Danger::Lost);
        self.enter(now, LinkPhase::Checking, "Компьютер засыпает");
        self.since = now;
    }

    fn resume(&mut self, now: i64, out: &mut Vec<Do>) {
        if !self.suspended && self.woke && now - self.woke_at < SAME_WAKE {
            return;
        }
        self.woke_at = now;
        self.suspended = false;
        if self.phase == LinkPhase::Off {
            return;
        }
        // о сне могли не известить: всё равно сначала проверка, потом программы
        self.woke = true;
        self.danger = self.danger.max(Danger::Lost);
        self.count_again();
        out.push(Do::Event(EventKind::Wake, "Компьютер проснулся, проверяю связь".into()));
        self.verify(now, "Компьютер проснулся, проверяю связь", !self.offline, out);
    }

    fn due(&mut self, now: i64, out: &mut Vec<Do>) {
        use LinkPhase::*;
        if self.suspended && self.phase != Off && now >= self.since + ASLEEP_AT_MOST {
            self.resume(now, out);
        }
        if !self.able() {
            return;
        }
        let due = |at: Option<i64>| at.is_some_and(|at| now >= at);
        match self.phase {
            Online => {
                if due(self.next_live) {
                    // настоящий обмен — лучшая проба: пока от прокси что-то приходит, отдельно его почти не спрашивать
                    let measured = now - self.probed_at < self.timing.live_idle;
                    let after_traffic = self.heard_at.filter(|&at| at >= self.since && self.danger == Danger::None && measured);
                    match after_traffic.map(|at| at + self.pace().min(self.timing.quiet)) {
                        Some(next) if next > now => self.next_live = Some(next),
                        _ => self.live(now, out),
                    }
                }
                if now >= self.geo_due() {
                    // дешёвый вопрос службе на адресе сервиса ИИ; после молчания — всем
                    let full = self.geo_at.is_some() && (self.danger == Danger::None || self.unanswered > 0);
                    self.geo(full, out);
                }
                if now >= self.next_glance && !self.glance_busy && !self.blind() && !self.geo_busy {
                    self.glance_busy = true;
                    out.push(Do::Glance { epoch: self.epoch });
                }
                if self.setup.home.is_some() && now >= self.next_home && !self.home_busy {
                    self.home_busy = true;
                    out.push(Do::CheckHome { epoch: self.epoch });
                }
            }
            Starting | Checking => {
                if due(self.next_live) {
                    self.live(now, out);
                }
                if due(self.geo_at) {
                    self.geo(true, out);
                }
            }
            Reconnecting | Offline => {
                if due(self.next_try_at) && !self.live_busy {
                    self.live(now, out);
                }
            }
            Blocked => {
                if now >= self.next_glance && !self.glance_busy && !self.blind() && !self.geo_busy {
                    self.glance_busy = true;
                    out.push(Do::Glance { epoch: self.epoch });
                }
                if due(self.next_try_at) && !self.geo_busy {
                    self.live(now, out);
                    self.geo(false, out);
                }
            }
            Off => {}
        }
    }
}
