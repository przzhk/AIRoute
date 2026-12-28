//! Значки программ (WP3): самый большой PNG из icns пакета, а без него — то, что показывает Finder.

use std::path::Path;

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSString};

use super::discover::{install_dirs, plist_string};
use crate::platform::APPS;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Ширина из заголовка IHDR.
fn width(png: &[u8]) -> Option<u32> {
    png.starts_with(PNG).then(|| png.get(16..20))?.map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// icns: `icns`, общая длина, затем записи «тип, длина вместе с заголовком, данные».
fn largest_png(icns: &[u8]) -> Option<Vec<u8>> {
    let mut rest = icns.strip_prefix(b"icns")?.get(4..)?;
    let mut best: Option<(u32, &[u8])> = None;
    while let Some(head) = rest.get(..8) {
        let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(data) = rest.get(8..len) else { break };
        if let Some(w) = width(data).filter(|w| best.is_none_or(|(b, _)| *w > b)) {
            best = Some((w, data));
        }
        rest = &rest[len..];
    }
    best.map(|(_, data)| data.to_vec())
}

fn from_icns(bundle: &Path) -> Option<Vec<u8>> {
    let name = plist_string(bundle, "CFBundleIconFile")?;
    let mut file = bundle.join("Contents/Resources").join(name);
    if file.extension().is_none() {
        file.set_extension("icns");
    }
    largest_png(&std::fs::read(file).ok()?)
}

/// Значок из каталога ресурсов (Assets.car) умеет читать только система.
fn from_finder(bundle: &Path) -> Option<Vec<u8>> {
    autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(bundle.to_str()?));
        let tiff = image.TIFFRepresentation()?;
        let reps = NSBitmapImageRep::imageRepsWithData(&tiff);
        let rep = reps.iter().filter_map(|r| r.downcast::<NSBitmapImageRep>().ok()).max_by_key(|r| r.pixelsWide())?;
        let options = NSDictionary::<NSString, AnyObject>::new();
        // SAFETY: настроек нет
        let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &options) }?;
        Some(data.to_vec())
    })
}

fn icon_of(bundle: &Path) -> Option<Vec<u8>> {
    from_icns(bundle).or_else(|| from_finder(bundle))
}

pub fn app_icon_png(id: &str) -> Option<Vec<u8>> {
    let app = APPS.iter().find(|a| a.id == id)?;
    install_dirs(app).iter().find_map(|b| icon_of(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32) -> Vec<u8> {
        let mut out = PNG.to_vec();
        out.extend_from_slice(&[0, 0, 0, 13]);
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&width.to_be_bytes());
        out
    }

    fn icns(entries: &[&[u8]]) -> Vec<u8> {
        let mut body = vec![];
        for data in entries {
            body.extend_from_slice(b"ic10");
            body.extend_from_slice(&(data.len() as u32 + 8).to_be_bytes());
            body.extend_from_slice(data);
        }
        let mut out = b"icns".to_vec();
        out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn the_largest_picture_is_taken() {
        let (small, big) = (png(32), png(1024));
        assert_eq!(largest_png(&icns(&[&small, b"jp2 data", &big, &png(64)])), Some(big));
        assert_eq!(largest_png(&icns(&[b"not png"])), None);
        assert_eq!(largest_png(b"icns\0\0\0\x10ic10\xff\xff\xff\xff"), None, "обрезанный файл");
        assert_eq!(largest_png(b"garbage"), None);
    }

    #[test]
    fn a_bundle_icon_is_read_from_its_resources() {
        let d = tempfile::tempdir().unwrap();
        let bundle = d.path().join("A.app");
        std::fs::create_dir_all(bundle.join("Contents/Resources")).unwrap();
        std::fs::write(
            bundle.join("Contents/Info.plist"),
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIconFile</key><string>icon</string></dict></plist>",
        )
        .unwrap();
        std::fs::write(bundle.join("Contents/Resources/icon.icns"), icns(&[&png(256)])).unwrap();
        assert_eq!(icon_of(&bundle), Some(png(256)));
    }
}
