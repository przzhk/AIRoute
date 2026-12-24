//! Общие часы: один таймер на всех, и только пока кто-то показывает зависящее от времени.

use leptos::prelude::*;
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Clock {
    tick: RwSignal<()>,
    readers: StoredValue<usize>,
    timer: StoredValue<Option<IntervalHandle>>,
}

impl Clock {
    pub(super) fn new() -> Clock {
        Clock { tick: RwSignal::new(()), readers: StoredValue::new(0), timer: StoredValue::new(None) }
    }

    /// Значение, зависящее от времени: перечитывается каждую секунду, перерисовывает, только когда меняется.
    pub fn read<T: PartialEq + Send + Sync + 'static>(self, read: impl Fn() -> T + Send + Sync + 'static) -> Memo<T> {
        self.join();
        on_cleanup(move || self.leave());
        Memo::new(move |_| {
            self.tick.track();
            read()
        })
    }

    fn join(self) {
        self.readers.update_value(|n| *n += 1);
        if self.timer.get_value().is_none() {
            self.timer.set_value(set_interval_with_handle(move || self.tick.set(()), Duration::from_secs(1)).ok());
        }
    }

    fn leave(self) {
        self.readers.update_value(|n| *n -= 1);
        if self.readers.get_value() == 0 {
            if let Some(timer) = self.timer.try_update_value(Option::take).flatten() {
                timer.clear();
            }
        }
    }
}
