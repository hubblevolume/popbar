//! Read Microsoft Word's complete selection through its scripting interface.
//!
//! macOS Accessibility reports only the part of a Word selection that is on
//! screen: a selection that crosses a page break reads as the last visible
//! page. Word itself knows the whole selection, so when the click comes from
//! Word the translate action asks Word for the selection before handing it to
//! the extension. Only the selection is requested, never the document, and
//! no selected text is logged.

use crate::extensions::{automation_denied, osascript};

/// Stay within the same size budget used for copied text.
const MAX_BYTES: usize = 3 * 51_200;

/// The current selection of Word's active document. Compiling this script
/// doesn't contact Word; running it needs Automation permission.
const SCRIPT: &str = r#"on run argv
	tell application id "com.microsoft.Word"
		with timeout of 4 seconds
			set selectionText to content of selection
		end timeout
	end tell
	return selectionText
end run"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// Nothing is selected (the insertion point only).
    Empty,
    /// macOS hasn't allowed PopBar to control Word.
    Denied,
    /// Word has no active document or no reachable selection.
    NoSelection,
    TooLarge,
    Failed,
}

/// A message that tells the person what to do next, never the selection.
pub fn recovery(error: SelectionError) -> String {
    match error {
        SelectionError::Denied => {
            "请在「系统设置 › 隐私与安全性 › 自动化」允许 PopBar 控制 Microsoft Word".to_owned()
        }
        SelectionError::Empty | SelectionError::NoSelection => {
            "先在 Word 里选中文字，或按 ⌘C 后再点一次".to_owned()
        }
        SelectionError::TooLarge => "选区太长，请分段翻译".to_owned(),
        SelectionError::Failed => "读取 Word 选区失败，请先按 ⌘C 再点一次".to_owned(),
    }
}

pub fn full_selection() -> Result<String, SelectionError> {
    let output = osascript(SCRIPT).map_err(|_| SelectionError::Failed)?;
    if !output.status.success() {
        return Err(if automation_denied(&output.stderr) {
            SelectionError::Denied
        } else {
            let reason = String::from_utf8_lossy(&output.stderr);
            if reason.contains("-1728") || reason.contains("-1719") {
                SelectionError::NoSelection
            } else {
                SelectionError::Failed
            }
        });
    }
    let text = normalize(&output.stdout).ok_or(SelectionError::Empty)?;
    if text.len() > MAX_BYTES {
        return Err(SelectionError::TooLarge);
    }
    Ok(text)
}

/// Word writes paragraph marks as carriage returns; osascript appends one
/// newline to its own output. Normalise both and drop the transport newline.
fn normalize(stdout: &[u8]) -> Option<String> {
    let raw = String::from_utf8_lossy(stdout);
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim_end_matches(['\n', '\r']).to_owned();
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_paragraphs_become_line_breaks() {
        assert_eq!(
            normalize("第一行\r第二行\r\n第三行\n".as_bytes()).as_deref(),
            Some("第一行\n第二行\n第三行")
        );
    }

    #[test]
    fn whitespace_only_is_empty() {
        assert_eq!(normalize(b"\r\n\n"), None);
    }
}
