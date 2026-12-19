//! Builds the Manage Machines window and its controls.
use super::{
    Machines,
    rows::{MachineRows, TableData},
    text,
};
use crate::{
    config::{self},
    launcher::{MUTED, PANEL, SELECTION, TEXT, color, mono, panel, rect},
    machine_store::{self},
};
use objc2::{
    MainThreadOnly, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::MainThreadMarker;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
};

impl Machines {
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, target_path: PathBuf) -> Self {
        let path = target_path.with_extension("machines.json");
        let window = panel(mtm, rect(0., 0., 520., 540.), "Manage Machines");
        let view = window
            .contentView()
            .expect("machine window has a content view");
        let label = |y, height| {
            let label = NSTextField::wrappingLabelWithString(&text(""), mtm);
            label.setFrame(rect(20., y, 584., height));
            label.setTextColor(Some(&color(MUTED)));
            label.setFont(Some(&NSFont::systemFontOfSize(13.)));
            view.addSubview(&label);
            label
        };
        let button = |title: &str, action: Sel, x, y, width| {
            // SAFETY: Each supplied action accepts the button sender.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &text(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            button.setFrame(rect(x, y, width, 28.));
            button.setBordered(false);
            button.setFont(Some(&NSFont::systemFontOfSize(13.)));
            button.setContentTintColor(Some(&color(MUTED)));
            view.addSubview(&button);
            button
        };

        let box_with_color = |fill, radius| {
            let box_view = NSBox::initWithFrame(NSBox::alloc(mtm), rect(0., 0., 0., 0.));
            box_view.setBoxType(NSBoxType::Custom);
            box_view.setTitlePosition(NSTitlePosition::NoTitle);
            box_view.setBorderWidth(0.);
            box_view.setCornerRadius(radius);
            box_view.setFillColor(&color(fill));
            view.addSubview(&box_view);
            box_view
        };
        let option_backgrounds = [box_with_color(SELECTION, 9.), box_with_color(SELECTION, 9.)];
        let footer_rule = box_with_color(0x3a3f5b, 0.);

        let (saved, load_error) = match machine_store::load(&path) {
            Ok(saved) => (saved, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let rows: Retained<MachineRows> = unsafe {
            msg_send![
                super(MachineRows::alloc(mtm).set_ivars(RefCell::new(TableData {
                    saved,
                    active: None
                }))),
                init
            ]
        };
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(20., 166., 584., 204.));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&color(PANEL));
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), rect(0., 0., 464., 232.));
        table.setStyle(NSTableViewStyle::Plain);
        table.setUsesAlternatingRowBackgroundColors(false);
        table.setBackgroundColor(&color(PANEL));
        table.setIntercellSpacing(objc2_foundation::NSSize::new(0., 2.));
        table.setRowHeight(62.);
        table.setHeaderView(None);
        table.setAccessibilityLabel(Some(&text("Saved machines")));
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &text("machine"));
        column.setTitle(&text("Machine"));
        column.setWidth(464.);
        table.addTableColumn(&column);
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*rows)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*rows)));
            table.setTarget(Some(target));
            table.setDoubleAction(Some(sel!(connectClickedMachine:)));
        }
        let menu = NSMenu::new(mtm);
        let manage = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &text("Manage machine…"),
                Some(sel!(showMachineDetails:)),
                &text(""),
            )
        };
        unsafe { manage.setTarget(Some(target)) };
        menu.addItem(&manage);
        // SAFETY: Menu actions target the retained application delegate.
        unsafe { table.setMenu(Some(&menu)) };
        scroll.setDocumentView(Some(&table));
        view.addSubview(&scroll);
        table.reloadData();

        let title = NSTextField::labelWithString(&text("MACHINES"), mtm);
        title.setFont(Some(&NSFont::systemFontOfSize_weight(27., 0.35)));
        title.setTextColor(Some(&color(0xe4e9fb)));
        title.setFrame(rect(155., 418., 440., 24.));
        view.addSubview(&title);
        let back_button = button("‹ MACHINES", sel!(backToMachines:), 20., 420., 115.);
        let add_remote = button("+ SSH", sel!(addRemoteMachine:), 350., 420., 70.);
        let local_option = [label(0., 20.), label(0., 36.)];
        let ssh_option = [label(0., 20.), label(0., 36.)];
        for heading in [&local_option[0], &ssh_option[0]] {
            heading.setFont(Some(&NSFont::systemFontOfSize_weight(15., 0.3)));
            heading.setTextColor(Some(&color(0xe4e9fb)));
        }
        let create_vm = button("+ VM", sel!(createLocalVM:), 422., 420., 72.);
        let remove = button("Remove", sel!(removeMachine:), 502., 420., 102.);
        let hint = label(119., 36.);
        let input = NSTextField::textFieldWithString(&text(""), mtm);
        input.setFrame(rect(20., 87., 244., 24.));
        input.setBezeled(true);
        input.setFont(Some(&mono(13.)));
        input.setTextColor(Some(&color(TEXT)));
        view.addSubview(&input);
        let guest_user = NSTextField::textFieldWithString(&text(""), mtm);
        guest_user.setFrame(rect(20., 53., 244., 24.));
        guest_user.setBezeled(true);
        guest_user.setFont(Some(&mono(13.)));
        guest_user.setTextColor(Some(&color(TEXT)));
        guest_user.setPlaceholderString(Some(&text("Guest username")));
        guest_user.setAccessibilityLabel(Some(&text("Guest username")));
        view.addSubview(&guest_user);
        let guest_password = NSSecureTextField::initWithFrame(
            NSSecureTextField::alloc(mtm),
            rect(270., 53., 244., 24.),
        );
        guest_password.setBezeled(true);
        guest_password.setFont(Some(&mono(13.)));
        guest_password.setTextColor(Some(&color(TEXT)));
        guest_password.setAccessibilityLabel(Some(&text("Guest password")));
        guest_password.setToolTip(Some(&text(
            "Use your guest password when installing apps. Leave it blank to generate one.",
        )));
        view.addSubview(&guest_password);
        let specs = ["CPUs", "Memory GiB", "Disk GiB"].map(|name| {
            let slider = unsafe {
                NSSlider::sliderWithValue_minValue_maxValue_target_action(
                    1.,
                    0.,
                    1.,
                    Some(target),
                    Some(sel!(vmSpecsChanged:)),
                    mtm,
                )
            };
            slider.setAccessibilityLabel(Some(&text(name)));
            view.addSubview(&slider);
            slider
        });
        let spec_values = [(); 3].map(|_| {
            let value = NSTextField::labelWithString(&text(""), mtm);
            value.setFont(Some(&mono(11.)));
            value.setTextColor(Some(&color(TEXT)));
            view.addSubview(&value);
            value
        });
        let save = button("Save Machine", sel!(saveMachine:), 440., 85., 164.);
        let cancel = button("Cancel", sel!(cancelRemoveMachine:), 340., 85., 94.);
        let open_vm = button("Start VM", sel!(startLocalVM:), 270., 85., 96.);
        let setup_vm = button("Set up access…", sel!(setupLocalVM:), 371., 85., 126.);
        let install = button("Install agent", sel!(installRemoteAgent:), 372., 85., 125.);
        let connect = button("Connect", sel!(connectMachine:), 502., 85., 102.);
        for action in [&open_vm, &connect, &cancel, &save] {
            action.setBordered(true);
        }
        save.setContentTintColor(None);
        let feedback = label(10., 63.);
        feedback.setFont(Some(&NSFont::systemFontOfSize(12.)));
        let vm_identity = label(0., 24.);
        vm_identity.setFont(Some(&NSFont::systemFontOfSize_weight(16., 0.3)));
        vm_identity.setTextColor(Some(&color(0xe4e9fb)));
        let vm_summary = label(0., 26.);
        vm_summary.setFont(Some(&mono(12.)));
        vm_summary.setTextColor(Some(&color(TEXT)));
        let vm_options = button("Customize settings", sel!(toggleVmOptions:), 0., 0., 150.);
        let operation_title = label(0., 24.);
        operation_title.setFont(Some(&NSFont::systemFontOfSize_weight(17., 0.3)));
        operation_title.setTextColor(Some(&color(0xe4e9fb)));
        let vm_status = label(0., 40.);
        vm_status.setTextColor(Some(&color(TEXT)));
        let progress = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            rect(28., 68., 464., 14.),
        );
        progress.setIndeterminate(true);
        progress.setDisplayedWhenStopped(false);
        progress.setHidden(true);
        progress.setAccessibilityLabel(Some(&text("Machine operation in progress")));
        view.addSubview(&progress);
        let details_button = button(
            "Details…",
            sel!(showSelectedMachineDetails:),
            28.,
            24.,
            216.,
        );
        let subtitle = label(408., 48.);
        let field_labels = std::array::from_fn(|_| label(0., 18.));
        let close = crate::launcher::button(
            mtm,
            "×",
            &window,
            sel!(orderOut:),
            rect(464., 492., 28., 28.),
        );
        close.setFont(Some(&mono(18.)));
        close.setToolTip(Some(&text("Close machines")));
        close.setAccessibilityLabel(Some(&text("Close machines")));
        view.addSubview(&close);

        let machines = Self {
            window,
            rows,
            table,
            scroll,
            subtitle,
            local_option,
            ssh_option,
            option_backgrounds,
            vm_identity,
            vm_summary,
            vm_options,
            editing_vm_options: false,
            operation_title,
            footer_rule,
            field_labels,
            input,
            guest_user,
            guest_password,
            specs,
            spec_values,
            hint,
            feedback,
            vm_status,
            progress,
            add_remote,
            create_vm,
            save,
            cancel,
            open_vm,
            setup_vm,
            install,
            connect,
            remove,
            back_button,
            details_button,
            title,
            close,
            details: false,
            confirming_removal: false,
            path,
            target_path,
            load_error,
            editing: None,
            selection: -1,
            pending: None,
            vms: HashMap::new(),
            verified_access: HashMap::new(),
            repair_agent: HashSet::new(),
            runtime: None,
            vm_data_directory: config::directory(),
        };
        machines.update_controls();
        if let Some(error) = &machines.load_error {
            machines.error(error);
        }
        machines
    }

    #[cfg(test)]
    #[allow(dead_code, reason = "used by the standalone AppKit integration test")]
    pub fn use_vm_data_directory(&mut self, directory: PathBuf) {
        self.vm_data_directory = directory;
    }

    #[cfg(test)]
    #[allow(dead_code, reason = "used by the standalone AppKit integration test")]
    pub fn hold_vm_runtime_preparation(
        &mut self,
    ) -> std::sync::mpsc::Sender<Result<PathBuf, String>> {
        let (sender, installer) = std::sync::mpsc::channel();
        self.runtime = Some(super::RuntimePreparation {
            installer,
            queued: HashMap::new(),
        });
        sender
    }
}
