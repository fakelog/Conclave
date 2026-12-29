//! Exact local single-image preview and painted send witnesses. A chosen
//! path is not a broad folder grant, and a preview does not authorize a send.
use super::*;
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
enum ImageSource {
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
    pub(super) fn open(&self) -> conclave::Result<conclave::attachment::PreparedImage> {
        match &self.source {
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

impl View {
    pub(super) fn image_source_pin(&self, account: &Account, cx: &App) -> Option<ImageSourcePin> {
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

    pub(super) fn image_review_window_clear(w: &mut Window, cx: &mut App) -> bool {
        !w.has_active_dialog(cx) && !w.has_active_sheet(cx) && !w.has_active_prompt()
    }
}
