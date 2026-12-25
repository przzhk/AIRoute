//! Настоящие значки программ: из exe или из пакета Microsoft Store, PNG.

use super::super::{KnownApp, APPS};
use super::discover::{candidates, entries, local_app_data, split_icon_spec, store_logo_dirs};
use super::env::expand_vars;
use super::process::{image_path, Snapshot};
use std::path::Path;
use windows::core::Owned;
use windows::Win32::Graphics::Gdi::{GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

/// Контекст экрана на время чтения картинок.
struct ScreenDc(HDC);

impl ScreenDc {
    fn get() -> ScreenDc {
        // SAFETY: парный ReleaseDC стоит в Drop
        ScreenDc(unsafe { GetDC(None) })
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: контекст получен в get
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// Читает картинку битмапа как RGBA сверху вниз.
fn bitmap_rgba(dc: &ScreenDc, bitmap: HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    // за заголовком оставлено место: для 32 бит Windows может дописать туда маски цветов
    #[repr(C)]
    struct Info {
        header: BITMAPINFOHEADER,
        masks: [u32; 6],
    }
    let size = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    let mut info = Info { header: BITMAPINFOHEADER { biSize: size, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, masks: [0; 6] };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: буфер вмещает h строк по w точек по 4 байта
    let lines = unsafe { GetDIBits(dc.0, bitmap, 0, h as u32, Some(buf.as_mut_ptr().cast()), (&raw mut info).cast::<BITMAPINFO>(), DIB_RGB_COLORS) };
    if lines == 0 {
        return None;
    }
    for px in buf.as_chunks_mut::<4>().0 {
        px.swap(0, 2); // BGRA -> RGBA
    }
    Some(buf)
}

fn transparent(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
}

/// Точки значка: ширина, высота и RGBA.
fn icon_rgba(icon: HICON) -> Option<(i32, i32, Vec<u8>)> {
    let mut parts = ICONINFO::default();
    // SAFETY: значок жив, обе картинки из ответа освобождают Owned ниже
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    // SAFETY: GetIconInfo отдаёт копии, они наши
    let (color, mask) = unsafe { (Owned::new(parts.hbmColor), Owned::new(parts.hbmMask)) };
    if color.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    // SAFETY: размер структуры передан вместе с ней
    let read = unsafe { GetObjectW((*color).into(), std::mem::size_of::<BITMAP>() as i32, Some((&raw mut bm).cast())) };
    if read == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    let dc = ScreenDc::get();
    let mut rgba = bitmap_rgba(&dc, *color, w, h)?;
    // старые значки без альфа-канала: прозрачность берём из маски
    if transparent(&rgba) {
        if let Some(mask) = bitmap_rgba(&dc, *mask, w, h) {
            for (p, m) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask.as_chunks::<4>().0) {
                p[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
    }
    (!transparent(&rgba)).then_some((w, h, rgba))
}

fn icon_to_png(icon: HICON) -> Option<Vec<u8>> {
    let (w, h, rgba) = icon_rgba(icon)?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

/// Значок exe (или ico) в самом крупном доступном размере, начиная с 256×256.
fn extract_icon_png(spec: &str) -> Option<Vec<u8>> {
    let (file, index) = split_icon_spec(spec);
    let file = expand_vars(file);
    if !Path::new(&file).is_file() {
        return None;
    }
    // длиннее MAX_PATH эта функция Windows не принимает
    let mut name = [0u16; 260];
    let units: Vec<u16> = file.encode_utf16().collect();
    if units.len() >= name.len() {
        return None;
    }
    name[..units.len()].copy_from_slice(&units);
    [256, 128, 64, 48].into_iter().find_map(|size| {
        let mut icons = [HICON::default()];
        let mut id = 0u32;
        // SAFETY: имя заканчивается нулём, значок освобождает Owned
        let n = unsafe { PrivateExtractIconsW(&name, index, size, size, Some(&mut icons), Some(&mut id), 0) };
        if n == 0 || n == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        // SAFETY: значок создан этим вызовом и принадлежит нам
        let icon = unsafe { Owned::new(icons[0]) };
        icon_to_png(*icon)
    })
}

/// Картинка логотипа, названная в AppxManifest.xml.
fn manifest_logo(manifest: &str) -> Option<String> {
    for attr in ["Square150x150Logo=\"", "Square44x44Logo=\"", "<Logo>"] {
        if let Some(i) = manifest.find(attr) {
            let rest = &manifest[i + attr.len()..];
            let end = rest.find(['"', '<']).unwrap_or(0);
            return Some(rest[..end].to_string());
        }
    }
    None
}

/// Число сразу после метки в имени файла: «targetsize-48» → 48.
fn number_after(name: &str, tag: &str) -> Option<Option<u32>> {
    let rest = &name[name.find(tag)? + tag.len()..];
    Some(rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok())
}

fn asset_score(name: &str) -> u32 {
    if let Some(size) = number_after(name, "targetsize-") {
        size.unwrap_or(0) * 4 + if name.contains("unplated") { 2 } else { 0 }
    } else if let Some(scale) = number_after(name, "scale-") {
        scale.unwrap_or(100) * 3 / 2
    } else {
        100
    }
}

/// Самый крупный вариант картинки среди файлов папки; из равных берётся первый.
fn best_asset(stem: &str, names: impl Iterator<Item = String>) -> Option<String> {
    let mut best: Option<(u32, String)> = None;
    for n in names.filter(|n| n.starts_with(stem) && n.ends_with(".png")) {
        let score = asset_score(&n);
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, n));
        }
    }
    best.map(|b| b.1)
}

/// Логотип из папки пакета Store: берём самую крупную картинку из названных в манифесте.
fn package_logo(dir: &Path) -> Option<Vec<u8>> {
    let manifest = std::fs::read_to_string(dir.join("AppxManifest.xml")).ok()?;
    let full = dir.join(manifest_logo(&manifest)?);
    let assets = full.parent()?;
    let stem = full.file_stem()?.to_string_lossy().to_string();
    let names = std::fs::read_dir(assets).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string());
    std::fs::read(assets.join(best_asset(&stem, names)?)).ok()
}

/// Значок из первого подходящего exe: запущенного, установленного в известную папку или записанного в реестре.
fn exe_icon(app: &KnownApp) -> Option<Vec<u8>> {
    let pids = Snapshot::take().of(app);
    let running = pids.iter().map(|&pid| image_path(pid)).filter(|p| !p.is_empty());
    let entries = entries();
    let found = candidates(app, running, &local_app_data(), &entries).find_map(|p| extract_icon_png(&p));
    found
}

/// Настоящий значок программы (PNG) или None, если программа не найдена.
pub fn app_icon_png(id: &str) -> Option<Vec<u8>> {
    // у ChatGPT и в exe, и в пакете Store значок прозрачный (в пакете — белый узел, на светлом фоне его не видно):
    // окно показывает свою непрозрачную плитку
    if id == "chatgpt" {
        return None;
    }
    let app = APPS.iter().find(|a| a.id == id)?;
    exe_icon(app).or_else(|| store_logo_dirs(app).iter().find_map(|dir| package_logo(dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_named_in_manifest() {
        let m = r#"<Logo>Assets\Store.png</Logo> <uap:VisualElements Square44x44Logo="Assets\Small.png" Square150x150Logo="Assets\Big.png">"#;
        assert_eq!(manifest_logo(m).as_deref(), Some(r"Assets\Big.png"));
        assert_eq!(manifest_logo(&m.replace("Square150x150Logo", "Other")).as_deref(), Some(r"Assets\Small.png"));
        assert_eq!(manifest_logo("<Logo>Assets\\Store.png</Logo>").as_deref(), Some(r"Assets\Store.png"));
        assert_eq!(manifest_logo("<Package/>"), None);
    }

    #[test]
    fn biggest_logo_variant_wins() {
        let pick = |names: &[&str]| best_asset("L", names.iter().map(|s| s.to_string()));
        assert_eq!(pick(&["L.png", "L.scale-200.png", "L.scale-400.png", "L.targetsize-48.png"]).as_deref(), Some("L.scale-400.png"));
        assert_eq!(pick(&["L.scale-100.png", "L.targetsize-256.png", "L.targetsize-256_altform-unplated.png"]).as_deref(), Some("L.targetsize-256_altform-unplated.png"));
        assert_eq!(pick(&["L.targetsize-64_altform-unplated.png", "L.targetsize-64_altform-lightunplated.png"]).as_deref(), Some("L.targetsize-64_altform-unplated.png"));
        assert_eq!(pick(&["L.scale-x.png", "L.png"]).as_deref(), Some("L.scale-x.png"), "равные очки: первый");
        assert_eq!(pick(&["Other.png", "L.jpg"]), None);
    }
}
