//! The settings panel as mockup d1 lays it out: the projected rows, some of them two to a
//! line, a rule above each section.
use std::rc::Rc;

use flexdir_core::command::Command;
use flexdir_core::settings::{PanelRow, Shown, PANEL};
use flexdir_core::view::SettingRowView;
use slint::{ModelRc, VecModel};

use crate::ui;

/// The `PANEL` row each projected row was made from. The projection leaves out a `Shown` row
/// with nothing to say; one that is there is a note, and no `Shown` row of the table is
/// followed by a note of its own.
fn origins(rows: &[SettingRowView]) -> Vec<PanelRow> {
    let mut out = Vec::with_capacity(rows.len());
    for from in PANEL {
        let Some(row) = rows.get(out.len()) else {
            break;
        };
        let made = match from {
            PanelRow::Shown(_) => matches!(row, SettingRowView::Note(_)),
            _ => true,
        };
        if made {
            out.push(*from);
        }
    }
    out
}

/// Rows the mockup puts on the line of the row before them.
fn shares_line(before: PanelRow, row: PanelRow) -> bool {
    use PanelRow::{Button, Note, Setting, Shown as Says};
    matches!(
        (before, row),
        (Says(Shown::Version), Button(Command::CheckUpdate))
            | (Button(Command::OpenStateFolder), Says(Shown::StateFolder))
            | (
                Setting("startFolder"),
                Button(Command::UseCurrentFolderAsStart)
            )
            | (Setting("terminalExecutable"), Setting("terminalArguments"))
            | (Button(Command::TestTerminal), Note(_))
    )
}

fn texts(labels: impl IntoIterator<Item = &'static str>) -> ModelRc<slint::SharedString> {
    let labels: Vec<slint::SharedString> = labels.into_iter().map(Into::into).collect();
    ModelRc::from(Rc::new(VecModel::from(labels)))
}

/// What a projected row draws; a rule draws nothing of its own.
fn item(index: usize, row: &SettingRowView, from: PanelRow) -> Option<ui::SettingItem> {
    let mut item = ui::SettingItem {
        row: i32::try_from(index).unwrap_or(i32::MAX),
        enabled: true,
        ..Default::default()
    };
    match row {
        SettingRowView::Rule => return None,
        SettingRowView::Heading(text) => {
            item.kind = ui::SettingKind::Heading;
            item.text = (*text).into();
        }
        SettingRowView::Radio {
            options, enabled, ..
        } => {
            item.kind = ui::SettingKind::Radio;
            let chosen = options.iter().position(|(_, _, on)| *on);
            item.selected = chosen.map_or(-1, |i| i as i32);
            item.options = texts(options.iter().map(|(_, label, _)| *label));
            item.enabled = *enabled;
        }
        SettingRowView::Check { label, checked, .. } => {
            item.kind = ui::SettingKind::Check;
            item.text = (*label).into();
            item.checked = *checked;
        }
        SettingRowView::Text {
            key,
            text,
            enabled,
            error,
        } => {
            item.kind = ui::SettingKind::Text;
            item.key = (*key).into();
            item.text = text.as_str().into();
            item.enabled = *enabled;
            item.error = error.as_deref().unwrap_or_default().into();
        }
        SettingRowView::Combo {
            options, selected, ..
        } => {
            item.kind = ui::SettingKind::Combo;
            item.selected = *selected as i32;
            item.options = texts(options.iter().copied());
        }
        SettingRowView::Button { label, enabled, .. } => {
            item.kind = ui::SettingKind::Button;
            item.text = (*label).into();
            item.enabled = *enabled;
        }
        SettingRowView::Note(text) => {
            item.kind = ui::SettingKind::Note;
            // The version line says its number in bold after the word before it.
            match text.split_once(' ') {
                Some((word, number)) if from == PanelRow::Shown(Shown::Version) => {
                    item.text = format!("{word} ").into();
                    item.strong = number.into();
                }
                _ => item.text = text.as_str().into(),
            }
        }
    }
    Some(item)
}

/// The projected rows as drawn lines.
pub(super) fn lines(rows: &[SettingRowView]) -> Vec<ui::SettingLine> {
    let origins = origins(rows);
    let mut out: Vec<ui::SettingLine> = Vec::new();
    let mut before: Option<PanelRow> = None;
    for (index, (row, &from)) in rows.iter().zip(&origins).enumerate() {
        let previous = before.replace(from);
        let Some(item) = item(index, row, from) else {
            continue;
        };
        let joins = previous.is_some_and(|previous| shares_line(previous, from));
        match out.last_mut() {
            Some(line) if joins => line.second = item,
            _ => {
                let closes = from == PanelRow::Button(Command::CloseSettings);
                let section = matches!(from, PanelRow::Heading(_)) && !out.is_empty();
                out.push(ui::SettingLine {
                    first: item,
                    second: ui::SettingItem::default(),
                    ruled: section || closes || previous == Some(PanelRow::Rule),
                    trailing: closes,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use flexdir_core::settings::{PanelRow, Shown, PANEL};
    use flexdir_core::view::SettingRowView;

    use super::{lines, origins};
    use crate::ui::SettingKind;

    /// Every `PANEL` row as the projection draws it, `Shown` rows saying something or not.
    fn projected(says: bool) -> Vec<SettingRowView> {
        let rows = PANEL.iter().filter_map(|row| match row {
            PanelRow::Heading(text) => Some(SettingRowView::Heading(text)),
            PanelRow::Rule => Some(SettingRowView::Rule),
            PanelRow::Note(text) => Some(SettingRowView::Note((*text).to_string())),
            PanelRow::Button(cmd) => Some(SettingRowView::Button {
                cmd: *cmd,
                label: "버튼",
                enabled: true,
            }),
            PanelRow::Shown(_) => says.then(|| SettingRowView::Note("버전 1.2.3".into())),
            PanelRow::Setting(key) => Some(SettingRowView::Check {
                key,
                label: "설정",
                checked: false,
            }),
        });
        rows.collect()
    }

    #[test]
    fn each_projected_row_is_traced_to_its_table_row_whether_the_shown_rows_speak_or_not() {
        let all = origins(&projected(true));
        assert_eq!(all, PANEL.to_vec());
        let quiet = origins(&projected(false));
        let said = |row: &&PanelRow| !matches!(row, PanelRow::Shown(_));
        assert_eq!(
            quiet,
            PANEL.iter().filter(said).copied().collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_version_shares_its_line_with_the_update_button_and_reads_its_number_in_bold() {
        let lines = lines(&projected(true));
        let version = &lines[1];
        assert_eq!(
            (version.first.text.as_str(), version.first.strong.as_str()),
            ("버전 ", "1.2.3")
        );
        assert_eq!(version.second.kind, SettingKind::Button);
        assert!(lines[0].first.kind == SettingKind::Heading && !lines[0].ruled);
        // Every setting is drawn as a check box here; the last one is the untitled section's.
        let hidden = lines.iter().rfind(|l| l.first.kind == SettingKind::Check);
        assert!(
            hidden.is_some_and(|l| l.ruled),
            "the untitled section starts with its rule"
        );
        assert!(
            lines.iter().all(|l| l.first.kind != SettingKind::None),
            "a rule is no line of its own"
        );
        let last = lines.last().expect("the panel has lines");
        assert!(last.ruled && last.trailing && last.first.kind == SettingKind::Button);
        assert_eq!(PANEL[1], PanelRow::Shown(Shown::Version));
    }
}
