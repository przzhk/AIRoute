//! Жизнь страницы окна: создаётся, грузится, показывается, убирается из памяти. Без Windows и без часов.

use std::time::Duration;

/// Сколько окно лежит скрытым, прежде чем его убирают из памяти вместе с WebView2.
pub(crate) const UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);
/// Окно занято (идёт установка, открыт мастер): спросить ещё раз через столько.
pub(crate) const UNLOAD_RETRY: Duration = Duration::from_secs(60);
/// Страница не сообщила о готовности: окно всё равно показывается, чтобы щелчок не остался без ответа.
pub(crate) const SHOW_ANYWAY: Duration = Duration::from_millis(1500);

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Окна нет.
    #[default]
    Absent,
    /// Окно создано или создаётся, страница ещё не нарисована; `show` — показать, когда нарисуется.
    Loading { show: bool },
    Ready,
}

/// Что сделать, когда окно просят показать.
#[derive(PartialEq, Eq, Debug)]
pub(crate) enum Show {
    /// Окна нет: создать. Отвечает так только один раз, поэтому двух одинаковых окон не будет.
    Create,
    /// Уже создаётся: покажется само.
    Wait,
    Now,
}

#[derive(Default, Debug)]
pub(crate) struct Page {
    phase: Phase,
    /// Растёт при каждом показе и скрытии: отложенная выгрузка видит, что с её заказа что-то было.
    turn: u64,
}

impl Page {
    pub(crate) const NEW: Page = Page { phase: Phase::Absent, turn: 0 };

    pub(crate) fn want_show(&mut self) -> Show {
        self.turn += 1;
        match self.phase {
            Phase::Absent => {
                self.phase = Phase::Loading { show: true };
                Show::Create
            }
            Phase::Loading { .. } => {
                self.phase = Phase::Loading { show: true };
                Show::Wait
            }
            Phase::Ready => Show::Now,
        }
    }

    /// Окно ещё грузится, и его ждут на экране.
    pub(crate) fn show_pending(&self) -> bool {
        self.phase == Phase::Loading { show: true }
    }

    /// Окно спрятали. Ответ — номер, с которым заказывать выгрузку.
    pub(crate) fn hidden(&mut self) -> u64 {
        self.turn += 1;
        if let Phase::Loading { .. } = self.phase {
            self.phase = Phase::Loading { show: false };
        }
        self.turn
    }

    /// Страница нарисована (или ждать её дольше нельзя). true — пора показать окно.
    pub(crate) fn ready(&mut self) -> bool {
        let show = self.show_pending();
        if self.phase != Phase::Absent {
            self.phase = Phase::Ready;
        }
        show
    }

    /// Всё ли ещё в силе выгрузка, заказанная с этим номером.
    pub(crate) fn still_hidden(&self, turn: u64) -> bool {
        self.turn == turn && self.phase != Phase::Absent
    }

    /// Окна больше нет.
    pub(crate) fn gone(&mut self) {
        self.turn += 1;
        self.phase = Phase::Absent;
    }
}

/// Что мешает убрать скрытое окно.
#[derive(Default, Clone, Copy)]
pub(crate) struct Holding {
    /// Идёт установка программы или обновления: страница ждёт ответа на свою команду.
    pub(crate) busy: bool,
    /// Окно открыто на первой настройке: шаги мастера помнит только страница.
    pub(crate) wizard: bool,
}

impl Holding {
    pub(crate) fn keeps(self) -> bool {
        self.busy || self.wizard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_request_creates_once_and_the_window_appears_when_drawn() {
        let mut page = Page::default();
        assert_eq!(page.want_show(), Show::Create);
        assert_eq!(page.want_show(), Show::Wait, "второй щелчок не создаёт второе окно");
        assert!(page.show_pending());
        assert!(page.ready(), "нарисовалось — показать");
        assert!(!page.ready(), "показывать один раз: запасной таймер и ui_ready не мешают друг другу");
        assert_eq!(page.want_show(), Show::Now);
    }

    #[test]
    fn hiding_while_loading_cancels_the_show() {
        let mut page = Page::default();
        page.want_show();
        page.hidden();
        assert!(!page.show_pending());
        assert!(!page.ready());
        assert_eq!(page.want_show(), Show::Now);
    }

    #[test]
    fn unload_is_dropped_after_any_show_or_hide() {
        let mut page = Page::default();
        page.want_show();
        page.ready();
        let first = page.hidden();
        assert!(page.still_hidden(first));
        page.want_show();
        assert!(!page.still_hidden(first), "окно снова открыли");
        let second = page.hidden();
        assert!(!page.still_hidden(first), "срок считается от последнего скрытия");
        assert!(page.still_hidden(second));
        page.gone();
        assert!(!page.still_hidden(second));
        assert_eq!(page.want_show(), Show::Create, "после выгрузки окно создаётся заново");
    }

    #[test]
    fn a_late_report_from_a_removed_window_changes_nothing() {
        let mut page = Page::default();
        assert!(!page.ready());
        assert_eq!(page.want_show(), Show::Create);
    }

    #[test]
    fn install_and_first_setup_keep_the_window() {
        assert!(!Holding::default().keeps());
        assert!(Holding { busy: true, ..Default::default() }.keeps());
        assert!(Holding { wizard: true, ..Default::default() }.keeps());
    }
}
