//! Состояния связи без сети и без ожидания: время двигает сам тест.

use super::country::Verdict;
use super::machine::{Activity, Dear, Do, Hunt, Input, Machine, Seen, Setup, Timing};
use super::{EventKind, LinkPhase};
use crate::relay::GateState;

/// Шаг проверок живости по умолчанию, мс.
const TRAFFIC_PACE: i64 = 500;
const RUNNING_PACE: i64 = 5_000;
/// Через сколько после последних данных спрашивают сам прокси.
const QUIET: i64 = 250;
/// Сколько длится круг поиска, в котором никто не ответил.
const ROUND: i64 = 3_000;

fn setup() -> Setup {
    Setup { enabled: true, protect: true, freeze: true, proxy: "a".into(), backups: false, home: None }
}

struct Run {
    m: Machine,
    now: i64,
}

impl Run {
    fn new() -> Run {
        Run { m: Machine::new(Timing::default(), 1_000, 0), now: 1_000 }
    }

    /// Включённая связь, страна уже подтверждена.
    fn online(setup: Setup) -> Run {
        let mut r = Run::new();
        r.feed(Input::Setup(setup));
        r.alive(Ok(()));
        r.geo(Verdict::Allowed("DE".into()));
        assert_eq!(r.m.phase(), LinkPhase::Online);
        // программы запущены; на запасном первый же срок спросил бы о выбранном прокси — это делает сам тест
        if !r.m.view().on_backup {
            r.feed(Input::Tick { activity: Activity::Running, heard: None });
        }
        r
    }

    fn feed(&mut self, input: Input) -> Vec<Do> {
        self.m.step(self.now, input)
    }

    fn alive(&mut self, result: Result<(), &str>) -> Vec<Do> {
        let epoch = self.m.epoch();
        self.feed(Input::Alive { epoch, result: result.map_err(Into::into), dear: Dear::Never })
    }

    fn geo(&mut self, verdict: Verdict) -> Vec<Do> {
        let epoch = self.m.epoch();
        self.feed(Input::Geo { epoch, full: true, verdict, exits: vec![] })
    }

    /// Второй ответ «можно» через полторы секунды: после обрыва программы ждут именно его.
    fn confirm(&mut self, country: &str) -> Vec<Do> {
        self.now += 1_500;
        self.geo(Verdict::Allowed(country.into()))
    }

    fn glance(&mut self, seen: Seen) -> Vec<Do> {
        let epoch = self.m.epoch();
        self.feed(Input::Glance { epoch, seen })
    }

    /// Ждёт ближайшего срока и зовёт по нему; взгляды на выход отвечают сами, что всё по-прежнему.
    fn next(&mut self) -> Vec<Do> {
        loop {
            let at = self.m.deadline().expect("есть срок");
            self.now = self.now.max(at);
            let mut out = self.feed(Input::Tick { activity: Activity::Running, heard: None });
            if out.iter().any(|d| matches!(d, Do::Glance { .. })) {
                out.retain(|d| !matches!(d, Do::Glance { .. }));
                let country = if self.m.phase() == LinkPhase::Blocked { "RU" } else { "DE" };
                assert!(self.glance(exit(country, "192.0.2.1")).is_empty());
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    fn lose(&mut self) -> Vec<Do> {
        let asked = self.next();
        assert!(asked.iter().any(|d| matches!(d, Do::Live { .. })), "{asked:?}");
        self.alive(Err("нет связи"))
    }

    /// Пауза до следующей попытки, мс.
    fn wait(&self) -> i64 {
        self.m.view().next_try_at.map_or(0, |at| at - self.now)
    }
}

fn exit(country: &str, ip: &str) -> Seen {
    Seen::Exit { country: country.into(), ip: ip.into() }
}

fn notices(out: &[Do]) -> Vec<&str> {
    out.iter().filter_map(|d| if let Do::Notify(title, _) = d { Some(title.as_str()) } else { None }).collect()
}

fn events(out: &[Do]) -> Vec<EventKind> {
    out.iter().filter_map(|d| if let Do::Event(kind, _) = d { Some(*kind) } else { None }).collect()
}

#[test]
fn switched_off_it_asks_nothing_and_holds_nothing() {
    let mut r = Run::new();
    assert!(r.feed(Input::Setup(Setup { enabled: false, ..setup() })).is_empty());
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.m.deadline()), (LinkPhase::Off, GateState::Open, false, None));
    for input in [Input::Retry, Input::Recheck, Input::Suspicion, Input::Network { up: true }, Input::Tick { activity: Activity::Traffic, heard: None }, Input::Resume] {
        assert!(r.feed(input.clone()).is_empty(), "{input:?}");
    }
    assert_eq!(r.m.phase(), LinkPhase::Off);
}

#[test]
fn start_holds_connections_until_the_country_is_known() {
    let mut r = Run::new();
    let asked = r.feed(Input::Setup(setup()));
    assert!(matches!(asked[..], [Do::Live { .. }, Do::Geo { full: true, .. }]), "{asked:?}");
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Starting, GateState::Hold, false));
    r.alive(Ok(()));
    assert_eq!(r.m.gate(), GateState::Hold, "прокси жив, но страна ещё не известна");
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert!(out.is_empty(), "обычный запуск — не новость: {out:?}");
    assert_eq!((r.m.phase(), r.m.gate(), r.m.country()), (LinkPhase::Online, GateState::Open, "DE"));
    assert_eq!(r.m.deadline(), Some(r.now + 30_000), "пока программ нет, живость проверяется редко");
}

