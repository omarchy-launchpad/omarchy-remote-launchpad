//! AppKit machine list and onboarding actions.
use crate::{
    config::{self, Host},
    launcher::{GREEN, MUTED, PANEL, SELECTION, TEXT, color, mono, panel, rect},
    machine_store::{self, HostSpecs, Machine, MachineConnection, VmSpecs},
    remote::{self, App, Task},
    vm_run::{self, VmRun},
};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSIndexSet, NSObject, NSObjectProtocol, NSString, NSUserName,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

const PILL: f64 = 96.;

pub struct CatalogueCheck(Instant, Task<Vec<App>>);

impl CatalogueCheck {
    pub fn start(host: &Host) -> Result<Self, String> {
        Ok(Self(Instant::now(), remote::catalogue(host)?))
    }

    pub fn poll(&self) -> Option<Result<usize, String>> {
        if let Some(result) = self.1.poll() {
            return Some(result.and_then(|apps| {
                if apps.is_empty() {
                    Err("No desktop apps found. Log in to Omarchy and try again.".into())
                } else {
                    Ok(apps.len())
                }
            }));
        }
        (self.0.elapsed() >= Duration::from_secs(30))
            .then(|| Err("Timed out reading desktop apps.".into()))
    }
}

fn text(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}

#[derive(Default)]
struct TableData {
    saved: Vec<Machine>,
    active: Option<Host>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<TableData>]
    struct MachineRows;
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
                format!("{} · {}", machine.kind(), machine.address()),
                rect(14., 10., 410., 18.),
                11.,
                MUTED,
            ),
            (
                if current { "Active" } else { "→" }.into(),
                rect(376., 33., 70., 20.),
                12.,
                GREEN,
            ),
        ] {
            let label = NSTextField::labelWithString(&text(&value), self.mtm());
            label.setFrame(frame);
            label.setFont(Some(&mono(size)));
            label.setTextColor(Some(&color(tint)));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setToolTip(Some(&text(&value)));
            cell.addSubview(&label);
        }
        Some(cell)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NewMachine {
    Remote,
    Vm,
}

enum Operation {
    Checking(CatalogueCheck),
    Installing(Instant, Task<()>),
    PreparingVm(vm_run::PreparedVm),
    WaitingForDesktop(Receiver<Result<(), String>>),
}

