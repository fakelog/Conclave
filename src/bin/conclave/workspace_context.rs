//! Explicit exact painted local workspace read (BotArk WorkspaceTools
//! runReadOrList, Composer append). Never reads a replacement path or drafts
//! into another conversation. No transport or hidden group context.
use super::*;
use conclave::{active_route::RouteUse, workspace::LineRange};
use gpui_kit::component::{
    WindowExt as _,
    dialog::DialogId,
    tab::{Tab, TabBar},
};
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq)]
enum Owner {
    Direct {
        account: Box<Account>,
        generation: Option<Id>,
        dialog: DialogId,
    },
    Group {
        room: Id,
        name: String,
        mode: RoomMode,
        caps: conclave::RelayCaps,
        roster: Box<GroupRecipients>,
        generations: Vec<(Id, Option<Id>)>,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ContextMode {
    File,
    Directory,
}
#[derive(PartialEq, Eq)]
struct ReadPin {
    owner: Owner,
    navigation: Id,
    settings: Id,
    opening: Id,
    root: PathBuf,
    file: PathBuf,
    caption: String,
    mode: ContextMode,
    range_input: String,
    range: Option<LineRange>,
}
impl View {
    fn context_read_pin(&self, cx: &App) -> Option<ReadPin> {
        if self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.rename_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.account_facts_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_review.is_some()
            || self.remote_preview_review.is_some()
            || self.signed_files_dialog.is_some()
            || self.verified_memory_review.is_some()
            || self.group_forward.is_some()
            || self.group_final_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.group_text_reference_active()
            || self.prompt_fill.is_some()
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.native.has_draft(cx)
            || self.restored_draft_stale()
            || self.dot_picker_request.is_some()
            || self.composer.read(cx).is_composing()
        {
            return None;
        }
        let owner = match self.selection {
            Selection::Account(id) => {
                let (dialog, selection, page) = self.workbench_tool?;
                if page != WorkbenchPage::Context
                    || selection != self.selection
                    || !self.workbench_tool_route_ok(page, selection)
                {
                    return None;
                }
                let account = self
                    .data
                    .active_account(id, RouteUse::Direct)
                    .ok()?
                    .account()
                    .clone();
                Owner::Direct {
                    account: Box::new(account),
                    generation: self.credentials.generation(id),
                    dialog,
                }
            }
            Selection::Room(room) => {
                if self.workbench_tool.is_some()
                    || !self.details_visible()
                    || self.workbench_page != WorkbenchPage::Context
                    || self.workbench_section_closed
                        == Some((self.selection, self.dot_pane, WorkbenchPage::Context))
                {
                    return None;
                }
                let r = self.data.rooms.iter().find(|r| r.id == room)?;
                let roster =
                    GroupRecipients::presented(&self.data, room, self.group_recipients.as_ref())
                        .ok()?;
                let generations = roster
                    .order
                    .iter()
                    .map(|id| (*id, self.credentials.generation(*id)))
                    .collect();
                Owner::Group {
                    room,
                    name: r.name.clone(),
                    mode: r.mode,
                    caps: r.caps,
                    roster: Box::new(roster),
                    generations,
                }
            }
            _ => return None,
        };
        // Pure field inspection only. Canonicalization, file handles and I/O
        // are forbidden until the exact painted action passes at click time.
        let root = PathBuf::from(self.workspace_root.read(cx).value().to_string());
        let mode = self.workspace_context_mode;
        let path_input = match mode {
            ContextMode::File => &self.workspace_file,
            ContextMode::Directory => &self.workspace_directory,
        };
        let file = PathBuf::from(path_input.read(cx).value().to_string());
        let caption = self.composer.read(cx).value().to_string();
        if !root.is_absolute() || !file.is_absolute() || caption.len() > conclave::MAX_TEXT {
            return None;
        }
        let range_input = match mode {
            ContextMode::File => self.workspace_line_range.read(cx).value().to_string(),
            ContextMode::Directory => String::new(),
        };
        let range = LineRange::parse(&range_input).ok()?;
        Some(ReadPin {
            owner,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            opening: self.workspace_context_generation,
            root,
            file,
            caption,
            mode,
            range_input,
            range,
        })
    }
    pub(super) fn context_mode_tabs(&self, cx: &mut Context<Self>) -> TabBar {
        let scope = (
            self.selection,
            self.profile_switch_route_generation,
            self.app_settings_scope_generation,
            self.workspace_context_generation,
            self.workbench_tool,
            self.workspace_context_mode,
        );
        TabBar::new("workspace-context-tabs")
            .segmented()
            .small()
            .w_full()
            .selected_index(usize::from(
                self.workspace_context_mode == ContextMode::Directory,
            ))
            .children(
                [
                    ("context-file-tab", "File"),
                    ("context-directory-tab", "Folder"),
                ]
                .into_iter()
                .map(|(id, label)| {
                    Tab::new()
                        .aria_label(label)
                        .flex_1()
                        .child(div().id(id).child(label).test_support())
                }),
            )
            .on_click(cx.listener(move |v, index: &usize, w, cx| {
                if scope
                    != (
                        v.selection,
                        v.profile_switch_route_generation,
                        v.app_settings_scope_generation,
                        v.workspace_context_generation,
                        v.workbench_tool,
                        v.workspace_context_mode,
                    )
                    || v.app_settings_open
                    || v.group_management
                    || w.has_active_sheet(cx)
                    || match v.selection {
                        Selection::Account(_) => {
                            v.workbench_tool.is_none() || !w.has_active_dialog(cx)
                        }
                        Selection::Room(_) => {
                            w.has_active_dialog(cx)
                                || !v.details_visible()
                                || v.workbench_page != WorkbenchPage::Context
                                || v.workbench_section_closed
                                    == Some((v.selection, v.dot_pane, WorkbenchPage::Context))
                        }
                        _ => true,
                    }
                {
                    return;
                }
                let mode = match index {
                    0 => ContextMode::File,
                    1 => ContextMode::Directory,
                    _ => return,
                };
                if v.workspace_context_mode != mode {
                    v.workspace_context_mode = mode;
                    v.workspace_context_generation = Id::new_v4();
                    cx.notify();
                }
            }))
    }

    pub(super) fn context_mode_fields(&self, cx: &App) -> impl IntoElement {
        let fields = v_flex().gap_1();
        match self.workspace_context_mode {
            ContextMode::File => fields
                .child(Input::new(&self.workspace_file).aria_label("Absolute UTF-8 text file"))
                .child(div().text_xs().child("Line range (optional)"))
                .child(Input::new(&self.workspace_line_range)
                    .accessibility_id("conclave.workspace.context.line-range")
                    .aria_label("Line range, one-based inclusive"))
                .child(self.context_line_range_feedback(cx)),
            ContextMode::Directory => fields
                .child(Input::new(&self.workspace_directory)
                    .accessibility_id("conclave.workspace.context.directory")
                    .aria_label("Absolute directory"))
                .child(div().text_xs().text_color(cx.theme().muted_foreground)
                    .child("One level, up to 200 entries. No file contents or symlink targets read.")),
        }
    }

    fn context_line_range_feedback(&self, cx: &App) -> impl IntoElement {
        let input = self.workspace_line_range.read(cx).value();
        let invalid = LineRange::parse(input.as_ref()).is_err();
        div().when(invalid, |d| {
            d.text_xs()
                .text_color(cx.theme().danger)
                .child("Enter a valid line range, e.g. 1-80.")
        })
    }
    pub(super) fn context_read_button(&self, cx: &mut Context<Self>) -> Button {
        let pin = self.context_read_pin(cx);
        let (id, label, tooltip) = match self.workspace_context_mode {
            ContextMode::File => (
                "read-context",
                "Read into composer (no send)",
                "Read an exact line range, or the whole bounded UTF-8 file if blank; review the resulting draft before sending",
            ),
            ContextMode::Directory => (
                "list-context",
                "Insert folder listing (no send)",
                "List only immediate entries of the exact selected folder; review the resulting draft before sending",
            ),
        };
        Button::new(id)
            .label(label)
            .tooltip(tooltip)
            .disabled(pin.is_none())
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.read_context(pin, w, cx)
                }
            }))
    }
    fn read_context(&mut self, pin: &ReadPin, w: &mut Window, cx: &mut Context<Self>) {
        self.read_context_with(pin, w, cx, |root, file| {
            let scope = conclave::workspace::Scope::new(&[root.to_owned()])?;
            match pin.mode {
                ContextMode::File => scope.read_approved(file, true),
                ContextMode::Directory => scope.list_directory_approved(file, true),
            }
        });
    }
    /// Reader is invoked only after all local scope checks. The synthetic
    /// stale-callback fixture supplies a panic reader to prove no I/O occurs.
    fn read_context_with(
        &mut self,
        pin: &ReadPin,
        w: &mut Window,
        cx: &mut Context<Self>,
        read: impl FnOnce(&Path, &Path) -> conclave::Result<String>,
    ) {
        let result = (|| -> conclave::Result<String> {
            if self.context_read_pin(cx).as_ref() != Some(pin) || w.has_active_sheet(cx) {
                return Err(Error::Conflict);
            }
            match &pin.owner {
                Owner::Direct { .. } if !w.has_active_dialog(cx) => {
                    return Err(Error::Conflict);
                }
                Owner::Group { .. } if w.has_active_dialog(cx) => return Err(Error::Conflict),
                _ => {}
            }
            let text = read(&pin.root, &pin.file)?;
            let text = match pin.range {
                Some(range) => range.excerpt(&text)?,
                None => text,
            };
            let name = pin
                .file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("attachment");
            let name = match pin.range {
                Some(range) => format!("{name}:{}", range.label()),
                None => name.to_owned(),
            };
            let block = match pin.mode {
                ContextMode::File => format!("\n\n[Local file: {name}]\n{text}\n[End local file]"),
                ContextMode::Directory => {
                    format!("\n\n[Local directory: {name}]\n{text}\n[End local directory]")
                }
            };
            // Group routing parses the caption. Do not turn standalone
            // mentions in a local file/name into new recipient authority.
            // The separate reviewed text-reference flow retains such text
            // without interpreting it as the user's @recipient caption.
            if matches!(&pin.owner, Owner::Group { .. })
                && group_text_has_explicit_recipient(&block)
            {
                return Err(Error::Invalid(match pin.mode {
                    ContextMode::File => {
                        "use reviewed group text references for files containing @mentions"
                    }
                    ContextMode::Directory => {
                        "folder listing contains @mentions; review a separate group text reference instead"
                    }
                }));
            }
            let len = pin
                .caption
                .len()
                .checked_add(block.len())
                .ok_or(Error::Limit)?;
            if len > conclave::MAX_TEXT {
                return Err(Error::Limit);
            }
            Ok(format!("{}{block}", pin.caption))
        })();
        self.status = match result {
            Ok(content) => {
                self.composer
                    .update(cx, |i, cx| i.set_value(content, w, cx));
                match pin.mode {
                    ContextMode::File => {
                        "File text loaded into composer. Review before sending.".into()
                    }
                    ContextMode::Directory => {
                        "Folder listing loaded into composer. Review before sending.".into()
                    }
                }
            }
            Err(e) => format!("Workspace context unchanged: {e}"),
        };
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    #[::core::prelude::v1::test]
    fn native_workspace_context_exact_painted_read_no_stale_io() {
        std::thread::Builder::new()
            .name("workspace-context-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("approved");
        std::fs::create_dir(&root).unwrap();
        let file = root.join("reviewed.txt");
        let other = root.join("other.txt");
        let mention = root.join("mention.txt");
        let folder = root.join("folder");
        let mention_folder = root.join("mention-folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(folder.join("child")).unwrap();
        std::fs::write(folder.join("child/deep"), "never read").unwrap();
        std::fs::write(folder.join("leaf.txt"), "never read").unwrap();
        std::fs::create_dir(&mention_folder).unwrap();
        std::fs::write(mention_folder.join("name @Group_Beta suffix"), "never read").unwrap();
        std::fs::write(&file, "Exact local context").unwrap();
        std::fs::write(
            &other,
            "Excluded line\nSelected βeta\nSelected third\nExcluded end",
        )
        .unwrap();
        std::fs::write(&mention, "@Group_Beta must not override caption routing").unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for (index, name) in ["Direct A", "Direct B", "Group Alpha", "Group Beta"]
            .into_iter()
            .enumerate()
        {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{index}"));
            a.remote_room = Some(format!("fixture-room-{index}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [a, b, alpha, beta]: [Id; 4] = ids.try_into().unwrap();
        let group = data
            .create_owned_room("Context fixture", vec![alpha, beta], RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let set_fields =
            |v: &mut View, w: &mut Window, cx: &mut Context<View>, path: &Path, text: &str| {
                v.workspace_root
                    .update(cx, |i, cx| i.set_value(root.display().to_string(), w, cx));
                v.workspace_file
                    .update(cx, |i, cx| i.set_value(path.display().to_string(), w, cx));
                v.composer.update(cx, |i, cx| i.set_value(text, w, cx));
                cx.notify();
            };
        let stale_reader = |_: &Path, _: &Path| -> conclave::Result<String> {
            panic!("stale Context action must not read")
        };
        let old=app.update_window(handle,|_,w,cx|{
            w.render_frame(cx);w.click(SharedString::from(format!("account-{a}")),cx);w.click("workbench-context",cx);
            view.update(cx,|v,cx|set_fields(v,w,cx,&file,"Exact draft"));w.render_frame(cx);
            assert_ne!(w.find("read-context").disabled(),Some(true));
            let old=view.read(cx).context_read_pin(cx).unwrap();
            view.update(cx,|v,cx|{
                set_fields(v,w,cx,&other,"Exact draft");v.read_context_with(&old,w,cx,stale_reader);assert_eq!(v.composer.read(cx).value().as_ref(),"Exact draft");
                set_fields(v,w,cx,&file,"Changed draft");v.read_context_with(&old,w,cx,stale_reader);assert_eq!(v.composer.read(cx).value().as_ref(),"Changed draft");
                set_fields(v,w,cx,&file,"Exact draft");
                v.credentials.set(a,"synthetic-not-used".into()).unwrap();v.read_context_with(&old,w,cx,stale_reader);v.credentials.remove(a);
                assert_eq!(v.composer.read(cx).value().as_ref(),"Exact draft");
                assert_eq!(std::fs::read(v.store.path()).unwrap(),baseline);
            });w.render_frame(cx);w.click("read-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"Exact draft\n\n[Local file: reviewed.txt]\nExact local context\n[End local file]");
            view.update(cx,|v,cx|{
                set_fields(v,w,cx,&other,"Range draft");
                v.workspace_line_range.update(cx,|i,cx|i.set_value("2-3",w,cx));
            });w.render_frame(cx);
            let old_range=view.read(cx).context_read_pin(cx).unwrap();
            view.update(cx,|v,cx|{
                v.workspace_line_range.update(cx,|i,cx|i.set_value("2-2",w,cx));
                v.read_context_with(&old_range,w,cx,stale_reader);
                assert_eq!(v.composer.read(cx).value().as_ref(),"Range draft");
                v.workspace_line_range.update(cx,|i,cx|i.set_value("3-2",w,cx));
            });w.render_frame(cx);assert_eq!(w.find("read-context").disabled(),Some(true));
            view.update(cx,|v,cx|v.workspace_line_range.update(cx,|i,cx|i.set_value("2-5",w,cx)));
            w.render_frame(cx);w.click("read-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"Range draft");
            assert!(view.read(cx).status.contains("end of file"));
            view.update(cx,|v,cx|v.workspace_line_range.update(cx,|i,cx|i.set_value("2-3",w,cx)));
            w.render_frame(cx);w.click("read-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"Range draft\n\n[Local file: other.txt:2-3]\nSelected βeta\nSelected third\n[End local file]");
            view.update(cx,|v,cx|v.workspace_line_range.update(cx,|i,cx|i.set_value("",w,cx)));
            view.update(cx,|v,cx|{
                v.composer.update(cx,|i,cx|i.set_value("Folder draft",w,cx));
                v.workspace_directory.update(cx,|i,cx|i.set_value(folder.display().to_string(),w,cx));
            });w.render_frame(cx);
            let old_file=view.read(cx).context_read_pin(cx).unwrap();
            w.click("context-directory-tab",cx);w.render_frame(cx);
            assert!(w.try_find("read-context").is_none());
            assert_ne!(w.find("list-context").disabled(),Some(true));
            let old_dir=view.read(cx).context_read_pin(cx).unwrap();
            view.update(cx,|v,cx|{
                v.read_context_with(&old_file,w,cx,stale_reader);
                v.workspace_directory.update(cx,|i,cx|i.set_value(mention_folder.display().to_string(),w,cx));
                v.read_context_with(&old_dir,w,cx,stale_reader);
                assert_eq!(v.composer.read(cx).value().as_ref(),"Folder draft");
                v.workspace_directory.update(cx,|i,cx|i.set_value(folder.display().to_string(),w,cx));
            });w.render_frame(cx);w.click("list-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"Folder draft\n\n[Local directory: folder]\n\"child\"/\n\"leaf.txt\"\n[End local directory]");
            w.click("context-file-tab",cx);w.render_frame(cx);
            view.update(cx,|v,cx|v.read_context_with(&old_dir,w,cx,stale_reader));
            assert!(w.try_find("list-context").is_none());
            w.click("workbench-tool-close",cx);assert!(view.read(cx).workbench_tool.is_none());old
        }).unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                v.navigate(Selection::Account(b), w, cx);
                v.read_context_with(&old, w, cx, stale_reader);
                assert!(v.composer.read(cx).value().is_empty());
                v.navigate(Selection::Account(a), w, cx);
            });
            w.render_frame(cx);
            w.click("workbench-context", cx);
            view.update(cx, |v, cx| {
                set_fields(v, w, cx, &file, "Exact draft");
                v.read_context_with(&old, w, cx, stale_reader);
                assert_eq!(v.composer.read(cx).value().as_ref(), "Exact draft");
            });
            w.render_frame(cx);
            w.click("workbench-tool-close", cx);
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(handle,|_,w,cx|{
            view.update(cx,|v,cx|{v.composer.update(cx,|i,cx|i.set_value("",w,cx));v.navigate(Selection::Room(group),w,cx);v.set_group_watch(None);v.inspector=true;cx.notify();});
            w.render_frame(cx);w.click("workbench-category-Workspace",cx);w.render_frame(cx);crate::open_inspector_section(w,"workbench-context",cx);crate::reveal_inspector_section(w,"read-context",cx);
            view.update(cx,|v,cx|set_fields(v,w,cx,&mention,"@Group_Alpha reviewed caption"));w.render_frame(cx);w.click("read-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"@Group_Alpha reviewed caption");assert!(view.read(cx).status.contains("reviewed group text references"));
            view.update(cx,|v,cx|set_fields(v,w,cx,&file,"@Group_Alpha reviewed caption"));w.render_frame(cx);
            let old_group=view.read(cx).context_read_pin(cx).unwrap();
            view.update(cx,|v,cx|{
                let original=v.data.clone();let epoch=v.data.rooms[0].member_epoch(alpha).unwrap();v.data.remove_owned_member(group,alpha).unwrap();v.data.add_owned_member(group,alpha).unwrap();assert_ne!(v.data.rooms[0].member_epoch(alpha).unwrap(),epoch);
                v.read_context_with(&old_group,w,cx,stale_reader);assert_eq!(v.composer.read(cx).value().as_ref(),"@Group_Alpha reviewed caption");v.data=original;cx.notify();
            });
            w.render_frame(cx);w.click("workbench-context",cx);assert!(w.try_find("read-context").is_none());w.click("workbench-context",cx);w.render_frame(cx);crate::reveal_inspector_section(w,"read-context",cx);
            view.update(cx,|v,cx|v.read_context_with(&old_group,w,cx,stale_reader));
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"@Group_Alpha reviewed caption");
            w.click("read-context",cx);
            let v=view.read(cx);let text=v.composer.read(cx).value();assert_eq!(text.as_ref(),"@Group_Alpha reviewed caption\n\n[Local file: reviewed.txt]\nExact local context\n[End local file]");
            view.update(cx,|v,cx|{
                v.composer.update(cx,|i,cx|i.set_value("@Group_Alpha reviewed caption",w,cx));
                v.workspace_directory.update(cx,|i,cx|i.set_value(mention_folder.display().to_string(),w,cx));
            });w.render_frame(cx);crate::reveal_inspector_section(w,"context-directory-tab",cx);
            w.click("context-directory-tab",cx);w.render_frame(cx);crate::reveal_inspector_section(w,"list-context",cx);
            w.click("list-context",cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(),"@Group_Alpha reviewed caption");
            assert!(view.read(cx).status.contains("folder listing contains @mentions"));
            view.update(cx,|v,cx|v.workspace_directory.update(cx,|i,cx|i.set_value(folder.display().to_string(),w,cx)));
            w.render_frame(cx);w.click("list-context",cx);
            let v=view.read(cx);let text=v.composer.read(cx).value();assert_eq!(text.as_ref(),"@Group_Alpha reviewed caption\n\n[Local directory: folder]\n\"child\"/\n\"leaf.txt\"\n[End local directory]");
            assert_eq!(composer_group_targets(&v.data,group,&text,v.group_recipients.as_ref()).unwrap(),vec![alpha]);
            assert!(v.data.rooms[0].messages.is_empty()&&v.data.rooms[0].queue.is_empty());assert!(v.busy.is_empty()&&v.credentials.is_empty());assert_eq!(std::fs::read(v.store.path()).unwrap(),baseline);
        }).unwrap();
    }
}