#[test]
fn loss_shuts_the_gate_freezes_and_retries_more_and_more_seldom() {
    let mut r = Run::online(setup());
    let out = r.lose();
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Reconnecting, GateState::Shut, true));
    assert_eq!(events(&out), [EventKind::Lost]);
    assert!(notices(&out).is_empty(), "секундный перебой человека не беспокоит");
    let mut waits = vec![r.wait()];
    let mut told = vec![];
    for _ in 0..8 {
        r.now += ROUND;
        let out = r.lose();
        told.extend(notices(&out).into_iter().map(String::from));
        assert!(events(&out).is_empty(), "в журнале одна запись");
        waits.push(r.wait());
    }
    assert_eq!(waits, [0; 9], "сначала ищут без пауз");
    assert_eq!(told, ["Прокси не отвечает"]);

    // вернулся: сначала проверка страны, программы ещё заморожены
    r.next();
    let out = r.alive(Ok(()));
    assert!(matches!(out[..], [Do::Geo { full: true, .. }]), "{out:?}");
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Checking, GateState::Hold, true));
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((events(&out), notices(&out)), (vec![EventKind::Back], vec!["Прокси снова работает"]));
    // прокси только молчал: одного ответа «можно» хватает и сети, и программам
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Online, GateState::Open, false));
}

/// Молчит прокси `for_` мс от начала обрыва: паузы, что выбирались всё это время.
fn silent_for(r: &mut Run, for_: i64) -> Vec<i64> {
    let began = r.now;
    let mut waits = vec![];
    while r.now - began < for_ {
        r.next();
        r.now += ROUND;
        r.alive(Err("нет связи"));
        waits.push(r.wait());
    }
    waits
}

#[test]
fn pauses_grow_with_the_length_of_the_break() {
    let mut r = Run::online(setup());
    r.lose();
    let mut seen = silent_for(&mut r, 2 * 3_600_000);
    seen.dedup();
    assert_eq!(seen, [0, 2_000, 5_000], "десять минут без пауз, до часа по две секунды, дальше по пять");
    // «проверить сейчас» и смена сети начинают счёт заново
    r.feed(Input::Retry);
    r.alive(Err("нет связи"));
    assert_eq!(r.wait(), 0);
}

/// Попытки внутри круга: первую минуту почти непрерывно, дальше реже, а отказы ничего не заканчивают.
#[test]
fn the_hunt_is_dense_at_first() {
    let mut r = Run::online(setup());
    r.lose();
    let mut steps = vec![];
    for wait in [0, 60_000, 540_000, 3_000_000] {
        r.now += wait;
        let asked = r.next();
        let Some(Do::Live { hunt: Some(Hunt { every, forgive }), .. }) = asked.first() else { panic!("{asked:?}") };
        assert_eq!(*forgive, i64::MAX);
        steps.push(*every);
        r.alive(Err("нет связи"));
    }
    assert_eq!(steps, [150, 500, 2_000, 5_000]);
}

#[test]
fn pauses_scatter_within_ten_percent() {
    let mut r = Run { m: Machine::new(Timing::default(), 0, 12345), now: 0 };
    r.feed(Input::Setup(setup()));
    r.alive(Err("нет связи"));
    let waits = silent_for(&mut r, 3_000_000);
    let last = &waits[waits.len() - 50..];
    assert!(last.iter().all(|w| (1_800..=2_200).contains(w)), "{last:?}");
    assert!(last.windows(2).any(|w| w[0] != w[1]), "{last:?}");
}

/// Пробы стали чаще, а уведомления не раньше прежних: секундный перебой человека не беспокоит.
#[test]
fn the_person_is_told_only_about_a_break_that_lasts() {
    let mut r = Run::online(setup());
    assert!(notices(&r.lose()).is_empty());
    let began = r.now;
    r.now = began + 1_100;
    r.feed(Input::Tick { activity: Activity::Running, heard: None });
    assert!(notices(&r.alive(Err("нет связи"))).is_empty(), "перебой в секунду");
    r.now = began + 2_000;
    assert_eq!(notices(&r.lose()), ["Прокси не отвечает"]);
}

/// Прокси то пропадает, то появляется: программы замораживаются и отпускаются, а уведомлений о мелочи нет.
#[test]
fn a_flapping_proxy_freezes_and_thaws_each_time_and_tells_nobody() {
    let mut r = Run::online(setup());
    for _ in 0..5 {
        let mut out = r.lose();
        assert!(r.m.frozen());
        r.next();
        out.extend(r.alive(Ok(())));
        out.extend(r.geo(Verdict::Allowed("DE".into())));
        assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Online, GateState::Open, false));
        assert!(notices(&out).is_empty(), "{out:?}");
        assert_eq!(events(&out), [EventKind::Lost, EventKind::Back]);
    }
}

/// Пока ждали после обрыва, выяснилось, что страна запрещена: теперь одного ответа «можно» мало.
#[test]
fn a_forbidden_country_after_a_loss_needs_two_answers() {
    let mut r = Run::online(setup());
    r.lose();
    r.next();
    r.alive(Ok(()));
    r.geo(Verdict::Blocked("RU".into()));
    r.next();
    r.alive(Ok(()));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Blocked, GateState::Shut, true));
    r.confirm("DE");
    assert_eq!((r.m.phase(), r.m.frozen()), (LinkPhase::Online, false));
}

#[test]
fn a_blocked_country_shuts_and_freezes_until_the_exit_changes() {
    let mut r = Run::online(setup());
    let out = r.geo(Verdict::Blocked("RU".into()));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.m.country()), (LinkPhase::Blocked, GateState::Shut, true, "RU"));
    assert_eq!((events(&out), notices(&out)), (vec![EventKind::Blocked], vec!["Страна прокси не подходит"]));
    let asked = r.next();
    assert!(asked.iter().any(|d| matches!(d, Do::Geo { full: false, .. })), "повторы дешёвые: {asked:?}");
    r.alive(Ok(()));
    let out = r.geo(Verdict::Blocked("RU".into()));
    assert!(out.is_empty(), "одно изменение — одно уведомление: {out:?}");
    assert_eq!(r.wait(), 20_000);
    r.next();
    // службы замолчали: запрещённая страна остаётся запрещённой
    r.alive(Ok(()));
    r.geo(Verdict::Silent);
    assert_eq!(r.m.phase(), LinkPhase::Blocked);
    r.next();
    // после запрещённой страны один ответ «можно» не открывает даже сеть
    r.alive(Ok(()));
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.wait()), (LinkPhase::Blocked, GateState::Shut, true, 1_500));
    assert!(r.next().iter().any(|d| matches!(d, Do::Geo { full: false, .. })));
    r.alive(Ok(()));
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((events(&out), notices(&out)), (vec![EventKind::Back], vec!["Прокси снова работает"]));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Online, GateState::Open, false));
}

