//! Machine list table rows.
use super::text;
use crate::{
    config::Host,
    launcher::{GREEN, MUTED, SELECTION, TEXT, color, rect},
    machine_store::Machine,
};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSObject, NSObjectProtocol};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct TableData {
    pub(super) saved: Vec<Machine>,
    pub(super) active: Option<Host>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<TableData>]
    pub(super) struct MachineRows;
    unsafe impl NSObjectProtocol for MachineRows {}
    unsafe impl NSTableViewDataSource for MachineRows {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn count(&self, _: &NSTableView) -> isize {
            self.ivars().borrow().saved.len() as isize
        }
    }
    unsafe impl NSControlTextEditingDelegate for MachineRows {}
    unsafe impl NSTableViewDelegate for MachineRows {
        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _: &NSTableView, _: isize) -> Option<Retained<NSTableRowView>> {
            let row: Retained<MachineRow> = unsafe { msg_send![MachineRow::alloc(self.mtm()), initWithFrame: objc2_foundation::NSRect::ZERO] };
            Some(row.into_super())
        }
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn cell(&self, _: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            self.make_cell(column, row)
        }
    }
);

define_class!(
    #[unsafe(super = NSTableRowView)]
    #[thread_kind = MainThreadOnly]
    struct MachineRow;
    impl MachineRow {
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, dirty: objc2_foundation::NSRect) {
            color(SELECTION).setFill();
            NSRectFill(dirty);
        }
    }
);

impl MachineRows {
    fn make_cell(&self, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
        let _ = column?;
        let data = self.ivars().borrow();
        let machine = data.saved.get(row as usize)?;
        let current = data
            .active
            .as_ref()
            .is_some_and(|host| machine.matches(host));
        let cell = NSView::initWithFrame(NSView::alloc(self.mtm()), rect(0., 0., 464., 62.));
        for (value, frame, size, tint) in [
            (machine.name.clone(), rect(14., 33., 340., 20.), 14., TEXT),
            (
                format!("{}  /  {}", machine.kind(), machine.address()),
                rect(14., 10., 410., 18.),
                11.,
                MUTED,
            ),
            (
                if current { "Current" } else { "" }.into(),
                rect(376., 33., 70., 20.),
                12.,
                GREEN,
            ),
        ] {
            if value.is_empty() {
                continue;
            }
            let label = NSTextField::labelWithString(&text(&value), self.mtm());
            label.setFrame(frame);
            label.setFont(Some(&NSFont::systemFontOfSize(size)));
            label.setTextColor(Some(&color(tint)));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setToolTip(Some(&text(&value)));
            cell.addSubview(&label);
        }
        Some(cell)
    }
}
