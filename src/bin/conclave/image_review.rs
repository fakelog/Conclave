//! Exact local single-image preview and painted send witnesses. A chosen
//! path is not a broad folder grant, and a preview does not authorize a send.
use super::*;
use gpui_kit::component::WindowExt as _;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "clipboard_image_tests.rs"]
mod clipboard_tests;

#[derive(Clone, PartialEq, Eq)]
enum ImageSource {
    /// One sanitized local paste, never a filesystem capability.
    Clipboard,
    Picked(Box<PickedDotFiles>),
    Manual {
        root: SharedString,
        file: SharedString,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ImageSourcePin {
    source: ImageSource,
    revision: Id,
}
impl ImageSourcePin {
    pub(super) fn is_clipboard(&self) -> bool {
        matches!(self.source, ImageSource::Clipboard)
    }
    pub(super) fn open(&self) -> conclave::Result<conclave::attachment::PreparedImage> {
        match &self.source {
            ImageSource::Clipboard => Err(Error::Conflict), // immutable reviewed bytes only
            ImageSource::Picked(picked) => {
                let [path] = picked.paths.as_slice() else {
                    return Err(Error::Conflict);
                };
                conclave::attachment::PreparedImage::open_picker_selection(path, path, true)
            }
            ImageSource::Manual { root, file } => {
                let scope =
                    conclave::workspace::Scope::new(&[std::path::PathBuf::from(root.to_string())])?;
                conclave::attachment::PreparedImage::open(
                    &scope,
                    std::path::Path::new(file.as_ref()),
                    true,
                )
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ImagePreparePin {
    pub(super) account: Account,
    pub(super) source: ImageSourcePin,
    credential: Option<Id>,
    lifecycle: Option<Id>,
    navigation: Id,
    settings: Id,
}

#[derive(Clone)]
pub(super) struct ImageSendPin {
    pub(super) route: ImagePreparePin,
    pub(super) image: Arc<conclave::attachment::PreparedImage>,
    pub(super) caption: SharedString,
    caption_revision: Id,
    pub(super) approval: conclave::DotImageApproval,
}
impl ImageSendPin {
    pub(super) fn matches(&self, other: &Self) -> bool {
        self.route == other.route
            && Arc::ptr_eq(&self.image, &other.image)
            && self.caption == other.caption
            && self.caption_revision == other.caption_revision
            && self.approval == other.approval
    }
}

/// Exact local composer opening, including a collapsed caret and draft
/// revision. Never contains raw clipboard data or a credential secret.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ClipboardImagePin {
    chooser: super::composer_attachments::ChooserActionPin,
    caption: SharedString,
    caption_revision: Id,
    source_revision: Id,
    caret: usize,
}

impl View {
    pub(super) fn image_discard_current(
        &self,
        revision: Id,
        expected: Option<&Arc<conclave::attachment::PreparedImage>>,
    ) -> bool {
        self.dot_image_source_revision == revision
            && match (expected, self.dot_image.as_ref()) {
                (None, None) => true,
                (Some(expected), Some(current)) => Arc::ptr_eq(expected, &current.image),
                _ => false,
            }
    }

    pub(super) fn clipboard_image_present(&self) -> bool {
        self.dot_image
            .as_ref()
            .is_some_and(|draft| draft.source.is_clipboard())
    }

    pub(super) fn clipboard_image_pin(&self, id: Id, cx: &App) -> Option<ClipboardImagePin> {
        if self.selection != Selection::Account(id)
            || self.dot_pane == DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.attachment_draft_pending(cx)
            || self.dot_picker_request.is_some()
            || self.native.has_draft(cx)
            || self.prompt_fill.is_some()
            || self.restored_draft_stale()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.rename_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.reply_files_local_active()
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || !account
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        let input = self.composer.read(cx);
        let selections = input.selections();
        let [(selection, false)] = selections.as_slice() else {
            return None;
        };
        if input.is_composing() || !selection.is_empty() {
            return None;
        }
        Some(ClipboardImagePin {
            chooser: self.attachment_chooser_action_pin(id, cx)?,
            caption: input.value(),
            caption_revision: self.dot_starter_draft_revision,
            source_revision: self.dot_image_source_revision,
            caret: selection.start,
        })
    }

    /// GPUI Kit's Textarea hook consumes only typed image-only paste. The
    /// stock engine owns all text/mixed paste and undo semantics. No path
    /// interpretation, no clipboard mutation, and no read outside Paste.
    pub(super) fn paste_clipboard_image(
        &mut self,
        id: Id,
        expected: &ClipboardImagePin,
        clipboard: &ClipboardItem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !Self::image_review_window_clear(w, cx)
            || !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || self.clipboard_image_pin(id, cx).as_ref() != Some(expected)
        {
            return false;
        }
        let [ClipboardEntry::Image(image)] = clipboard.entries.as_slice() else {
            if !clipboard.entries.is_empty()
                && clipboard
                    .entries
                    .iter()
                    .all(|entry| matches!(entry, ClipboardEntry::Image(_)))
            {
                self.status = "Paste one PNG/JPEG image at a time. Nothing prepared.".into();
                cx.notify();
                return true;
            }
            return false;
        };
        let format = match image.format {
            ImageFormat::Png => ::image::ImageFormat::Png,
            ImageFormat::Jpeg => ::image::ImageFormat::Jpeg,
            _ => {
                self.status =
                    "Only PNG/JPEG clipboard images are supported. Nothing prepared.".into();
                cx.notify();
                return true;
            }
        };
        if image.bytes.is_empty() || image.bytes.len() as u64 > conclave::attachment::MAX_INPUT {
            self.status =
                "Image is empty or exceeds the 8 MiB local input limit. Nothing prepared.".into();
            cx.notify();
            return true;
        }
        let Ok(worker) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return true;
        };
        let std::collections::btree_map::Entry::Vacant(entry) = self.busy.entry(id) else {
            return true;
        };
        let flag = worker.cancellation();
        entry.insert(flag.clone());
        // The toolkit owns its clipboard result. Clone only the bounded
        // selected image, zero its temporary original bytes after decoding.
        let bytes = zeroize::Zeroizing::new(image.bytes.clone());
        self.status = "Preparing pasted image locally; no upload…".into();
        cx.notify();
        let expected = expected.clone();
        let task = cx.background_executor().spawn(async move {
            if flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if ::image::guess_format(&bytes).ok() != Some(format) {
                return Err(Error::Invalid("clipboard image format"));
            }
            conclave::attachment::PreparedImage::decode(&bytes)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_clipboard_image(expected, worker, result, w, cx);
            });
        })
        .detach();
        true
    }

    fn finish_clipboard_image(
        &mut self,
        expected: ClipboardImagePin,
        worker: conclave::active_route::WorkerRoutePin,
        result: conclave::Result<conclave::attachment::PreparedImage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = worker.account().id;
        let Some(current) = worker.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return; // replacement worker retains its own lease
        };
        if current.is_err()
            || !Self::image_review_window_clear(w, cx)
            || !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || self.clipboard_image_pin(id, cx).as_ref() != Some(&expected)
        {
            if self.selection == Selection::Account(id)
                && self.status == "Preparing pasted image locally; no upload…"
            {
                self.status =
                    "Pasted image discarded because the draft or route changed. Nothing uploaded."
                        .into();
            }
            cx.notify();
            return;
        }
        self.status = match result {
            Ok(image) => {
                let preview = Arc::new(Image::from_bytes(ImageFormat::Png, image.png().to_vec()));
                self.dot_image_source_revision = Id::new_v4();
                self.dot_image = Some(DotImageDraft {
                    target: worker.account().clone(),
                    source: ImageSourcePin {
                        source: ImageSource::Clipboard,
                        revision: self.dot_image_source_revision,
                    },
                    image: Arc::new(image),
                    preview,
                });
                "Pasted image ready for review. No upload has occurred.".into()
            }
            Err(e) => format!("Pasted image rejected: {e}. Nothing uploaded."),
        };
        cx.notify();
    }

    pub(super) fn image_source_pin(&self, account: &Account, cx: &App) -> Option<ImageSourcePin> {
        if let Some(draft) = self
            .dot_image
            .as_ref()
            .filter(|draft| draft.source.is_clipboard())
        {
            // A previously pasted image must never fall back to manual path
            // input or a different chooser grant.
            return (draft.target == *account
                && self.picked_dot_files.is_none()
                && self.dot_picker_request.is_none()
                && draft.source.revision == self.dot_image_source_revision)
                .then(|| draft.source.clone());
        }
        let source = match self.picked_image() {
            Some(picked) if picked.target == *account && picked.paths.len() == 1 => {
                ImageSource::Picked(Box::new(picked.clone()))
            }
            Some(_) => return None, // invalidated grants never become manual inputs
            None => ImageSource::Manual {
                root: self.workspace_root.read(cx).value(),
                file: self.workspace_file.read(cx).value(),
            },
        };
        Some(ImageSourcePin {
            source,
            revision: self.dot_image_source_revision,
        })
    }

    pub(super) fn image_prepare_pin(&self, id: Id, cx: &App) -> Option<ImagePreparePin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.dot_pane != DotPane::Media
            || !self.inspector
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed
                == Some((self.selection, self.dot_pane, self.workbench_page))
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.vault_busy
            || self.reply_intent_pending()
            || self.reply_files_local_active()
            || self.prompt_fill.is_some()
            || self.native.has_draft(cx)
            || self.restored_draft_stale()
            || self.nonimage_generic_files_pending(cx)
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return None;
        }
        Some(ImagePreparePin {
            account: account.clone(),
            source: self.image_source_pin(account, cx)?,
            credential: self.credentials.generation(id),
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }

    pub(super) fn image_send_pin(&self, id: Id, cx: &App) -> Option<ImageSendPin> {
        let route = self.image_prepare_pin(id, cx)?;
        let draft = self.dot_image.as_ref()?;
        if draft.target != route.account || draft.source != route.source {
            return None;
        }
        let caption = self.composer.read(cx).value();
        let approval =
            conclave::DotImageApproval::new(&route.account, &caption, draft.image.receipt())
                .ok()?;
        Some(ImageSendPin {
            route,
            image: draft.image.clone(),
            caption,
            caption_revision: self.dot_starter_draft_revision,
            approval,
        })
    }

    /// Complete the original image worker. A current reported challenge
    /// atomically retires its exact Sending claim to Unknown and pauses future
    /// schedules. A failed exact save cannot fall through to a legacy save.
    pub(super) fn finish_dot_image_worker(
        &mut self,
        pin: &conclave::active_route::WorkerRoutePin,
        expected: &Message,
        result: conclave::Result<SendOutcome>,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return;
        }
        let exact = expected.delivery == Delivery::Sending
            && expected.role == Role::User
            && expected.remote_id.is_none()
            && expected.image.as_ref().is_some_and(|receipt| {
                expected
                    .dot_image_approval
                    .as_ref()
                    .is_some_and(|approval| {
                        approval
                            .matches(pin.account(), &expected.text, receipt)
                            .unwrap_or(false)
                    })
            })
            && self
                .data
                .conversations
                .get(&id)
                .is_some_and(|conversation| {
                    conversation.account == id
                        && conversation
                            .messages
                            .iter()
                            .filter(|row| row.id == expected.id)
                            .eq(std::iter::once(expected))
                });
        let challenged = exact
            && result.as_ref().err().is_some_and(|error| {
                self.dot_challenge_holds.observe_worker(
                    &self.data,
                    &self.credentials,
                    pin,
                    lease.as_ref(),
                    error,
                )
            });
        if challenged {
            self.stop_challenged_observations(id, lease.as_ref());
            self.schedule_row_action_generation = Id::new_v4();
            self.invalidate_paused_schedule_run_review();
            match self.store.finish_dot_image_challenge(
                &mut self.data,
                &self.credentials,
                pin,
                lease.as_ref(),
                expected,
                &result,
            ) {
                Ok(_) => {
                    self.dot_challenge_holds.schedule_pause_committed(id);
                    // The same callback owns the lease throughout this
                    // synchronous durable transaction.
                    let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
                    self.status = "Dot challenge reported. Image delivery unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into();
                }
                Err(_) => {
                    // Retain the original Sending claim and lease. Never
                    // overwrite the actual prior with a legacy receipt save.
                    self.status = "Dot challenge reported. Image delivery unconfirmed; schedule pause not saved. Automatically scheduled work is blocked this session. Pause all affected enabled schedules before closing or restarting. No retry.".into();
                }
            }
            cx.notify();
            return;
        }
        let Some(current) = pin.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        let result =
            self.store
                .finish_dot_image_message(&mut self.data, id, expected, current.and(result));
        let unknown = self
            .data
            .messages(id)
            .iter()
            .any(|m| m.id == expected.id && m.delivery == Delivery::Unknown);
        self.status = match result {
            Ok(SendOutcome::Accepted { remote_id: Some(_) }) => {
                "Dot accepted image message. Refresh history for replies.".into()
            }
            Ok(_) => "Image delivery unconfirmed. No retry.".into(),
            Err(e) if unknown => format!(
                "Image delivery unconfirmed: {e}. No retry; a registered orphan may remain."
            ),
            Err(e) => {
                format!("Final image receipt could not be saved: {e}. Do not resend automatically.")
            }
        };
        cx.notify();
    }

    pub(super) fn image_review_window_clear(w: &mut Window, cx: &mut App) -> bool {
        !w.has_active_dialog(cx) && !w.has_active_sheet(cx) && !w.has_active_prompt()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "send_challenge_tests.rs"]
mod challenge_tests;