#[test]
fn without_protection_it_only_watches_and_recovers() {
    let mut r = Run::online(Setup { protect: false, ..setup() });
    r.lose();
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Reconnecting, GateState::Open, false));
    r.now += ROUND;
    let out = r.lose();
    assert_eq!(notices(&out), ["Прокси не отвечает"]);
    r.feed(Input::Suspend);
    assert_eq!((r.m.gate(), r.m.frozen()), (GateState::Open, false));
}

#[test]
fn without_freezing_the_gate_still_shuts() {
    let mut r = Run::online(Setup { freeze: false, ..setup() });
    r.lose();
    assert_eq!((r.m.gate(), r.m.frozen()), (GateState::Shut, false));
}

#[test]
fn released_programs_stay_free_until_the_link_is_back() {
    let mut r = Run::online(setup());
    r.lose();
    r.feed(Input::Release);
    assert_eq!((r.m.frozen(), r.m.released(), r.m.gate()), (false, true, GateState::Shut), "релей всё ещё отказывает");
    r.lose();
    assert!(!r.m.frozen());
    r.next();
    r.alive(Ok(()));
    r.geo(Verdict::Allowed("DE".into()));
    assert!(!r.m.released() && !r.m.frozen(), "размороженных человеком не морозят и до второго ответа");
    r.lose();
    assert!(r.m.frozen(), "новый обрыв — снова заморозка");
    // пока всё хорошо, кнопка ничего не откладывает на будущее
    let mut r = Run::online(setup());
    r.feed(Input::Release);
    r.lose();
    assert!(r.m.frozen());
}

#[test]
fn release_also_frees_programs_waiting_for_more_answers() {
    let mut r = Run::online(setup());
    for ip in ["192.0.2.1", "192.0.2.2"] {
        let epoch = r.m.epoch();
        r.feed(Input::Geo { epoch, full: true, verdict: Verdict::Allowed("DE".into()), exits: vec![("ai".into(), ip.into())] });
    }
    r.lose();
    r.next();
    r.alive(Ok(()));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((r.m.phase(), r.m.frozen()), (LinkPhase::Online, true), "у прокси с ротацией одного ответа мало");
    r.feed(Input::Release);
    assert_eq!((r.m.frozen(), r.m.released(), r.m.gate()), (false, false, GateState::Open));
    r.lose();
    assert!(r.m.frozen());
}

#[test]
fn a_new_proxy_is_checked_and_old_answers_are_ignored() {
    let mut r = Run::online(setup());
    let old = r.m.epoch();
    let asked = r.feed(Input::Setup(Setup { proxy: "b".into(), ..setup() }));
    assert_eq!(asked.len(), 2);
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.m.country()), (LinkPhase::Checking, GateState::Hold, false, ""));
    r.feed(Input::Alive { epoch: old, result: Err("старый".into()), dear: Dear::Never });
    r.feed(Input::Geo { epoch: old, full: true, verdict: Verdict::Blocked("RU".into()), exits: vec![] });
    assert_eq!(r.m.phase(), LinkPhase::Checking);
    r.geo(Verdict::Allowed("NL".into()));
    assert_eq!((r.m.phase(), r.m.country()), (LinkPhase::Online, "NL"));
}

#[test]
fn an_answer_ordered_before_the_loss_does_not_open_the_gate() {
    let mut r = Run::online(setup());
    let epoch = r.m.epoch();
    r.feed(Input::Recheck);
    r.alive(Err("нет связи"));
    r.feed(Input::Geo { epoch, full: true, verdict: Verdict::Allowed("DE".into()), exits: vec![] });
    assert_eq!((r.m.phase(), r.m.gate()), (LinkPhase::Reconnecting, GateState::Shut));
}

#[test]
fn silent_services_leave_the_last_confirmed_country() {
    let mut r = Run::new();
    r.feed(Input::Setup(setup()));
    r.geo(Verdict::Silent);
    assert_eq!(r.m.phase(), LinkPhase::Starting, "живость ещё не известна");
    r.alive(Ok(()));
    assert_eq!((r.m.phase(), r.m.country()), (LinkPhase::Online, ""));
    assert!(r.m.view().reason.contains("не назвали страну"), "{}", r.m.view().reason);
    // спросить ещё раз скоро, а не через десять минут
    r.now += 30_000;
    assert!(r.feed(Input::Tick { activity: Activity::Running, heard: None }).iter().any(|d| matches!(d, Do::Geo { full: true, .. })));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((r.m.country(), r.m.view().reason.as_str()), ("DE", ""));
    r.feed(Input::Network { up: true });
    r.alive(Ok(()));
    r.geo(Verdict::Silent);
    assert_eq!((r.m.phase(), r.m.country()), (LinkPhase::Online, "DE"));
}

#[test]
fn silence_after_a_loss_opens_and_thaws_nothing() {
    let mut r = Run::online(setup());
    r.lose();
    r.next();
    r.alive(Ok(()));
    for wait in [1_500, 1_500, 1_500, 1_500, 1_500, 30_000] {
        r.geo(Verdict::Silent);
        assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Checking, GateState::Hold, true));
        assert!(r.m.view().reason.contains("не называют страну"), "{}", r.m.view().reason);
        let from = r.now;
        loop {
            let out = r.next();
            if out.iter().any(|d| matches!(d, Do::Live { .. })) {
                r.alive(Ok(()));
            }
            if out.iter().any(|d| matches!(d, Do::Geo { full: true, .. })) {
                break;
            }
        }
        assert_eq!(r.now - from, wait);
    }
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((r.m.gate(), r.m.frozen()), (GateState::Open, false));
}

