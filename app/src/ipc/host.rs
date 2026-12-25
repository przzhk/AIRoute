//! Окно и системные диалоги: команды самого Tauri, а не AIRoute.

use super::tauri::{args, call};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_namespace = ["window", "__TAURI_INTERNALS__", "metadata", "currentWindow"], js_name = label)]
    static LABEL: String;
}

async fn window(action: &str) -> Result<(), String> {
    call(&format!("plugin:window|{action}"), args([("label", LABEL.with(String::clone).into())])).await
}

pub async fn minimize() -> Result<(), String> {
    window("minimize").await
}

pub async fn toggle_maximize() -> Result<(), String> {
    window("toggle_maximize").await
}

/// Закрытие перехватывает программа и прячет окно в трей: так она знает, что окна не видно.
pub async fn close() -> Result<(), String> {
    window("close").await
}

/// Вопрос «да или нет» системным окном.
pub async fn ask(question: String) -> Result<bool, String> {
    let options = args([("message", question.into()), ("title", "AIRoute".into()), ("kind", "warning".into()), ("buttons", "YesNo".into())]);
    let answer: Option<String> = call("plugin:dialog|message", options).await?;
    Ok(answer.as_deref() == Some("Yes"))
}

/// Какие файлы показывать в диалоге.
#[derive(Serialize)]
struct Filter {
    name: &'static str,
    extensions: [&'static str; 1],
}

const JSON_FILE: [Filter; 1] = [Filter { name: "JSON", extensions: ["json"] }];

fn json_filter() -> JsValue {
    serde_wasm_bindgen::to_value(&JSON_FILE).unwrap_or_default()
}

/// Куда сохранить настройки; None — передумали.
pub async fn save_json(default_path: &str) -> Result<Option<String>, String> {
    let options = args([("defaultPath", default_path.into()), ("filters", json_filter())]);
    call("plugin:dialog|save", args([("options", options)])).await
}

/// Файл без оглядки на расширение: у ключей SSH его обычно нет. None — передумали.
pub async fn open_file() -> Result<Option<String>, String> {
    let options = args([("multiple", false.into())]);
    call("plugin:dialog|open", args([("options", options)])).await
}

/// Откуда загрузить настройки; None — передумали.
pub async fn open_json() -> Result<Option<String>, String> {
    let options = args([("multiple", false.into()), ("filters", json_filter())]);
    call("plugin:dialog|open", args([("options", options)])).await
}