struct RuntimePreparation {
    installer: Receiver<Result<PathBuf, String>>,
    queued: HashMap<u16, Machine>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VmState {
    External,
    Stopped,
    Starting,
    Running,
}

pub struct Machines {
    window: Retained<NSWindow>,
    rows: Retained<MachineRows>,
    table: Retained<NSTableView>,
    scroll: Retained<NSScrollView>,
    subtitle: Retained<NSTextField>,
    field_labels: [Retained<NSTextField>; 4],
    input: Retained<NSTextField>,
    guest_user: Retained<NSTextField>,
    guest_password: Retained<NSSecureTextField>,
    // CPUs, memory GiB and disk GiB for a new VM, with the value under each slider.
    specs: [Retained<NSSlider>; 3],
    spec_values: [Retained<NSTextField>; 3],
    hint: Retained<NSTextField>,
    feedback: Retained<NSTextField>,
    vm_status: Retained<NSTextField>,
    progress: Retained<NSBox>,
    // Bottom edge of the strip the progress pill swings along.
    progress_y: Cell<f64>,
    progress_started: Instant,
    add_remote: Retained<NSButton>,
    create_vm: Retained<NSButton>,
    save: Retained<NSButton>,
    cancel: Retained<NSButton>,
    open_vm: Retained<NSButton>,
    setup_vm: Retained<NSButton>,
    install: Retained<NSButton>,
    connect: Retained<NSButton>,
    remove: Retained<NSButton>,
    back_button: Retained<NSButton>,
    details_button: Retained<NSButton>,
    title: Retained<NSTextField>,
    close: Retained<NSButton>,
    details: bool,
    confirming_removal: bool,
    path: PathBuf,
    target_path: PathBuf,
    load_error: Option<String>,
    editing: Option<NewMachine>,
    selection: isize,
    pending: Option<(Host, Operation)>,
    vms: HashMap<u16, VmRun>,
    verified_access: HashMap<u16, String>,
    repair_agent: HashSet<u16>,
    runtime: Option<RuntimePreparation>,
    vm_data_directory: PathBuf,
}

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
            label.setFont(Some(&mono(12.)));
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
            button.setFont(Some(&mono(12.)));
            button.setContentTintColor(Some(&color(MUTED)));
            view.addSubview(&button);
            button
        };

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
        title.setFont(Some(&mono(16.)));
        title.setTextColor(Some(&color(GREEN)));
        title.setFrame(rect(155., 418., 440., 24.));
        view.addSubview(&title);
        let back_button = button("‹ MACHINES", sel!(backToMachines:), 20., 420., 115.);
        let add_remote = button("+ SSH", sel!(addRemoteMachine:), 350., 420., 70.);
        let create_vm = button("+ VM", sel!(createLocalVM:), 422., 420., 72.);
        let remove = button("Remove", sel!(removeMachine:), 502., 420., 102.);
        let hint = label(119., 36.);
        let input = NSTextField::textFieldWithString(&text(""), mtm);
        input.setFrame(rect(20., 87., 244., 24.));
        input.setBezeled(false);
        input.setDrawsBackground(false);
        input.setFont(Some(&mono(13.)));
        input.setTextColor(Some(&color(TEXT)));
        view.addSubview(&input);
        let guest_user = NSTextField::textFieldWithString(&text(""), mtm);
        guest_user.setFrame(rect(20., 53., 244., 24.));
        guest_user.setBezeled(false);
        guest_user.setDrawsBackground(false);
        guest_user.setFont(Some(&mono(13.)));
        guest_user.setTextColor(Some(&color(TEXT)));
        guest_user.setPlaceholderString(Some(&text("Guest username")));
        guest_user.setAccessibilityLabel(Some(&text("Guest username")));
        view.addSubview(&guest_user);
        let guest_password = NSSecureTextField::initWithFrame(
            NSSecureTextField::alloc(mtm),
            rect(270., 53., 244., 24.),
        );
        guest_password.setBezeled(false);
        guest_password.setDrawsBackground(false);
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
        feedback.setFont(Some(&mono(11.)));
        let vm_status = label(0., 40.);
        vm_status.setTextColor(Some(&color(TEXT)));
        let progress = NSBox::initWithFrame(NSBox::alloc(mtm), rect(28., 68., PILL, 4.));
        progress.setBoxType(NSBoxType::Custom);
        progress.setTitlePosition(NSTitlePosition::NoTitle);
        progress.setBorderWidth(0.);
        progress.setCornerRadius(2.);
        progress.setFillColor(&color(GREEN));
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
            progress_y: Cell::new(68.),
            progress_started: Instant::now(),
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
            machines.message(error);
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
        self.runtime = Some(RuntimePreparation {
            installer,
            queued: HashMap::new(),
        });
        sender
    }

    pub fn present(&mut self) {
        if self.table.selectedRow() < 0 && self.editing.is_none() && self.table.numberOfRows() > 0 {
            let active = self.rows.ivars().borrow();
            let row = active
                .active
                .as_ref()
                .and_then(|host| {
                    active
                        .saved
                        .iter()
                        .position(|machine| machine.matches(host))
                })
                .unwrap_or(0);
            drop(active);
            self.select(row);
        }
        self.window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        NSApplication::sharedApplication(self.window.mtm()).activateIgnoringOtherApps(true);
    }

    pub fn dismiss(&self) {
        self.window.orderOut(None);
    }

    pub fn set_current(&mut self, host: Option<&Host>) {
        let connected = self
            .selected()
            .is_some_and(|machine| host.is_some_and(|host| machine.matches(host)));
        let feedback = self.feedback.stringValue();
        if let Some(host) = host
            && self.load_error.is_none()
        {
            let mut saved = self.rows.ivars().borrow().saved.clone();
            if !saved.iter().any(|machine| machine.matches(host)) {
                saved.push(Machine::from_host(host));
                if let Err(error) = machine_store::save(&self.path, &saved) {
                    self.message(&error);
                }
                self.rows.ivars().borrow_mut().saved = saved;
            }
        }
        self.rows.ivars().borrow_mut().active = host.cloned();
        self.reload_rows();
        if connected && feedback.to_string().starts_with("Connected to ") {
            self.feedback.setStringValue(&feedback);
            self.feedback.setToolTip(Some(&feedback));
        }
    }

    pub fn load_current(&self) -> Result<Host, String> {
        Host::load_from(&self.target_path)
    }

    pub fn guest_password_file(&self, host: &Host) -> Option<PathBuf> {
        self.rows
            .ivars()
            .borrow()
            .saved
            .iter()
            .find(|machine| machine.matches(host))?
            .guest_password_file(&self.vm_data_directory.join("VMs"))
    }

    fn selected(&self) -> Option<Machine> {
        self.rows
            .ivars()
            .borrow()
            .saved
            .get(self.table.selectedRow() as usize)
            .cloned()
    }

    fn select(&mut self, row: usize) {
        self.table
            .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        self.table.scrollRowToVisible(row as isize);
        self.selection_changed();
    }

    fn reload_rows(&mut self) {
        let last = self.table.selectedRow();
        self.table.reloadData();
        if last >= 0 && last < self.table.numberOfRows() {
            self.select(last as usize);
        }
    }

    fn selection_changed(&mut self) {
        self.confirming_removal = false;
        self.message(self.load_error.as_deref().unwrap_or(""));
        self.selection = self.table.selectedRow();
        self.editing = None;
        self.guest_password.setStringValue(&text(""));
        if let Some(Machine {
            connection: MachineConnection::Vm { user, port, .. },
            ..
        }) = self.selected()
        {
            let suggestion = if user.is_empty() {
                mac_guest_username()
            } else {
                user
            };
            self.set_input("Guest username", &suggestion);
            if let Some(run) = self.vms.get(&port) {
                self.message(run.message());
            } else if let Some(runtime) = &self.runtime
                && runtime.queued.contains_key(&port)
            {
                self.message("Preparing the Omarchy runtime…");
            }
        }
        self.update_controls();
    }

    fn set_input(&self, label: &str, value: &str) {
        self.input.setPlaceholderString(Some(&text(label)));
        self.input.setAccessibilityLabel(Some(&text(label)));
        self.input.setStringValue(&text(value));
    }

    fn message(&self, value: &str) {
        if self.confirming_removal {
            return;
        }
        self.feedback.setStringValue(&text(value));
        self.feedback.setToolTip(Some(&text(value)));
    }

    fn store(&self, saved: Vec<Machine>) -> Result<(), String> {
        if let Some(error) = &self.load_error {
            return Err(error.clone());
        }
        machine_store::save(&self.path, &saved)?;
        self.rows.ivars().borrow_mut().saved = saved;
        Ok(())
    }

    pub fn request_remove(&mut self) -> bool {
        if self.pending.is_some()
            || self.editing.is_some()
            || !self.details
            || self.load_error.is_some()
        {
            return false;
        }
        let Some(machine) = self.selected() else {
            return false;
        };
        if self.confirming_removal {
            self.confirming_removal = false;
            let removed_current = self.remove_selected();
            self.update_controls();
            return removed_current;
        }
        self.message(match machine.connection {
            MachineConnection::Vm {
                workspace: Some(_), ..
            } => "Removing this VM will permanently delete its disk and all data on it.",
            _ => "Remove this machine from Launchpad’s saved machines?",
        });
        self.confirming_removal = true;
        self.update_controls();
        self.window.makeFirstResponder(Some(&self.cancel));
        false
    }

    pub fn cancel_remove(&mut self) {
        if self.confirming_removal {
            self.confirming_removal = false;
            self.message("");
            self.update_controls();
            self.window.makeFirstResponder(Some(&self.remove));
        }
    }

    pub fn remove_selected(&mut self) -> bool {
        let row = self.table.selectedRow() as usize;
        let mut saved = self.rows.ivars().borrow().saved.clone();
        if self.editing.is_some()
            || self.pending.is_some()
            || self.load_error.is_some()
            || row >= saved.len()
        {
            return false;
        }
        let removed = saved.remove(row);
        let was_current = self
            .rows
            .ivars()
            .borrow()
            .active
            .as_ref()
            .is_some_and(|host| removed.matches(host));
        if let MachineConnection::Vm { port, .. } = &removed.connection {
            self.verified_access.remove(port);
            self.repair_agent.remove(port);
            if let Some(runtime) = &mut self.runtime {
                runtime.queued.remove(port);
            }
            if let Some(run) = self.vms.remove(port)
                && let Err(error) = run.shutdown()
            {
                self.message(&error);
                return false;
            }
            if let Err(error) = removed.remove_vm_storage(&self.vm_data_directory.join("VMs")) {
                self.message(&error);
                return false;
            }
        }
        let previous_target = match self.clear_target(&removed) {
            Ok(previous) => previous,
            Err(error) => {
                self.message(&format!("Could not clear the selected machine. {error}"));
                return false;
            }
        };
        if let Err(error) = self.store(saved) {
            if let Some(previous) = previous_target
                && let Err(restore) = config::write_atomic(&self.target_path, &previous)
            {
                self.message(&format!(
                    "{error} Could not restore the selected machine. {restore}"
                ));
            } else {
                self.message(&error);
            }
            return false;
        }

        self.details = false;
        self.table.reloadData();
        let count = self.table.numberOfRows() as usize;
        if count > 0 {
            self.select(row.min(count - 1));
        } else {
            self.details = false;
            self.selection_changed();
        }
        self.message(&format!("Removed {}.", removed.name));
        self.window.makeFirstResponder(Some(&self.table));
        was_current
    }

    fn clear_target(&self, removed: &Machine) -> io::Result<Option<Vec<u8>>> {
        let previous = match fs::read(&self.target_path) {
            Ok(previous) => previous,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if let Ok(value) = std::str::from_utf8(&previous)
            && Host::parse(value).is_ok_and(|host| removed.matches(&host))
        {
            // Keep the file so checkout-local configuration stays in use.
            config::write_atomic(&self.target_path, b"")?;
            return Ok(Some(previous));
        }
        Ok(None)
    }

    pub fn begin_add(&mut self, kind: NewMachine) {
        if self.pending.is_some() || self.load_error.is_some() {
            return;
        }
        self.details = true;
        self.confirming_removal = false;
        self.editing = Some(kind);
        match kind {
            NewMachine::Remote => self.set_input("SSH alias or user@host", ""),
            NewMachine::Vm => {
                let data = self.rows.ivars().borrow();
                self.set_input("VM name", &default_vm_name(&data.saved));
                self.guest_user.setStringValue(&text(&mac_guest_username()));
                self.guest_password.setStringValue(&text(""));
                let host = HostSpecs::detect(&self.vm_data_directory.join("VMs"));
                for (slider, (min, auto, max)) in self.specs.iter().zip(host.ranges()) {
                    slider.setMinValue(min.into());
                    slider.setMaxValue(max.into());
                    slider.setDoubleValue(auto.into());
                    slider.setToolTip(Some(&text(&format!("Suggested for this Mac: {auto}"))));
                }
                self.show_spec_values();
            }
        }
        self.message("");
        self.update_controls();
        match kind {
            NewMachine::Vm => self.window.makeFirstResponder(Some(&self.save)),
            NewMachine::Remote => self.window.makeFirstResponder(Some(&self.input)),
        };
    }

    pub fn cancel_add(&mut self) {
        self.details = false;
        self.message("");
        self.selection_changed();
    }

    pub fn show_details(&mut self) {
        if self.pending.is_none() && self.editing.is_none() && self.table.clickedRow() >= 0 {
            self.select(self.table.clickedRow() as usize);
        }
        self.show_selected_details();
    }

    pub fn show_selected_details(&mut self) {
        if self.selected().is_some() && self.pending.is_none() && self.editing.is_none() {
            self.selection_changed();
            self.details = true;
            self.update_controls();
            let primary = if self.open_vm.isHidden() {
                &self.connect
            } else {
                &self.open_vm
            };
            if primary.isEnabled() {
                self.window.makeFirstResponder(Some(primary));
            } else {
                self.window.makeFirstResponder(Some(&self.back_button));
            }
        }
    }

    pub fn show_list(&mut self) {
        if self.pending.is_some() {
            return;
        }
        if self.confirming_removal {
            self.cancel_remove();
            return;
        }
        self.cancel_add();
        if self.table.numberOfRows() == 0 {
            self.window
                .makeFirstResponder(Some(if self.create_vm.isEnabled() {
                    &self.create_vm
                } else {
                    &self.add_remote
                }));
        } else {
            self.window.makeFirstResponder(Some(&self.table));
        }
    }

    fn spec_numbers(&self) -> [u32; 3] {
        self.specs
            .each_ref()
            .map(|slider| slider.doubleValue().round() as u32)
    }

    pub fn show_spec_values(&self) {
        let [cpus, memory, disk] = self.spec_numbers();
        let labels = [
            format!("{cpus} CPUs"),
            format!("{memory} GiB memory"),
            format!("{disk} GiB disk"),
        ];
        for (value, label) in self.spec_values.iter().zip(labels) {
            value.setStringValue(&text(&label));
        }
    }

    pub fn save_new(&mut self) {
        let Some(kind) = self.editing else {
            return;
        };
        self.input.validateEditing();
        let value = self.input.stringValue().to_string();
        let credentials = if kind == NewMachine::Vm {
            self.guest_user.validateEditing();
            self.guest_password.validateEditing();
            let user = self.guest_user.stringValue().to_string();
            let [cpus, memory_gib, disk_gib] = self.spec_numbers().map(Some);
            let specs = VmSpecs {
                cpus,
                memory_gib,
                disk_gib,
            };
            if !valid_guest_username(&user) {
                self.message(
                    "Enter a Linux guest username starting with a lowercase letter or underscore.",
                );
                return;
            }
            let mut password = self.guest_password.stringValue().to_string().into_bytes();
            if password.len() > 256 || password.iter().any(|byte| b"\r\n\0".contains(byte)) {
                password.fill(0);
                self.message("Enter a guest password on one line, up to 256 bytes.");
                return;
            }
            Some((user, password, specs))
        } else {
            None
        };
        let mut saved = self.rows.ivars().borrow().saved.clone();
        let machine = match kind {
            NewMachine::Vm => {
                let specs = credentials.as_ref().map_or_else(VmSpecs::default, |c| c.2);
                machine_store::create_vm(&value, specs, &saved, |port| self.vms.contains_key(&port))
            }
            NewMachine::Remote => match Host::parse(&value) {
                Ok(host @ Host::Ssh(_)) => {
                    if let Some(row) = saved.iter().position(|machine| machine.matches(&host)) {
                        self.select(row);
                        self.message("This SSH machine is already saved.");
                        return;
                    }
                    Ok(Machine::from_host(&host))
                }
                _ => Err("Enter an SSH alias or user@host.".into()),
            },
        };
        match machine.and_then(|mut machine| {
            if let Some((username, ..)) = &credentials
                && let MachineConnection::Vm { user, .. } = &mut machine.connection
            {
                user.clone_from(username);
            }
            saved.push(machine.clone());
            self.store(saved)?;
            Ok(machine)
        }) {
            Ok(machine) => {
                self.table.reloadData();
                self.select((self.table.numberOfRows() - 1) as usize);
                if let Some((_, password, _)) = credentials {
                    self.prepare_new_vm(machine, password);
                } else {
                    self.message("Machine saved. Click Connect when SSH is ready.");
                }
            }
            Err(error) => {
                if let Some((_, mut password, _)) = credentials {
                    password.fill(0);
                }
                self.message(&error);
            }
        }
    }

    fn prepare_new_vm(&mut self, machine: Machine, mut password: Vec<u8>) {
        if !remote::can_install_agent() {
            password.fill(0);
            self.message(
                "Automatic setup needs the bundled bridge agent or an x11-bridge source checkout.",
            );
            return;
        }
        let result = machine
            .vm_storage(&self.vm_data_directory.join("VMs"))
            .and_then(|workspace| {
                let workspace = workspace.ok_or("Automatic setup requires a new VM workspace.")?;
                Ok((workspace, machine.host()?))
            });
        match result {
            Ok((workspace, host)) => {
                let Host::LocalVm { port, user, .. } = &host else {
                    unreachable!("automatic setup is only available for VMs");
                };
                let provision = vm_run::prepare_vm(
                    self.vm_data_directory.clone(),
                    workspace,
                    machine.name,
                    user.clone(),
                    *port,
                    password,
                );
                self.pending = Some((host, Operation::PreparingVm(provision)));
                self.message("Preparing the Omarchy disk and guest account…");
                self.update_controls();
            }
            Err(error) => {
                password.fill(0);
                self.message(&error);
            }
        }
    }

    pub fn open_selected_vm(&mut self) {
        if self.pending.is_some() || self.confirming_removal || !vm_supported() {
            return;
        }
        let Some(machine) = self.selected() else {
            return;
        };
        let MachineConnection::Vm { port, .. } = machine.connection else {
            return;
        };
        if self.vm_state(&machine) != Some(VmState::Stopped) || self.vms.contains_key(&port) {
            return;
        }
        if !self.details {
            self.show_selected_details();
        }
        match machine.vm_storage(&self.vm_data_directory.join("VMs")) {
            Ok(Some(workspace)) if workspace.join("shell/disk.img").is_file() => {}
            Ok(Some(_)) => {
                match self.selected_host() {
                    Ok(_) => {
                        if let Some(machine) = self.selected() {
                            self.prepare_new_vm(machine, Vec::new());
                        }
                    }
                    Err(error) => self.message(&error),
                }
                return;
            }
            Ok(None) => return self.message("Start the external VM, then click Connect."),
            Err(error) => return self.message(&error),
        }

        let preparation = self.runtime.get_or_insert_with(|| RuntimePreparation {
            installer: vm_run::prepare_runtime(self.vm_data_directory.join("Runtime")),
            queued: HashMap::new(),
        });
        preparation.queued.insert(port, machine);
        self.message("Preparing the Omarchy runtime…");
        self.update_controls();
    }

    fn poll_runtime(&mut self) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let helper = match runtime.installer.try_recv() {
            Ok(Ok(helper)) => helper,
            Ok(Err(error)) => {
                if self
                    .selected_vm_port()
                    .is_some_and(|port| runtime.queued.contains_key(&port))
                {
                    self.message(&format!("{error} Click Start VM to retry."));
                    self.update_controls();
                }
                return;
            }
            Err(TryRecvError::Empty) => {
                self.runtime = Some(runtime);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                if self
                    .selected_vm_port()
                    .is_some_and(|port| runtime.queued.contains_key(&port))
                {
                    self.message("Could not prepare the Omarchy runtime. Click Start VM to retry.");
                    self.update_controls();
                }
                return;
            }
        };
        let selected = self.selected_vm_port();
        for (port, machine) in runtime.queued {
            let specs = vm_specs(&machine);
            let result = machine
                .vm_storage(&self.vm_data_directory.join("VMs"))
                .and_then(|workspace| {
                    let workspace = workspace.ok_or("Missing VM workspace.")?;
                    VmRun::start(
                        &helper,
                        &machine.name,
                        &workspace,
                        port,
                        &specs,
                        &config::vm_shared_folder(),
                    )
                });
            match result {
                Ok(run) => {
                    if selected == Some(port) {
                        self.message(run.message());
                    }
                    self.vms.insert(port, run);
                }
                Err(error) if selected == Some(port) => {
                    self.message(&format!("{error} Click Start VM to retry."));
                }
                Err(error) => eprintln!("{error}"),
            }
        }
        self.update_controls();
    }

    fn selected_vm_port(&self) -> Option<u16> {
        match self.selected()?.connection {
            MachineConnection::Vm { port, .. } if self.editing.is_none() => Some(port),
            _ => None,
        }
    }

    fn vm_state(&self, machine: &Machine) -> Option<VmState> {
        let MachineConnection::Vm {
            port, workspace, ..
        } = &machine.connection
        else {
            return None;
        };
        if workspace.is_none() {
            return Some(VmState::External);
        }
        if self.vms.get(port).is_some_and(VmRun::is_ready) {
            return Some(VmState::Running);
        }
        let starting = self.vms.contains_key(port)
            || self
                .runtime
                .as_ref()
                .is_some_and(|runtime| runtime.queued.contains_key(port))
            || matches!(&self.pending, Some((Host::LocalVm { port: pending, .. }, Operation::PreparingVm(_))) if pending == port);
        Some(if starting {
            VmState::Starting
        } else {
            VmState::Stopped
        })
    }

    fn vm_setup_needed(&self, machine: &Machine) -> bool {
        match &machine.connection {
            MachineConnection::Vm {
                unattended,
                port,
                user,
                ..
            } => !unattended && self.verified_access.get(port) != Some(user),
            _ => false,
        }
    }

    fn poll_vms(&mut self) {
        let active = self.selected_vm_port();
        let waiting = match &self.pending {
            Some((Host::LocalVm { port, .. }, Operation::WaitingForDesktop(_))) => Some(*port),
            _ => None,
        };
        let mut message = None;
        let mut setup_failed = false;
        self.vms.retain(|port, run| {
            let (changed, exited) = run.poll();
            if waiting == Some(*port) && exited {
                setup_failed = true;
                message = Some(run.message().to_owned());
            } else if (changed || exited) && active == Some(*port) && waiting != Some(*port) {
                message = Some(run.message().to_owned());
            }
            !exited
        });
        if setup_failed {
            self.pending = None;
            self.update_controls();
        }
        if let Some(message) = message {
            if self.pending.is_none() {
                self.message(&message);
            }
            self.update_controls();
        }
    }

    fn selected_host(&mut self) -> Result<Host, String> {
        let row = self.table.selectedRow() as usize;
        let mut machine = self.selected().ok_or("Select a machine first.")?;
        if let MachineConnection::Vm { user, port, .. } = &mut machine.connection {
            self.input.validateEditing();
            let entered = self.input.stringValue().to_string();
            let host = machine_store::vm_host(&entered, *port)?;
            if let Host::LocalVm { user: entered, .. } = &host
                && user != entered
            {
                user.clone_from(entered);
                let mut saved = self.rows.ivars().borrow().saved.clone();
                saved[row] = machine;
                self.store(saved)?;
                self.reload_rows();
            }
            return Ok(host);
        }
        machine.host()
    }

    pub fn setup_selected_vm(&mut self) {
        if self.pending.is_some() || self.confirming_removal {
            return;
        }
        let result = self.selected_host().and_then(|host| {
            let Host::LocalVm { user, port, .. } = host else {
                return Err("Select a VM first.".into());
            };
            start_vm_setup(&user, port)
        });
        match result {
            Ok(()) => self.message("Finish setup in Terminal, then return and click Connect."),
            Err(error) => self.message(&error),
        }
    }

    pub fn connect_clicked(&mut self) {
        let row = self.table.clickedRow();
        if row >= 0 && self.pending.is_none() && self.editing.is_none() {
            self.select(row as usize);
            self.connect(false);
        }
    }

    pub fn connect(&mut self, install: bool) {
        if self.pending.is_some() || self.confirming_removal {
            return;
        }
        if let Some(state) = self
            .selected()
            .as_ref()
            .and_then(|machine| self.vm_state(machine))
        {
            match state {
                VmState::Stopped => return self.show_selected_details(),
                VmState::Starting => {
                    if !self.details {
                        self.show_selected_details();
                    }
                    return;
                }
                _ => {}
            }
        }
        let install = install
            || self
                .selected_vm_port()
                .is_some_and(|port| self.repair_agent.contains(&port));
        let result = self.selected_host().and_then(|host| {
            let operation = if install {
                Operation::Installing(Instant::now(), remote::install_agent(&host)?)
            } else {
                Operation::Checking(CatalogueCheck::start(&host)?)
            };
            Ok((host, operation))
        });
        match result {
            Ok((host, operation)) => {
                let action = if install {
                    "Installing the bridge agent on"
                } else {
                    "Connecting to"
                };
                self.message(&format!("{action} {}…", host.name()));
                self.pending = Some((host, operation));
                self.update_controls();
            }
            Err(error) => self.message(&error),
        }
    }

    pub fn tick(&mut self) -> Option<Host> {
        if self.table.selectedRow() != self.selection {
            self.selection_changed();
        }
        if !self.progress.isHidden() {
            self.swing_progress();
        }
        self.poll_runtime();
        if !self.vms.is_empty() {
            self.poll_vms();
        }
        let (host, operation) = self.pending.as_ref()?;
        let result = match operation {
            Operation::Checking(check) => check.poll()?,
            Operation::PreparingVm(provision) => {
                if let Some(line) = provision.progress.try_iter().last() {
                    self.message(&line);
                }
                let result = match provision.result.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => {
                        Err("VM preparation stopped unexpectedly.".into())
                    }
                };
                let Host::LocalVm { port, .. } = host else {
                    unreachable!()
                };
                let specs = (self.rows.ivars().borrow().saved.iter())
                    .find(|machine| machine.matches(host))
                    .map(vm_specs)
                    .unwrap_or_default();
                match result.and_then(|(helper, workspace, name)| {
                    VmRun::start(
                        &helper,
                        &name,
                        &workspace,
                        *port,
                        &specs,
                        &config::vm_shared_folder(),
                    )
                }) {
                    Ok(run) => {
                        self.vms.insert(*port, run);
                        let host = host.clone();
                        let desktop = vm_run::wait_for_desktop(host.clone());
                        self.pending = Some((host, Operation::WaitingForDesktop(desktop)));
                        self.message("Waiting for the Omarchy desktop…");
                        return None;
                    }
                    Err(error) => Err(error),
                }
            }
            Operation::WaitingForDesktop(receiver) => {
                let result = match receiver.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => {
                        Err("Could not check the Omarchy desktop.".into())
                    }
                };
                match result.and_then(|()| remote::install_agent(host)) {
                    Ok(task) => {
                        self.message("Installing the bridge agent…");
                        self.pending =
                            Some((host.clone(), Operation::Installing(Instant::now(), task)));
                        return None;
                    }
                    Err(error) => Err(error),
                }
            }
            Operation::Installing(started, task) => {
                let result = task.poll().or_else(|| {
                    (started.elapsed() >= Duration::from_secs(600))
                        .then(|| Err("Timed out installing the bridge agent.".into()))
                })?;
                match result.and_then(|()| CatalogueCheck::start(host)) {
                    Ok(check) => {
                        self.message("Bridge agent installed. Checking desktop apps…");
                        self.pending = Some((host.clone(), Operation::Checking(check)));
                        return None;
                    }
                    Err(error) => Err(error),
                }
            }
        };
        let (host, operation) = self.pending.take().expect("polled pending machine");
        match result.and_then(|count| {
            host.save_to(&self.target_path)
                .map_err(|error| format!("Could not select this machine. {error}"))?;
            Ok(count)
        }) {
            Ok(count) => {
                if let Host::LocalVm { port, user, .. } = &host {
                    self.verified_access.insert(*port, user.clone());
                    self.repair_agent.remove(port);
                }
                self.update_controls();
                self.message(&format!(
                    "Connected to {}. Found {count} desktop apps.",
                    host.name()
                ));
                Some(host)
            }
            Err(mut error) => {
                if let Host::LocalVm { port, .. } = &host {
                    self.verified_access.remove(port);
                    let missing_agent =
                        "Use Set up access in Manage Machines to install the bridge agent.";
                    if self.selected().is_some_and(|machine| {
                        matches!(
                            machine.connection,
                            MachineConnection::Vm {
                                unattended: true,
                                ..
                            }
                        )
                    }) && (matches!(&operation, Operation::Installing(..))
                        || error.contains(missing_agent))
                    {
                        self.repair_agent.insert(*port);
                        error = error.replace(missing_agent, "The VM is missing its bridge agent.");
                    }
                }
                self.update_controls();
                let help = match (&host, operation) {
                    (_, Operation::PreparingVm(_)) => " Click Start VM to retry.",
                    (_, Operation::WaitingForDesktop(_)) => {
                        " Wait for Omarchy to finish starting, then click Connect."
                    }
                    (Host::LocalVm { port, .. }, _) if self.repair_agent.contains(port) => {
                        " Click Retry agent setup to reinstall the bridge agent and connect."
                    }
                    (Host::LocalVm { .. }, _)
                        if self
                            .selected()
                            .as_ref()
                            .is_some_and(|machine| self.vm_setup_needed(machine)) =>
                    {
                        " Check that Omarchy is running. If SSH access is missing, choose Set up access."
                    }
                    (Host::LocalVm { .. }, _) => {
                        " Check that Omarchy is running and its SSH port is reachable, then click Connect to retry."
                    }
                    (Host::Ssh(_), _) => " Check SSH key login and host trust in Terminal.",
                };
                self.message(&format!("{error}{help}"));
                None
            }
        }
    }

    // Each page has its own layout; hidden controls never leave holes in the list.
    fn layout_screen(&self, detail: bool, creating_vm: bool, vm: bool, busy: bool) {
        let editing = self.editing.is_some();
        let empty = !detail && self.table.numberOfRows() == 0;
        let height = if empty {
            300.
        } else if detail && !editing {
            400.
        } else {
            540.
        };
        self.window
            .setContentSize(objc2_foundation::NSSize::new(520., height));
        self.close.setFrame(rect(464., height - 48., 28., 28.));
        self.title.setFrame(rect(28., height - 88., 440., 30.));
        self.title.setFont(Some(&mono(22.)));
        self.title
            .setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        self.back_button.setTitle(&text("‹ Machines"));
        self.back_button
            .setFrame(rect(22., height - 46., 108., 26.));
        self.subtitle.setFrame(rect(28., height - 130., 464., 34.));
        let subtitle = match self.editing {
            Some(NewMachine::Remote) => "Bring an existing Omarchy machine to your Mac.".into(),
            Some(NewMachine::Vm) => "Start Docker Desktop. You can use the suggested settings or change them below.".into(),
            None if detail => self
                .selected()
                .map(|m| format!("{} · {}", m.kind(), m.address()))
                .unwrap_or_default(),
            None if empty && vm_supported() => {
                "Set up Omarchy on this Mac to open Linux apps alongside your Mac apps.".into()
            }
            None if empty => {
                "Local setup requires Apple silicon and macOS 15 or newer. You can connect to an existing Omarchy machine.".into()
            }
            None => "Choose where your apps run.".into(),
        };
        self.subtitle.setStringValue(&text(&subtitle));
        self.scroll.setFrame(rect(28., 164., 464., 232.));
        self.add_remote.setTitle(&text(if empty {
            "Use an existing machine"
        } else {
            "+ Add remote"
        }));
        self.add_remote.setFrame(if empty {
            rect(28., 71., 185., 30.)
        } else {
            rect(28., 116., 216., 38.)
        });
        self.create_vm.setTitle(&text(if empty {
            "Set up Omarchy"
        } else {
            "+ Create VM"
        }));
        self.create_vm.setFrame(if empty {
            rect(28., 110., 185., 34.)
        } else {
            rect(260., 116., 232., 38.)
        });
        self.create_vm.setBordered(empty);
        let tint = (!empty).then(|| color(GREEN));
        self.create_vm.setContentTintColor(tint.as_deref());
        self.create_vm.setAlignment(NSTextAlignment::Center);
        self.scroll.setHidden(detail || empty);
        let (feedback_y, feedback_height) = if self.confirming_removal {
            (198., 64.)
        } else if empty {
            (16., 44.)
        } else if editing {
            (if creating_vm { 40. } else { 150. }, 48.)
        } else if detail {
            (66., 44.)
        } else {
            (68., 32.)
        };
        // The bar sweeps along the top line and the log text sits under it.
        let bar = if busy { 14. } else { 0. };
        self.feedback
            .setFrame(rect(28., feedback_y, 464., feedback_height - bar));
        self.progress_y.set(feedback_y + feedback_height - 8.);
        self.swing_progress();
        self.vm_status.setFrame(rect(28., 194., 464., 68.));
        self.input.setFrame(if editing {
            rect(28., 344., 464., 30.)
        } else {
            rect(
                28.,
                158.,
                if self.setup_vm.isHidden() { 464. } else { 300. },
                30.,
            )
        });
        self.guest_user.setFrame(rect(28., 280., 464., 30.));
        self.guest_password.setFrame(rect(28., 216., 464., 30.));
        for (index, (slider, value)) in self.specs.iter().zip(&self.spec_values).enumerate() {
            let x = 28. + index as f64 * 160.;
            slider.setFrame(rect(x, 156., 144., 24.));
            value.setFrame(rect(x, 134., 144., 18.));
        }
        for field in [&*self.input, &*self.guest_user, &*self.guest_password] {
            field.setDrawsBackground(true);
            field.setBackgroundColor(Some(&color(SELECTION)));
        }
        let labels = [
            if editing {
                if creating_vm {
                    "VM NAME"
                } else {
                    "SSH ADDRESS"
                }
            } else {
                "Guest username"
            },
            "GUEST USERNAME",
            "PASSWORD · OPTIONAL",
            "CPUS · MEMORY · DISK",
        ];
        for (index, label) in self.field_labels.iter().enumerate() {
            let y = if editing {
                380. - index as f64 * 64.
            } else {
                194.
            };
            label.setFrame(rect(28., y, 464., 18.));
            label.setFont(Some(&mono(11.)));
            label.setStringValue(&text(labels[index]));
            label.setHidden(if index == 0 {
                !detail || (!editing && !vm) || self.confirming_removal
            } else {
                !creating_vm
            });
        }
        self.hint.setFrame(if creating_vm {
            rect(28., 92., 270., 46.)
        } else if editing {
            rect(28., 274., 464., 40.)
        } else if vm {
            rect(28., 114., 464., 40.)
        } else {
            rect(28., 206., 464., 48.)
        });
        self.open_vm.setFrame(if detail {
            rect(350., 24., 142., 30.)
        } else {
            rect(260., 24., 232., 38.)
        });
        self.open_vm.setContentTintColor(Some(&color(GREEN)));
        self.setup_vm.setFrame(rect(340., 158., 152., 30.));
        self.install.setFrame(rect(198., 24., 142., 30.));
        self.cancel.setFrame(rect(350., 24., 142., 30.));
        self.details_button.setFrame(rect(28., 24., 216., 38.));
        self.remove.setTitle(&text(if self.confirming_removal {
            "Confirm remove"
        } else {
            "Remove…"
        }));
        self.remove.setFrame(rect(28., 24., 160., 30.));
        let removal_color = if self.confirming_removal {
            NSColor::systemRedColor()
        } else {
            color(MUTED)
        };
        self.remove.setContentTintColor(Some(&removal_color));
        self.connect.setFrame(if detail {
            rect(350., 24., 142., 30.)
        } else {
            rect(260., 24., 232., 38.)
        });
        self.connect.setAlignment(NSTextAlignment::Center);
        self.connect.setContentTintColor(Some(&color(GREEN)));
        self.save
            .setFrame(rect(310., if creating_vm { 96. } else { 206. }, 182., 34.));
    }

    /// Ease the green pill back and forth across the status line.
    fn swing_progress(&self) {
        let phase = self.progress_started.elapsed().as_secs_f64() * std::f64::consts::PI / 0.9;
        let x = 28. + (464. - PILL) * (0.5 - 0.5 * phase.cos());
        self.progress
            .setFrame(rect(x, self.progress_y.get(), PILL, 4.));
    }

    fn update_controls(&self) {
        let idle = self.pending.is_none();
        let selected = self.selected();
        let editing = self.editing.is_some();
        let show_details = self.details || editing;
        let heading = if editing {
            if self.editing == Some(NewMachine::Vm) {
                "Create an Omarchy VM"
            } else {
                "Add a remote machine"
            }
            .to_owned()
        } else if show_details {
            selected.as_ref().map_or_else(
                || "MACHINE DETAILS".to_owned(),
                |machine| machine.name.clone(),
            )
        } else if self.table.numberOfRows() == 0 {
            "Welcome to Omarchy Launchpad".to_owned()
        } else {
            "Your machines".to_owned()
        };
        self.title.setStringValue(&text(&heading));
        self.title.setHidden(false);
        self.back_button.setHidden(!show_details);
        self.back_button.setEnabled(idle);
        self.back_button
            .setKeyEquivalent(&text(if show_details { "\u{1b}" } else { "" }));
        self.scroll.setHidden(show_details);
        self.add_remote.setHidden(show_details);
        self.create_vm.setHidden(show_details);
        self.remove
            .setHidden(!show_details || editing || selected.is_none());
        let creating_vm = self.editing == Some(NewMachine::Vm);
        let vm_state = selected.as_ref().and_then(|machine| self.vm_state(machine));
        let vm = vm_state.is_some();
        let remote = selected.is_some() && !vm;
        let usable = idle && !self.confirming_removal;
        let busy = !self.confirming_removal && (!idle || vm_state == Some(VmState::Starting));
        let vm_setup_needed = selected
            .as_ref()
            .is_some_and(|machine| self.vm_setup_needed(machine));
        let start_primary =
            !editing && matches!(vm_state, Some(VmState::Stopped | VmState::Starting));
        self.details_button
            .setHidden(show_details || selected.is_none());
        self.details_button.setEnabled(idle);
        self.add_remote
            .setEnabled(idle && self.load_error.is_none());
        self.create_vm
            .setEnabled(idle && self.load_error.is_none() && vm_supported());
        self.create_vm.setKeyEquivalent(&text(
            if !show_details && self.table.numberOfRows() == 0 && self.create_vm.isEnabled() {
                "\r"
            } else {
                ""
            },
        ));
        self.input
            .setHidden(!show_details || (!editing && !vm) || self.confirming_removal);
        self.input.setEnabled(usable);
        self.guest_user.setHidden(!show_details || !creating_vm);
        self.guest_password.setHidden(!show_details || !creating_vm);
        for slider in &self.specs {
            slider.setHidden(!show_details || !creating_vm);
            slider.setEnabled(idle);
        }
        for value in &self.spec_values {
            value.setHidden(!show_details || !creating_vm);
        }
        self.table.setEnabled(idle && !editing);
        self.save.setHidden(!show_details || !editing);
        self.save
            .setKeyEquivalent(&text(if editing && idle { "\r" } else { "" }));
        self.cancel.setHidden(!self.confirming_removal);
        self.cancel
            .setKeyEquivalent(&text(if self.confirming_removal { "\r" } else { "" }));
        self.save.setEnabled(idle);
        self.guest_user.setEnabled(idle);
        self.guest_password.setEnabled(idle);
        self.open_vm
            .setHidden(!start_primary || self.confirming_removal);
        let can_start =
            usable && start_primary && vm_state == Some(VmState::Stopped) && vm_supported();
        self.open_vm.setEnabled(can_start);
        self.open_vm
            .setTitle(&text(if vm_state == Some(VmState::Starting) {
                "Starting VM…"
            } else {
                "Start VM"
            }));
        self.open_vm
            .setKeyEquivalent(&text(if can_start { "\r" } else { "" }));
        self.setup_vm.setHidden(
            !show_details
                || editing
                || !vm_setup_needed
                || start_primary
                || self.confirming_removal,
        );
        self.setup_vm.setEnabled(usable && vm_supported());
        self.install.setHidden(
            !show_details
                || editing
                || !remote
                || !remote::can_install_agent()
                || self.confirming_removal,
        );
        self.install.setEnabled(usable);
        let show_connect =
            !editing && selected.is_some() && !start_primary && !self.confirming_removal;
        let retry_agent = self
            .selected_vm_port()
            .is_some_and(|port| self.repair_agent.contains(&port));
        self.connect.setTitle(&text(if retry_agent {
            "Retry agent setup"
        } else {
            "Connect"
        }));
        self.connect.setHidden(!show_connect);
        self.connect.setEnabled(show_connect && usable);
        self.connect
            .setKeyEquivalent(&text(if show_connect && usable { "\r" } else { "" }));
        self.remove
            .setEnabled(idle && !editing && selected.is_some() && self.load_error.is_none());

        self.vm_status
            .setHidden(!show_details || editing || !vm || self.confirming_removal);
        if let Some(state) = vm_state {
            // Externally managed VMs start without Launchpad's share.
            let shared = (state != VmState::External).then(config::vm_shared_folder);
            let state = match state {
                VmState::External => "Managed externally",
                VmState::Stopped => "Stopped",
                VmState::Starting => "Starting",
                VmState::Running => "Running",
            };
            let access = match selected.as_ref().map(|machine| &machine.connection) {
                Some(MachineConnection::Vm { port, user, .. })
                    if self.verified_access.get(port) == Some(user) =>
                {
                    "Verified this session"
                }
                Some(MachineConnection::Vm {
                    unattended: true, ..
                }) => "Automatic setup",
                _ => "Unverified",
            };
            let mut status = format!("VM status: {state}\nAccess: {access}");
            if let Some(shared) = shared {
                status.push_str(&format!("\nShared folder: {}", shared.display()));
            }
            self.vm_status.setStringValue(&text(&status));
        }
        self.progress.setHidden(!busy);

        let hint = match self.editing {
            Some(NewMachine::Remote) => {
                "Enter an SSH alias or user@host. Verify the host key and set up key-based login in Terminal."
            }
            // The password field carries this as a tooltip.
            Some(NewMachine::Vm) => "",
            None if start_primary && !vm_supported() => {
                "Starting a local VM requires Apple silicon and macOS 15 or newer."
            }
            None if vm_state == Some(VmState::External) && vm_setup_needed => {
                "Start the VM in its own app. If SSH access is missing, sign in to Omarchy and choose Set up access."
            }
            None if vm_state == Some(VmState::External) => {
                "Start the VM in its own app before connecting."
            }
            None if vm_state == Some(VmState::Stopped) => "Start this VM before connecting.",
            None if vm_state == Some(VmState::Starting) => "",
            None if vm_setup_needed => {
                "If SSH access is missing, sign in to Omarchy and choose Set up access."
            }
            None if vm => "",
            None if remote && remote::can_install_agent() => {
                "Install the bridge agent if needed, then connect to load this machine's apps."
            }
            None if remote => {
                "Connect to load this machine's apps. The bridge agent must already be installed on the host."
            }
            None => "Add an SSH machine or create an Omarchy VM.",
        };
        let mut hint = hint.to_owned();
        if matches!(selected.as_ref().map(|machine| &machine.connection),
                Some(MachineConnection::Vm { user, .. }) if vm_supported() && user.is_empty())
            && !creating_vm
        {
            let username = mac_guest_username();
            if !username.is_empty() {
                hint.push_str(&format!(" Suggested guest username: {username}."));
            }
            if let Some(layout) = mac_keyboard_layout() {
                hint.push_str(&format!(" Mac layout: {layout}."));
            }
        }
        self.hint
            .setHidden(!show_details || self.confirming_removal);
        self.layout_screen(show_details, creating_vm, vm, busy);
        self.hint.setStringValue(&text(&hint));
        self.hint.setToolTip(Some(&text(&hint)));
        self.save
            .setTitle(&text(if self.editing == Some(NewMachine::Vm) {
                "Create and start VM"
            } else {
                "Save Machine"
            }));
        self.window.recalculateKeyViewLoop();
    }
}