#[test]
fn a_rotating_exit_needs_five_answers_and_is_told_once() {
    let mut r = Run::online(setup());
    let answer = |r: &mut Run, ip: &str| {
        let epoch = r.m.epoch();
        r.feed(Input::Geo { epoch, full: true, verdict: Verdict::Allowed("DE".into()), exits: vec![("ai".into(), ip.into())] })
    };
    answer(&mut r, "192.0.2.1");
    assert!(answer(&mut r, "2001:db8::1").is_empty(), "IPv6 того же выхода — не смена");
    answer(&mut r, "192.0.2.1");
    assert_eq!(notices(&answer(&mut r, "192.0.2.2")), ["Адрес выхода прокси меняется"]);
    assert!(answer(&mut r, "192.0.2.3").is_empty());
    r.geo(Verdict::Blocked("RU".into()));
    for sample in 1..=5 {
        r.now += 1_500;
        assert_eq!(r.m.phase(), LinkPhase::Blocked, "ответ {sample}");
        answer(&mut r, "192.0.2.4");
    }
    assert_eq!((r.m.phase(), r.m.frozen()), (LinkPhase::Online, false));
    assert!(r.m.view().reason.contains("выборочно"));
}

#[test]
fn a_cheap_question_without_an_answer_asks_everyone() {
    let mut r = Run::online(setup());
    let epoch = r.m.epoch();
    let out = r.feed(Input::Geo { epoch, full: false, verdict: Verdict::Silent, exits: vec![] });
    assert!(matches!(out[..], [Do::Geo { full: true, .. }]), "{out:?}");
    assert_eq!(r.m.gate(), GateState::Open);
}

#[test]
fn how_often_it_asks_follows_the_use_of_services() {
    // через сколько спросят о стране, с каким шагом проверяют живость и смотрят на выход
    let measure = |activity: Activity, seen: Seen| {
        let mut r = Run::online(setup());
        let from = r.now;
        let (mut lives, mut glances, mut asked) = (vec![], vec![], None);
        while r.now - from < 900_000 && asked.is_none() {
            r.now += 50;
            for d in r.feed(Input::Tick { activity, heard: None }) {
                match d {
                    Do::Geo { full: false, .. } => asked = Some(r.now - from),
                    Do::Live { .. } => {
                        lives.push(r.now);
                        r.alive(Ok(()));
                    }
                    Do::Glance { .. } => {
                        glances.push(r.now);
                        r.glance(seen.clone());
                    }
                    _ => {}
                }
            }
        }
        let step = |times: &[i64]| times.windows(2).map(|w| w[1] - w[0]).next();
        (asked, step(&lives), step(&glances))
    };
    let usual = || exit("DE", "192.0.2.1");
    assert_eq!(measure(Activity::Traffic, usual()), (Some(300_000), Some(TRAFFIC_PACE), Some(5_000)));
    assert_eq!(measure(Activity::Running, usual()), (Some(300_000), Some(RUNNING_PACE), Some(15_000)));
    assert_eq!(measure(Activity::None, usual()), (None, Some(30_000), Some(120_000)), "без программ о стране по расписанию не спрашивают");
    // где взгляд ничего не показывает, службы спрашивают чаще
    assert_eq!(measure(Activity::Traffic, Seen::Nothing), (Some(20_000), Some(TRAFFIC_PACE), Some(5_000)));
}

#[test]
fn where_a_probe_is_as_dear_as_before_it_is_not_repeated_more_often() {
    let mut r = Run::online(setup());
    let mut pace = |activity, dear| {
        r.feed(Input::Tick { activity, heard: None });
        r.now += 60_000;
        r.feed(Input::Tick { activity, heard: None });
        let epoch = r.m.epoch();
        r.feed(Input::Alive { epoch, result: Ok(()), dear });
        let asked = r.now;
        loop {
            r.now = r.m.deadline().expect("есть срок");
            let out = r.feed(Input::Tick { activity, heard: None });
            if out.iter().any(|d| matches!(d, Do::Geo { .. })) {
                r.geo(Verdict::Allowed("DE".into()));
            }
            if out.iter().any(|d| matches!(d, Do::Glance { .. })) {
                r.glance(exit("DE", "192.0.2.1"));
            }
            if out.iter().any(|d| matches!(d, Do::Live { .. })) {
                break;
            }
        }
        let took = r.now - asked;
        r.alive(Ok(()));
        took
    };
    assert_eq!((pace(Activity::Traffic, Dear::Always), pace(Activity::Running, Dear::Always)), (3_000, 10_500));
    // прокси закрывает простаивающие соединения: частым пробам это не мешает
    assert_eq!((pace(Activity::Traffic, Dear::Rare), pace(Activity::Running, Dear::Rare)), (TRAFFIC_PACE, 10_500));
}

#[test]
fn answers_to_real_connections_replace_the_liveness_probe() {
    let mut r = Run::online(setup());
    let tick = |r: &mut Run, heard: i64| r.feed(Input::Tick { activity: Activity::Traffic, heard: Some(heard) });
    let mut probes = 0;
    for _ in 0..110 {
        r.now += 1_000;
        if tick(&mut r, 200).iter().any(|d| matches!(d, Do::Live { .. })) {
            probes += 1;
            r.alive(Ok(()));
        }
    }
    assert!((3..=4).contains(&probes), "данные идут: проба лишь раз в полминуты, для графика, а было {probes}");
    // обмен стих: проба почти сразу после последних данных
    let last = r.now - 200;
    loop {
        r.now = r.m.deadline().expect("есть срок");
        let heard = r.now - last;
        if tick(&mut r, heard).iter().any(|d| matches!(d, Do::Live { .. })) {
            break;
        }
    }
    assert_eq!(r.now - last, QUIET);
}

