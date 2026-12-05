//! Files attached to a card's draft prompt (`commands.md` section 4.13): the rules that do not
//! need the store, the copies on disk, and the prompt block of a fresh launch.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use switchyard_model::{AttachmentKind, AttachmentWarning, CardAttachment, CoreError, ErrorCode};
use switchyard_platform::paths::DataDir;
use switchyard_store::AttachmentRow;

use crate::error::{err, internal, invalid};

/// 20 MiB per file.
pub(crate) const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// 20 attachments per card.
pub(crate) const MAX_PER_CARD: usize = 20;
const NAME_MAX_CHARS: usize = 200;
const SNIFF_BYTES: usize = 8 * 1024;
const TEXT_MAX_BYTES: u64 = 256 * 1024;

/// The card's attachments folder.
pub(crate) fn card_dir(data: &DataDir, card_id: &str) -> Result<PathBuf, CoreError> {
    data.card_attachments_dir(card_id)
        .map_err(|_| internal("the card ID is not a valid folder name"))
}

pub(crate) fn dto(data: &DataDir, row: &AttachmentRow) -> CardAttachment {
    let path = card_dir(data, &row.card_id)
        .map(|d| d.join(&row.name))
        .unwrap_or_default();
    CardAttachment {
        id: row.id.clone(),
        name: row.name.clone(),
        path: path.to_string_lossy().into_owned(),
        size_bytes: row.size_bytes,
        kind: row.kind,
        warning: row.warning,
        created_at: row.created_at,
    }
}

/// The name rule: 1 to 200 characters, no `/`, NUL or control character, not `.` or `..`,
/// not starting with `.`.
pub(crate) fn check_name(name: &str) -> Result<(), CoreError> {
    let count = name.chars().count();
    let ok = (1..=NAME_MAX_CHARS).contains(&count)
        && !name.starts_with('.')
        && !name.chars().any(|c| c == '/' || c.is_control());
    if ok {
        Ok(())
    } else {
        Err(invalid("name", "invalidName"))
    }
}

pub(crate) fn kind_of(name: &str) -> AttachmentKind {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp") => AttachmentKind::Image,
        Some("pdf") => AttachmentKind::Pdf,
        _ => AttachmentKind::Other,
    }
}

pub(crate) fn mime_of(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

/// The warning of a copy: for `other` files, a NUL byte in the first 8 KiB, else a size over
/// 256 KiB.
pub(crate) fn warning_of(
    kind: AttachmentKind,
    head: &[u8],
    size: u64,
) -> Option<AttachmentWarning> {
    if kind != AttachmentKind::Other {
        return None;
    }
    if head.iter().take(SNIFF_BYTES).any(|b| *b == 0) {
        Some(AttachmentWarning::UnreadableFormat)
    } else if size > TEXT_MAX_BYTES {
        Some(AttachmentWarning::TextTooLarge)
    } else {
        None
    }
}

/// `name`, or `stem (2).ext`, `stem (3).ext`, … until it is not in `taken` (lowercase names).
pub(crate) fn free_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(&name.to_lowercase()) {
        return name.to_string();
    }
    // The extension is what follows the last dot, unless the dot starts the name (excluded by
    // the name rule) — `Makefile` has none.
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2u32..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken.contains(&candidate.to_lowercase()))
        .unwrap_or_else(|| name.to_string())
}

pub(crate) fn too_large(actual: u64) -> CoreError {
    CoreError {
        code: ErrorCode::AttachmentTooLarge,
        message: "a file is larger than 20 MiB".to_string(),
        details: Some(Box::new(switchyard_model::ErrorDetails::Limit {
            limit: MAX_FILE_BYTES,
            actual,
        })),
    }
}

pub(crate) fn too_many(actual: usize) -> CoreError {
    CoreError {
        code: ErrorCode::TooManyAttachments,
        message: "a card holds at most 20 attachments".to_string(),
        details: Some(Box::new(switchyard_model::ErrorDetails::Limit {
            limit: MAX_PER_CARD as u64,
            actual: actual as u64,
        })),
    }
}

/// The first bytes of a file, for the warning.
pub(crate) fn read_head(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    fs::File::open(path)?
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)?;
    Ok(head)
}