fn vm_specs(machine: &Machine) -> VmSpecs {
    match machine.connection {
        MachineConnection::Vm { specs, .. } => specs,
        MachineConnection::Remote { .. } => VmSpecs::default(),
    }
}

fn default_vm_name(saved: &[Machine]) -> String {
    if saved.iter().all(|machine| machine.name != "Omarchy") {
        return "Omarchy".into();
    }
    (2..)
        .map(|number| format!("Omarchy {number}"))
        .find(|name| saved.iter().all(|machine| &machine.name != name))
        .expect("a finite list cannot use every VM name")
}

fn mac_guest_username() -> String {
    let username = NSUserName().to_string();
    if valid_guest_username(&username) {
        username
    } else {
        "omarchy".into()
    }
}

fn valid_guest_username(username: &str) -> bool {
    username.len() <= 31
        && username != "root"
        && username.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && username
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
}

fn mac_keyboard_layout() -> Option<String> {
    use std::ffi::c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
        fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const NSString;
        static kTISPropertyInputSourceID: *const c_void;
        static kTISPropertyLocalizedName: *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *mut c_void);
    }

    // TIS owns these CFString properties until the copied input source is released.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
            .as_ref()
            .map(ToString::to_string);
        let layout = match id.as_deref() {
            Some("com.apple.keylayout.ABC" | "com.apple.keylayout.US") => {
                Some("English (US)".into())
            }
            Some("com.apple.keylayout.British") => Some("English (UK)".into()),
            _ => TISGetInputSourceProperty(source, kTISPropertyLocalizedName)
                .as_ref()
                .map(ToString::to_string),
        };
        CFRelease(source);
        layout
    }
}