#[test]
fn a_program_that_appears_is_checked_at_once_if_the_answer_is_old() {
    let mut r = Run::online(setup());
    r.feed(Input::Tick { activity: Activity::None, heard: None });
    r.now += 3_600_000;
    let out = r.feed(Input::Tick { activity: Activity::Traffic, heard: None });
    assert!(out.iter().any(|d| matches!(d, Do::Geo { .. })) && out.iter().any(|d| matches!(d, Do::Live { .. })), "{out:?}");
}

#[test]
fn a_change_of_country_is_told_once() {
    let mut r = Run::online(setup());
    let out = r.geo(Verdict::Allowed("NL".into()));
    assert_eq!(notices(&out), ["Сменилась страна прокси"]);
    assert!(r.geo(Verdict::Allowed("NL".into())).is_empty());
}

#[test]
fn doubt_holds_new_connections_until_the_second_probe_answers() {
    let mut r = Run::online(setup());
    r.next();
    let epoch = r.m.epoch();
    r.feed(Input::Doubt { epoch });
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Online, GateState::Hold, false));
    r.alive(Ok(()));
    assert_eq!(r.m.gate(), GateState::Open);
}

#[test]
fn a_failed_real_connection_is_checked_at_once_but_not_in_a_storm() {
    let mut r = Run::online(setup());
    r.now += 10_000;
    assert!(matches!(r.feed(Input::Suspicion)[..], [Do::Live { .. }, Do::Geo { full: false, .. }]));
    assert!(r.feed(Input::Suspicion).is_empty(), "проверка уже идёт");
    r.alive(Ok(()));
    r.now += 500;
    assert!(r.feed(Input::Suspicion).is_empty(), "не чаще раза в секунду");
    r.now += 500;
    r.geo(Verdict::Allowed("DE".into()));
    // по подозрению, пришедшему во время первой пробы, — ещё одна
    assert!(matches!(r.next()[..], [Do::Live { .. }]));
    r.alive(Ok(()));
    r.now += 1_000;
    assert!(matches!(r.feed(Input::Suspicion)[..], [Do::Live { .. }]), "о стране — не чаще раза в десять секунд");
}

#[test]
fn sleep_freezes_before_and_thaws_only_after_the_check() {
    let mut r = Run::online(setup());
    r.feed(Input::Suspend);
    assert_eq!((r.m.gate(), r.m.frozen(), r.m.deadline()), (GateState::Shut, true, Some(r.now + 60_000)));
    r.now += 3_600_000;
    let out = r.feed(Input::Resume);
    assert_eq!(events(&out), [EventKind::Wake]);
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Checking, GateState::Hold, true));
    // прокси ищут сразу, а отказы сперва прощаются: сети нужно время подняться
    assert!(matches!(out[1..], [Do::Live { hunt: Some(Hunt { forgive: 500, .. }), .. }]), "{out:?}");
    assert!(matches!(r.alive(Ok(()))[..], [Do::Geo { full: true, .. }]), "страну спросит удачная проба");
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert!(notices(&out).is_empty() && events(&out).is_empty(), "{out:?}");
    assert_eq!((r.m.gate(), r.m.frozen()), (GateState::Open, false));
}

#[test]
fn a_wake_nobody_announced_is_noticed_and_one_announced_twice_is_one() {
    let mut r = Run::online(setup());
    r.feed(Input::Suspend);
    let out = r.next();
    assert_eq!((events(&out), r.m.phase()), (vec![EventKind::Wake], LinkPhase::Checking));
    assert!(r.feed(Input::Resume).is_empty());
    // сеть так и не поднялась, а компьютер уснул и проснулся ещё раз, и о сне не известили
    r.alive(Err("сети ещё нет"));
    r.now += 3_600_000;
    assert_eq!(events(&r.feed(Input::Resume)), [EventKind::Wake]);
}

#[test]
fn after_sleep_the_network_gets_more_time_before_anyone_is_told() {
    let mut r = Run::online(setup());
    // о засыпании не известили (современный режим ожидания): заморозка в первый же миг
    r.feed(Input::Resume);
    assert!(r.m.frozen());
    let began = r.now;
    r.alive(Err("сети ещё нет"));
    while notices(&r.lose()).is_empty() {
        r.now += 1_000;
        assert!(r.now - began < 30_000);
    }
    assert!((6_000..8_000).contains(&(r.now - began)), "{}", r.now - began);
}

#[test]
fn no_network_is_offline_and_its_return_is_checked_at_once() {
    let mut r = Run::online(setup());
    assert_eq!(r.feed(Input::Network { up: false }).len(), 2, "проверка сразу, без паузы");
    assert_eq!(r.m.gate(), GateState::Hold);
    let out = r.alive(Err("сеть недоступна"));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.m.view().reason.as_str()), (LinkPhase::Offline, GateState::Shut, true, "Нет сети"));
    assert_eq!(events(&out), [EventKind::Lost]);
    r.lose();
    let out = r.feed(Input::Network { up: true });
    assert_eq!(events(&out), [EventKind::Network]);
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Checking, GateState::Hold, true));
    // несколько извещений подряд — одна запись
    let again = r.feed(Input::Network { up: true });
    assert!(matches!(again[..], [Do::Live { hunt: Some(_), .. }]), "{again:?}");
}

#[test]
fn retry_tries_now_and_starts_the_pauses_again() {
    let mut r = Run::online(setup());
    for _ in 0..5 {
        r.lose();
    }
    r.now += 10;
    let out = r.feed(Input::Retry);
    assert!(matches!(out[..], [Do::Live { .. }]), "{out:?}");
    r.alive(Err("нет связи"));
    assert_eq!(r.wait(), 0);
}

