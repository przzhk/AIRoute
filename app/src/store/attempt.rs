//! Закрытие программ перед выключением: «Отмена» действует, на какой бы странице её ни нажали.

use leptos::prelude::*;

/// Растёт с каждым «передумал»: закрытие программ, начатое раньше, ничего уже не выключает. Один на окно, иначе «Отмена»
/// забылась бы вместе со страницей.
#[derive(Clone, Copy)]
pub struct Attempt(StoredValue<u32>);

impl Attempt {
    pub(super) fn new() -> Attempt {
        Attempt(StoredValue::new(0))
    }

    pub fn cancel(self) {
        self.0.update_value(|n| *n += 1);
    }

    /// Ответит, не передумали ли с этого момента.
    pub fn begin(self) -> impl Fn() -> bool {
        let mine = self.0.get_value();
        move || self.0.get_value() == mine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: «Отмена», затем другой раздел, пока программы закрываются, — и защита всё равно выключалась.
    #[test]
    fn a_cancel_stops_only_what_was_begun_before_it() {
        let window = Owner::new();
        let attempt = window.with(Attempt::new);
        let before = attempt.begin();
        assert!(before());
        attempt.cancel();
        let after = attempt.begin();
        assert!(!before());
        assert!(after(), "передумали ещё раз: выключить просили заново");
    }
}