fn vm_supported() -> bool {
    if !cfg!(target_arch = "aarch64") {
        return false;
    }
    objc2_foundation::NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 15
}

fn open(args: &[impl AsRef<OsStr>]) -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if status.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&status.stderr).trim().into())
    }
}

fn shell_word(value: &Path) -> String {
    format!("'{}'", value.to_string_lossy().replace('\'', "'\\''"))
}

fn start_vm_setup(user: &str, port: u16) -> Result<(), String> {
    use std::{
        fs,
        io::Write,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    };

    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    let script = remote::resource("local-vm")
        .or_else(|| {
            app.ancestors()
                .map(|p| p.join("scripts/local-vm"))
                .find(|p| p.is_file())
        })
        .ok_or("Could not find the VM setup script.")?;

    // Terminal opens an executable command file with its own TTY for SSH and sudo.
    let dir = std::env::temp_dir().join(format!(
        "omarchy-launchpad-{}",
        remote::token().map_err(|e| e.to_string())?
    ));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    let command = dir.join("Set up Omarchy.command");
    let result = (|| -> Result<(), String> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&command)
            .map_err(|e| e.to_string())?;
        writeln!(file, "#!/bin/bash\nrm -f -- \"$0\"\nrmdir -- \"$(dirname -- \"$0\")\"\n/bin/bash {} provision {} {port} {}\nresult=$?\nif [ \"$result\" -ne 0 ]; then read -r -p 'Setup failed. Press Return to close. '; fi\nexit \"$result\"",
            shell_word(&script), shell_word(Path::new(user)), shell_word(&app))
            .map_err(|e| e.to_string())?;
        drop(file);
        open(&[
            "-a",
            "Terminal",
            command.to_str().ok_or("Invalid Terminal command path.")?,
        ])
    })();
    if result.is_err() {
        let _ = fs::remove_file(&command);
        let _ = fs::remove_dir(&dir);
    }
    result
}