/// Прокси закрыл пустое соединение: одна обычная проверка живости, и ничего больше.
#[test]
fn a_closed_watch_connection_asks_one_live_check() {
    let mut r = Run::online(setup());
    let epoch = r.m.epoch();
    assert_eq!(r.m.watching(), Some(epoch));
    assert_eq!(r.feed(Input::Closed { epoch }), [Do::Live { epoch, hunt: None }]);
    assert!(r.alive(Ok(())).is_empty());
    assert_eq!(r.m.phase(), LinkPhase::Online);
    // во время пробы: ответ мог прийти раньше конца соединения, поэтому после него — ещё одна
    r.next();
    assert!(r.feed(Input::Closed { epoch }).is_empty());
    assert_eq!(r.alive(Ok(())), [Do::Live { epoch, hunt: None }]);
    assert!(r.alive(Ok(())).is_empty());
    // а неудачная проба всё сказала сама
    r.next();
    r.feed(Input::Closed { epoch });
    r.alive(Err("нет связи"));
    assert_eq!((r.m.phase(), r.m.watching()), (LinkPhase::Reconnecting, None));
    assert!(r.feed(Input::Closed { epoch }).is_empty(), "это соединение до обрыва");
}

#[test]
fn an_answer_of_a_probe_started_before_a_suspicion_does_not_clear_it() {
    let mut r = Run::online(setup());
    r.next();
    r.now += 100;
    assert!(!r.feed(Input::Suspicion).iter().any(|d| matches!(d, Do::Live { .. })), "проверка уже идёт");
    r.now += 100;
    // «жив» мог прийти раньше отказа: сразу спрашиваем ещё раз
    assert!(r.alive(Ok(())).is_empty());
    assert_eq!(r.m.deadline(), Some(r.now));
    assert!(matches!(r.next()[..], [Do::Live { .. }]));
    r.alive(Err("прокси отказал"));
    assert_eq!(r.m.phase(), LinkPhase::Reconnecting);
}

#[test]
fn a_storm_of_suspicions_asks_once_a_second() {
    let mut r = Run::online(setup());
    let (start, mut asked, mut flying) = (r.now, vec![], None);
    while r.now - start < 10_000 {
        let mut out = r.feed(Input::Suspicion);
        if flying.is_some_and(|at| r.now - at >= 300) {
            flying = None;
            out.extend(r.alive(Ok(())));
        }
        if r.m.deadline().is_some_and(|at| at <= r.now) {
            out.extend(r.feed(Input::Tick { activity: Activity::Running, heard: None }));
        }
        if out.iter().any(|d| matches!(d, Do::Live { .. })) {
            asked.push(r.now - start);
            flying = Some(r.now);
        }
        r.now += 50;
    }
    assert!(asked.len() >= 8 && asked.windows(2).all(|w| w[1] - w[0] >= 1_000), "{asked:?}");
}

#[test]
fn the_watch_connection_follows_the_link() {
    let mut r = Run::online(setup());
    let before = r.m.epoch();
    // без программ и обращений к сервисам следить не за чем
    r.feed(Input::Tick { activity: Activity::None, heard: None });
    assert_eq!(r.m.watching(), None);
    r.feed(Input::Tick { activity: Activity::Traffic, heard: None });
    assert_eq!(r.m.watching(), Some(before));

    // другой прокси: прежнее соединение не нужно, его конец ни о чём не говорит
    r.feed(Input::Setup(Setup { proxy: "b".into(), ..setup() }));
    assert_eq!(r.m.watching(), None);
    assert!(r.feed(Input::Closed { epoch: before }).is_empty());
    r.alive(Ok(()));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!(r.m.watching(), Some(r.m.epoch()));

    let epoch = r.m.epoch();
    r.feed(Input::Suspend);
    assert_eq!(r.m.watching(), None);
    assert!(r.feed(Input::Closed { epoch }).is_empty());

    let mut r = Run::online(setup());
    let epoch = r.m.epoch();
    r.feed(Input::Setup(Setup { enabled: false, ..setup() }));
    assert_eq!(r.m.watching(), None);
    assert!(r.feed(Input::Closed { epoch }).is_empty());
}

#[test]
fn an_answer_of_a_probe_started_before_sleep_is_ignored() {
    let mut r = Run::online(setup());
    r.next();
    let epoch = r.m.epoch();
    r.feed(Input::Suspend);
    r.feed(Input::Alive { epoch, result: Ok(()), dear: Dear::Never });
    r.feed(Input::Geo { epoch, full: true, verdict: Verdict::Allowed("DE".into()), exits: vec![] });
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Checking, GateState::Shut, true));
}

#[test]
fn a_dead_relay_is_starting_again_not_a_dead_proxy() {
    let mut r = Run::online(setup());
    r.feed(Input::Relay(Some("порт занят".into())));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen(), r.m.deadline()), (LinkPhase::Starting, GateState::Hold, false, None));
    assert!(r.m.view().reason.contains("порт занят"));
    assert_eq!(r.feed(Input::Relay(None)).len(), 2);
    assert_eq!(r.m.phase(), LinkPhase::Starting);
}

#[test]
fn backups_are_looked_for_one_at_a_time_and_not_more_often_than_before() {
    let mut r = Run::online(Setup { backups: true, ..setup() });
    let out = r.lose();
    assert!(out.contains(&Do::Backups { search: 1 }), "{out:?}");
    r.now += 10_000;
    assert!(!r.lose().iter().any(|d| matches!(d, Do::Backups { .. })), "прежний поиск ещё идёт");
    r.feed(Input::SearchOver { search: 1 });
    assert!(r.lose().contains(&Do::Backups { search: 2 }));
    r.feed(Input::SearchOver { search: 2 });
    // круги поиска идут подряд, а каждый поиск запасного — это опрос стран через них
    assert!(!r.lose().iter().any(|d| matches!(d, Do::Backups { .. })));
    let out = r.feed(Input::Switched { name: "Запасной".into(), country: "NL".into() });
    assert_eq!((events(&out), notices(&out)), (vec![EventKind::Switched], vec!["Переключился на запасной прокси"]));
    // человеку уже сказали, что работает запасной: «снова работает» было бы вторым уведомлением о том же
    r.feed(Input::Setup(Setup { backups: true, proxy: "b".into(), ..setup() }));
    r.alive(Ok(()));
    let out = r.geo(Verdict::Allowed("NL".into()));
    assert_eq!((events(&out), notices(&out)), (vec![EventKind::Back], vec![]));
}

