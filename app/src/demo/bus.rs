//! События: подписчики живут всё время жизни окна.

use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsValue;

type Listener = Rc<RefCell<dyn FnMut(JsValue)>>;

thread_local! {
    static LISTENERS: RefCell<Vec<(&'static str, Listener)>> = RefCell::default();
}

pub fn listen(event: &'static str, receive: impl FnMut(JsValue) + 'static) {
    LISTENERS.with_borrow_mut(|all| all.push((event, Rc::new(RefCell::new(receive)))));
}

pub fn emit(event: &str, payload: &JsValue) {
    // список копируется: подписчик вправе подписаться ещё на что-то, пока получает событие
    let targets: Vec<Listener> = LISTENERS.with_borrow(|all| all.iter().filter(|l| l.0 == event).map(|l| l.1.clone()).collect());
    for target in targets {
        if let Ok(mut receive) = target.try_borrow_mut() {
            receive(payload.clone());
        }
    }
}