/// Creates the card's folder with mode 0700.
pub(crate) fn create_dir(dir: &Path) -> Result<(), CoreError> {
    let storage = |_| {
        err(
            ErrorCode::Storage,
            "the attachments folder could not be created",
        )
    };
    fs::create_dir_all(dir).map_err(storage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(storage)?;
    }
    Ok(())
}

/// The prompt of a fresh launch with attachments: `prompt`, a blank line, `Attached files:`,
/// then one `- <path>` line per file. With an empty prompt, only the block.
pub(crate) fn with_block(prompt: &str, paths: &[PathBuf]) -> String {
    if paths.is_empty() {
        return prompt.to_string();
    }
    let mut block = String::from("Attached files:");
    for path in paths {
        block.push_str("\n- ");
        block.push_str(&path.to_string_lossy());
    }
    if prompt.trim().is_empty() {
        block
    } else {
        format!("{prompt}\n\n{block}")
    }
}

/// Removes, under `<data>/attachments`, every folder whose card has no attachment rows and
/// every file no row names. Best effort: errors are ignored.
pub(crate) fn clean_up(data: &DataDir, names: &[(String, String)]) {
    let root = data.attachments_dir();
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let folder = entry.file_name().to_string_lossy().into_owned();
        let kept: HashSet<&str> = names
            .iter()
            .filter(|(card, _)| *card == folder)
            .map(|(_, name)| name.as_str())
            .collect();
        if !path.is_dir() || kept.is_empty() {
            let _ = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            continue;
        }
        if let Ok(files) = fs::read_dir(&path) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if !kept.contains(name.as_str()) {
                    let p = file.path();
                    let _ = if p.is_dir() {
                        fs::remove_dir_all(&p)
                    } else {
                        fs::remove_file(&p)
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_a_clash_take_a_number_before_the_extension() {
        let taken: HashSet<String> = ["spec.pdf", "spec (2).pdf", "makefile"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        assert_eq!(free_name("Spec.PDF", &taken), "Spec (3).PDF");
        assert_eq!(free_name("Makefile", &taken), "Makefile (2)");
        assert_eq!(free_name("new.txt", &taken), "new.txt");
        assert_eq!(
            free_name("a.tar.gz", &HashSet::from(["a.tar.gz".into()])),
            "a.tar (2).gz"
        );
    }

    #[test]
    fn the_name_rule() {
        for ok in [
            "a",
            "spec.pdf",
            "pasted-20261130-101500.png",
            &"x".repeat(200),
        ] {
            assert!(check_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            ".env",
            "a/b",
            "a\u{0}b",
            "a\nb",
            &"x".repeat(201),
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn kinds_and_warnings() {
        assert_eq!(kind_of("a.PNG"), AttachmentKind::Image);
        assert_eq!(kind_of("a.jpeg"), AttachmentKind::Image);
        assert_eq!(kind_of("a.webp"), AttachmentKind::Image);
        assert_eq!(kind_of("a.pdf"), AttachmentKind::Pdf);
        assert_eq!(kind_of("a.heic"), AttachmentKind::Other);
        assert_eq!(kind_of("Makefile"), AttachmentKind::Other);
        assert_eq!(warning_of(AttachmentKind::Image, b"\0", 1 << 30), None);
        assert_eq!(
            warning_of(AttachmentKind::Other, b"PK\x03\x04\0", 10),
            Some(AttachmentWarning::UnreadableFormat)
        );
        assert_eq!(
            warning_of(AttachmentKind::Other, b"text", TEXT_MAX_BYTES + 1),
            Some(AttachmentWarning::TextTooLarge)
        );
        assert_eq!(
            warning_of(AttachmentKind::Other, b"text", TEXT_MAX_BYTES),
            None
        );
    }

    #[test]
    fn the_prompt_block() {
        let paths = [PathBuf::from("/d/a.png"), PathBuf::from("/d/b c.pdf")];
        assert_eq!(
            with_block("Do it", &paths),
            "Do it\n\nAttached files:\n- /d/a.png\n- /d/b c.pdf"
        );
        assert_eq!(
            with_block("  ", &paths),
            "Attached files:\n- /d/a.png\n- /d/b c.pdf"
        );
        assert_eq!(with_block("Do it", &[]), "Do it");
    }
}