#[test]
fn the_chosen_proxy_is_taken_back_after_a_steady_minute() {
    let mut r = Run::online(Setup { home: Some("Основной".into()), ..setup() });
    assert!(r.m.view().on_backup);
    let started = r.now;
    // неудача на третьем вопросе начинает счёт заново
    let answers = [true, true, false, true, true, true];
    let mut asked = 0;
    while asked < answers.len() {
        for d in r.next() {
            match d {
                Do::Live { .. } => {
                    r.alive(Ok(()));
                }
                Do::Geo { .. } => {
                    r.geo(Verdict::Allowed("DE".into()));
                }
                Do::CheckHome { epoch } => {
                    let out = r.feed(Input::Home { epoch, ok: answers[asked], blocked: false });
                    asked += 1;
                    assert_eq!(out.contains(&Do::ReturnHome), asked == answers.len(), "вопрос {asked}");
                    if asked == answers.len() {
                        assert_eq!(events(&out), [EventKind::Returned]);
                    }
                }
                _ => {}
            }
        }
    }
    assert_eq!(r.now - started, 150_000);
}

/// Прокси ответил пробе и снова пропал, пока ждали страну: это видно по следующей пробе, а не по молчанию служб.
#[test]
fn a_proxy_lost_again_while_the_country_is_asked_is_noticed() {
    let mut r = Run::online(Setup { backups: true, ..setup() });
    r.lose();
    r.feed(Input::SearchOver { search: 1 });
    r.next();
    r.alive(Ok(()));
    assert_eq!(r.m.phase(), LinkPhase::Checking);
    r.now += 10_000;
    let out = r.next();
    assert!(out.iter().any(|d| matches!(d, Do::Live { .. })), "{out:?}");
    let out = r.alive(Err("снова нет"));
    assert_eq!(r.m.phase(), LinkPhase::Reconnecting);
    assert!(out.contains(&Do::Backups { search: 2 }), "{out:?}");
}

/// Пока искали запасной, повод мог исчезнуть.
#[test]
fn a_backup_is_wanted_only_while_the_break_lasts() {
    let start = || {
        let mut r = Run::online(Setup { backups: true, ..setup() });
        assert!(r.lose().contains(&Do::Backups { search: 1 }));
        assert!(r.m.wants_backup(1) && !r.m.wants_backup(2));
        r
    };
    let mut r = start();
    r.next();
    r.alive(Ok(()));
    assert!(!r.m.wants_backup(1), "прокси ответил, спрашивают страну");
    r.geo(Verdict::Allowed("DE".into()));
    assert!(!r.m.wants_backup(1));
    // новый обрыв — новый поиск, а прежний уже ничего не решает
    r.now += 10_000;
    assert!(r.lose().contains(&Do::Backups { search: 2 }));
    r.feed(Input::SearchOver { search: 1 });
    assert!(r.m.wants_backup(2) && !r.m.wants_backup(1));

    let mut r = start();
    r.feed(Input::Setup(setup()));
    assert!(!r.m.wants_backup(1), "человек запретил переход");
    let mut r = start();
    r.feed(Input::Setup(Setup { enabled: false, backups: true, ..setup() }));
    assert!(!r.m.wants_backup(1), "AIRoute выключен");
    let mut r = start();
    r.feed(Input::Setup(Setup { proxy: "b".into(), backups: true, ..setup() }));
    assert!(!r.m.wants_backup(1), "выбран другой прокси");
}

/// Взгляд увидел запрещённую страну: новые соединения ждут, а решают службы.
#[test]
fn a_forbidden_exit_at_a_glance_holds_until_the_services_answer() {
    let mut r = Run::online(setup());
    let out = r.glance(exit("RU", "198.51.100.9"));
    assert!(matches!(out[..], [Do::Unprove, Do::Geo { full: true, .. }]), "{out:?}");
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Online, GateState::Hold, false));
    r.geo(Verdict::Blocked("RU".into()));
    assert_eq!((r.m.phase(), r.m.gate(), r.m.frozen()), (LinkPhase::Blocked, GateState::Shut, true));

    // службы промолчали: тревога в силе
    let mut r = Run::online(setup());
    r.glance(exit("RU", "198.51.100.9"));
    r.geo(Verdict::Silent);
    assert_eq!((r.m.phase(), r.m.country()), (LinkPhase::Blocked, "RU"));

    // службы возразили: дальше верим только им и спрашиваем их чаще
    let mut r = Run::online(setup());
    r.glance(exit("RU", "198.51.100.9"));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!((r.m.phase(), r.m.gate()), (LinkPhase::Online, GateState::Open));
    assert!(r.glance(exit("RU", "198.51.100.9")).is_empty());
    assert_eq!(r.m.gate(), GateState::Open);
}

#[test]
fn a_new_exit_address_at_a_glance_asks_the_services() {
    let mut r = Run::online(setup());
    assert!(r.glance(exit("DE", "192.0.2.1")).is_empty());
    assert!(r.glance(exit("DE", "192.0.2.1")).is_empty());
    assert!(r.glance(exit("DE", "2001:db8::1")).is_empty(), "IPv6 того же выхода — не смена");
    assert!(r.glance(exit("DE", "192.0.2.1")).is_empty());
    let out = r.glance(exit("DE", "192.0.2.2"));
    assert!(matches!(out[..], [Do::Unprove, Do::Geo { full: true, .. }]), "{out:?}");
    assert_eq!(r.m.gate(), GateState::Open, "страна прежняя: ждут только новые соединения, и своего ответа");
}

