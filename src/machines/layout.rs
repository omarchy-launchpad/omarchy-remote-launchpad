//! Lays out each Manage Machines page and keeps controls in step with state.
use super::{
    Machines, NewMachine, PILL, mac_guest_username, text,
    vm::{VmState, vm_supported},
    vm_form::mac_keyboard_layout,
};
use crate::{
    config,
    launcher::{GREEN, MUTED, SELECTION, color, mono, rect},
    machine_store::MachineConnection,
    remote,
};
use objc2_app_kit::*;

impl Machines {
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
    pub(super) fn swing_progress(&self) {
        let phase = self.progress_started.elapsed().as_secs_f64() * std::f64::consts::PI / 0.9;
        let x = 28. + (464. - PILL) * (0.5 - 0.5 * phase.cos());
        self.progress
            .setFrame(rect(x, self.progress_y.get(), PILL, 4.));
    }

    pub(super) fn update_controls(&self) {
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
