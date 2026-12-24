use lx_app::EditSyncState;
use lx_semantic::transfer::Group;
use slint::Model;

pub fn dialog_rows(dialog: &EditSyncState) -> Vec<lx_app::EditSyncRow> {
    let left = dialog.get_rows_left();
    let right = dialog.get_rows_right();
    left.iter()
        .chain(right.iter())
        .collect()
}

pub fn assert_dialog_empty(dialog: &EditSyncState) {
    assert!(dialog.get_open());
    assert!(!dialog.get_confirm_enabled());
    assert!(dialog_rows(dialog).iter().all(|r| !r.checked && !r.mixed));
}

pub fn tick_paste_previous_groups(dialog: &EditSyncState) {
    for group in Group::ALL {
        if group.available() && !matches!(group, Group::CropGeometry | Group::Masks) {
            tick_group(dialog, group);
        }
    }
}

pub fn tick_group(dialog: &EditSyncState, group: Group) {
    let gi = group as i32;
    let rows = dialog_rows(dialog);
    if let Some(row) = rows
        .iter()
        .find(|r| r.setting_index < 0 && r.group_index == gi)
    {
        dialog.invoke_toggle(row.row_index);
        return;
    }
    let row = rows
        .iter()
        .find(|r| r.setting_index >= 0 && r.group_index == gi)
        .unwrap_or_else(|| panic!("group {} row", group.name()));
    if !row.checked {
        dialog.invoke_toggle(row.row_index);
    }
}

pub fn tick_setting(dialog: &EditSyncState, setting_index: usize) {
    let si = setting_index as i32;
    let row = dialog_rows(dialog)
        .into_iter()
        .find(|r| r.setting_index == si)
        .expect("setting row");
    if !row.checked {
        dialog.invoke_toggle(row.row_index);
    }
}

pub fn row_by_label(dialog: &EditSyncState, label: &str) -> lx_app::EditSyncRow {
    dialog_rows(dialog)
        .into_iter()
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("row {label}"))
}