/// Программы заморожены, пока страна не подойдёт: её появление видно по взгляду, а не к сроку вопроса.
#[test]
fn a_fitting_exit_at_a_glance_asks_the_services_at_once() {
    let mut r = Run::online(setup());
    r.geo(Verdict::Blocked("RU".into()));
    let began = r.now;
    let look = |r: &mut Run, seen: Seen| {
        loop {
            r.now = r.m.deadline().expect("есть срок");
            let out = r.feed(Input::Tick { activity: Activity::Running, heard: None });
            if out.iter().any(|d| matches!(d, Do::Glance { .. })) {
                break;
            }
            r.alive(Ok(()));
            r.geo(Verdict::Blocked("RU".into()));
        }
        r.glance(seen);
        r.m.deadline() == Some(r.now)
    };
    assert!(!look(&mut r, exit("RU", "198.51.100.9")));
    assert!(look(&mut r, exit("DE", "192.0.2.1")), "выход сменился: спросить сейчас");
    assert!(r.now - began <= 4_000, "{}", r.now - began);
    // службы не согласны: о том же выходе их больше не торопят
    r.next();
    r.alive(Ok(()));
    r.geo(Verdict::Blocked("RU".into()));
    assert!(!look(&mut r, exit("DE", "192.0.2.1")));
    assert!(look(&mut r, exit("DE", "192.0.2.2")));
}

/// Вопрос, заданный до смены выхода, о новом ничего не говорит.
#[test]
fn an_answer_asked_before_the_alarm_does_not_lift_it() {
    let mut r = Run::online(setup());
    r.feed(Input::Unproven);
    let out = r.glance(exit("RU", "198.51.100.9"));
    assert_eq!(out, [Do::Unprove], "вопрос уже идёт");
    let out = r.geo(Verdict::Allowed("DE".into()));
    assert!(matches!(out[..], [Do::Geo { full: true, .. }]), "{out:?}");
    assert_eq!(r.m.gate(), GateState::Hold);
    r.geo(Verdict::Blocked("RU".into()));
    assert_eq!(r.m.phase(), LinkPhase::Blocked);
}

/// Опоздавший взгляд проверяется пробой, а сам повторяется скоро, не дожидаясь расписания.
#[test]
fn a_late_glance_is_checked_and_soon_repeated() {
    let looks = |seen: Seen| {
        let mut r = Run::online(setup());
        assert!(matches!(r.glance(seen)[..], [Do::Live { hunt: None, .. }]));
        r.alive(Ok(()));
        r.now += Timing::default().confirm;
        assert_eq!(r.m.phase(), LinkPhase::Online);
        r.feed(Input::Tick { activity: Activity::Running, heard: None }).iter().any(|d| matches!(d, Do::Glance { .. }))
    };
    assert!(looks(Seen::Late));
    assert!(!looks(Seen::Refused));
}

/// Прокси держит старые соединения, а новым отказывает.
#[test]
fn refused_new_connections_are_checked_at_once() {
    let mut r = Run::online(setup());
    assert!(matches!(r.glance(Seen::Refused)[..], [Do::Live { hunt: None, .. }]));
    r.alive(Err("прокси отказал"));
    assert_eq!((r.m.phase(), r.m.gate()), (LinkPhase::Reconnecting, GateState::Shut));
}

/// Обновление не установилось: ответы на прежние вопросы пропали, и всё спрашивается заново.
#[test]
fn a_restart_forgets_the_questions_in_flight() {
    let mut r = Run::online(setup());
    r.next();
    let out = r.feed(Input::Restart);
    assert!(matches!(out[..], [Do::Live { hunt: None, .. }, Do::Geo { full: true, .. }]), "{out:?}");
    r.alive(Err("нет связи"));
    assert_eq!(r.m.phase(), LinkPhase::Reconnecting);
}

/// Было: после сна при молчащих службах страны живой прокси искали заново дважды в секунду, каждый раз новыми туннелями.
#[test]
fn a_proxy_that_answered_after_sleep_is_not_hunted_again() {
    let mut r = Run::online(setup());
    r.feed(Input::Suspend);
    r.now += 60_000;
    r.feed(Input::Resume);
    r.alive(Ok(()));
    r.geo(Verdict::Silent);
    let out = r.next();
    assert!(matches!(out[..], [Do::Live { hunt: None, .. }]), "{out:?}");
}

/// Было: поиск запасного, чей конец потерялся при остановке, считался идущим, и новый не начинался.
#[test]
fn a_restart_forgets_the_backup_search_too() {
    let mut r = Run::online(Setup { backups: true, ..setup() });
    assert!(r.lose().iter().any(|d| matches!(d, Do::Backups { .. })));
    r.feed(Input::Restart);
    r.now += 60_000;
    let out = r.alive(Err("нет связи"));
    assert!(out.iter().any(|d| matches!(d, Do::Backups { .. })), "{out:?}");
}

/// Было: два взгляда без ответа выключали их до смены прокси, даже если дело было в минутном сбое сети.
#[test]
fn glances_come_back_after_a_failure_that_blinded_them() {
    let mut r = Run::online(setup());
    r.glance(Seen::Nothing);
    r.glance(Seen::Nothing);
    assert!(r.glance(exit("RU", "192.0.2.9")).is_empty(), "взгляду, который ничего не видит, не верят");
    r.feed(Input::Network { up: false });
    r.feed(Input::Network { up: true });
    r.alive(Ok(()));
    r.geo(Verdict::Allowed("DE".into()));
    assert_eq!(r.m.phase(), LinkPhase::Online);
    assert!(r.glance(exit("RU", "192.0.2.9")).iter().any(|d| matches!(d, Do::Unprove)));
}
