//! Spec 05 3-3: an address too wide for its row hides its parts from the left behind `«`,
//! whose menu lists the parent folders, nearest first; picking one opens it.
use flexdir_core::command::{Command, MenuId};
use flexdir_core::msg::Target;
use flexdir_core::testing::{file, Harness};

fn address(h: &Harness) -> Vec<(String, String)> {
    let pane = h
        .view()
        .panes
        .into_iter()
        .find(|p| p.active)
        .expect("a pane");
    pane.address
        .segments
        .into_iter()
        .map(|(label, path, _)| (label, path))
        .collect()
}

#[test]
fn s05_3_3_the_menu_lists_the_parent_folders_nearest_first() {
    let mut h = Harness::new();
    h.open("C:\\프로젝트\\시험\\원본", vec![file("a", 1)]);
    let parts = address(&h);
    assert_eq!(parts.len(), 4);
    let rows: Vec<String> = h
        .menu(MenuId::Crumbs, Target::Active)
        .into_iter()
        .map(|(label, _, _)| label)
        .collect();
    let mut parents: Vec<String> = parts[..3].iter().map(|(l, _)| l.clone()).collect();
    parents.reverse();
    assert_eq!(rows, parents, "the current folder is not in it");
}

#[test]
fn s05_3_3_picking_a_parent_opens_it() {
    let mut h = Harness::new();
    h.open("C:\\프로젝트\\시험\\원본", vec![file("a", 1)]);
    h.take_effects();
    h.command(Command::OpenCrumb(1), Target::Active);
    h.serve(vec![file("b", 1)]);
    let parts = address(&h);
    assert_eq!(parts.last().map(|(_, p)| p.as_str()), Some("C:\\프로젝트"));
    // Back goes to where the pick was made from, as after a click on the part.
    h.command(Command::GoBack, Target::Active);
    h.serve(vec![file("a", 1)]);
    assert_eq!(address(&h).len(), 4);
}

#[test]
fn s05_3_3_a_part_past_the_end_opens_nothing() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("a", 1)]);
    h.take_effects();
    h.command(Command::OpenCrumb(9), Target::Active);
    assert!(h.take_effects().is_empty());
}
