fn main() {
    // У сборки windows-gnu поток main по умолчанию получает 1 МБ стека, а Tauri на старте
    // кладёт на стек большие структуры. Даём 8 МБ, чтобы не было тихого переполнения стека.
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows-gnu") {
        println!("cargo:rustc-link-arg=-Wl,--stack,8388608");
    }
    tauri_build::build()
}
