//! Exact admitted Dot group worker completion; typed challenge never falls
//! through to the ordinary receipt path or starts another observation.
use super::*;
use conclave::{active_route::WorkerRoutePin, room_dot_dispatch::DotRoomCompletion};

impl View {
    pub(super) fn finish_dot_room_worker(
        &mut self,
        room: Id,
        member: Id,
        pin: &WorkerRoutePin,
        view_scope: (Id, Id),
        completion: DotRoomCompletion,
        cx: &mut Context<Self>,
    ) {
        let room_lease = self.busy.get(&room).cloned();
        let member_lease = self.busy.get(&member).cloned();
        let owns_room = pin.owns_lease(room_lease.as_ref());
        let owns_member = pin.owns_lease(member_lease.as_ref());
        let current = owns_room
            && owns_member
            && pin
                .require_current_callback(&self.data, &self.credentials, member_lease.as_ref())
                .is_ok();
        if completion.is_dot_challenge() {
            let visible = current
                && view_scope
                    == (
                        self.profile_switch_route_generation,
                        self.app_settings_scope_generation,
                    )
                && self.selection == Selection::Room(room)
                && self.workbench_page == WorkbenchPage::Chat
                && !self.group_management
                && !self.app_settings_open
                && !self.adding
                && !self.room_creating
                && !self.vault_busy
                && self.workbench_tool.is_none()
                && self.command_palette.is_none()
                && self.saved_document.is_none();
            let challenged = current
                && pin.account().id == member
                && completion.reported_challenge(pin.account(), room)
                && completion.current_dot_challenge_account(
                    &self.data,
                    &self.credentials,
                    pin,
                    room_lease.as_ref(),
                    member_lease.as_ref(),
                ) == Some(member)
                && self.dot_challenge_holds.observe_worker(
                    &self.data,
                    &self.credentials,
                    pin,
                    member_lease.as_ref(),
                    &Error::DotChallenge,
                );
            if challenged {
                self.stop_challenged_observations(member, member_lease.as_ref());
                self.schedule_row_action_generation = Id::new_v4();
                self.invalidate_paused_schedule_run_review();
                match self.store.finish_dot_room_challenge(
                    &mut self.data,
                    &self.credentials,
                    pin,
                    room_lease.as_ref(),
                    member_lease.as_ref(),
                    &completion,
                ) {
                    Ok(_) => {
                        self.dot_challenge_holds.schedule_pause_committed(member);
                        // Both original exact leases remained registered for
                        // the whole synchronous durable transaction.
                        self.busy.remove(&room);
                        self.busy.remove(&member);
                        if visible {
                            self.status = "Dot member challenge reported. Group delivery unconfirmed; this member's automatic observation and schedules paused. Other reviewed targets remain queued. Complete verification on the official ChatGPT site if requested. No retry.".into();
                        }
                    }
                    Err(_) => {
                        // Keep the original Sending row, active turn, and
                        // both leases. No ordinary receipt save or retry.
                        if visible {
                            self.status = "Dot member challenge reported. Group delivery unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into();
                        }
                    }
                }
                cx.notify();
                return;
            }
            // Old or contradictory typed evidence cannot overwrite even
            // the originating Pending/Sending journal through a legacy save.
            // Retire only still-owned old entries; never replacement leases.
            if owns_room {
                self.busy.remove(&room);
            }
            if owns_member {
                self.busy.remove(&member);
            }
            if visible {
                self.status = "Dot member challenge did not match the original current group claim. Existing journal evidence kept; no retry.".into();
            }
            cx.notify();
            return;
        }
        // Preserve existing ordinary completion/ACK handling, including a
        // correlated acknowledgement after explicit Stop. No new policy.
        if owns_room {
            self.busy.remove(&room);
        }
        if owns_member {
            self.busy.remove(&member);
        }
        let result = self
            .store
            .finish_dot_room_dispatch(&mut self.data, completion);
        if !owns_room || !owns_member {
            cx.notify();
            return;
        }
        self.status = match result {
            Ok(_) => "Dot accepted group message; observing actual incoming responses. ACK is not a reply.".into(),
            Err(e) => format!("Dot group delivery uncertain: {e}. No retry."),
        };
        if current
            && self.selection == Selection::Room(room)
            && let Some((watched, _, offset, generation)) = self.group_watch
            && watched == room
        {
            self.set_group_watch(Some((room, 0, offset, generation)));
            self.group_watch_tick(cx);
        }
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "group_dispatch_challenge_tests.rs"]
mod tests;
