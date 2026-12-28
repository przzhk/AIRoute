//! Чистая часть однократного запуска: что запускать и как выглядит LaunchAgent.

use std::path::Path;

pub const LABEL: &str = "app.airoute.recover";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Изнутри пакета `.app` открываем сам пакет (служебная программа окна не покажет), иначе запускаем себя.
pub fn arguments(exe: &str) -> Vec<String> {
    let bundle = exe.find(".app/Contents/").map(|i| &exe[..i + ".app".len()]);
    let list: Vec<&str> = match bundle {
        Some(bundle) => vec!["/usr/bin/open", "-g", bundle, "--args", "--hidden"],
        None => vec![exe, "--hidden"],
    };
    list.into_iter().map(String::from).collect()
}

pub fn plist(arguments: &[String]) -> String {
    let arguments: String = arguments.iter().map(|a| format!("        <string>{}</string>\n", escape(a))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \x20   <key>Label</key>\n\
         \x20   <string>{LABEL}</string>\n\
         \x20   <key>ProgramArguments</key>\n\
         \x20   <array>\n\
         {arguments}\
         \x20   </array>\n\
         \x20   <key>RunAtLoad</key>\n\
         \x20   <true/>\n\
         \x20   <key>AbandonProcessGroup</key>\n\
         \x20   <true/>\n\
         \x20   <key>LimitLoadToSessionType</key>\n\
         \x20   <string>Aqua</string>\n\
         </dict>\n\
         </plist>\n"
    )
}

pub fn path(home: &Path) -> std::path::PathBuf {
    home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
}
