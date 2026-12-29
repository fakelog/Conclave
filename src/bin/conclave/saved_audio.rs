//! Explicit local WAV review and playback dialog. Source admission and
//! PCM/output protocol are core-owned. No implicit probe, play, device
//! fallback, path reread, or provider operation.
use super::{DialogId, Pin, SavedPreview, SavedView, View};
use crate::{DotPane, Id};
use conclave::{
    audio_supervisor::{self, AudioDrained, AudioFailure, AudioPlayReview, AudioProbe},
    download_preview::{SavedAudioSource, SavedMediaPane},
};
use gpui_kit::{
    base::{Disableable as _, TestSupportExt as _, TestTextExt as _},
    component::{
        ActiveTheme as _, Selectable as _, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Remains reserved while a cancelled helper is terminating/reaping, even
/// when the originating dialog no longer exists.
#[derive(Default)]
pub(crate) struct AudioWorkerLease(Option<Id>);
impl AudioWorkerLease {
    pub(super) fn active(&self) -> bool {
        self.0.is_some()
    }
    fn reserve(&mut self, nonce: Id) -> bool {
        if self.active() {
            return false;
        }
        self.0 = Some(nonce);
        true
    }
    fn finish(&mut self, nonce: Id) -> bool {
        if self.0 != Some(nonce) {
            return false;
        }
        self.0 = None;
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum JobKind {
    Probe,
    Play,
}
struct Pending {
    nonce: Id,
    kind: JobKind,
    cancel: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct Roster {
    id: Id,
    probe: AudioProbe,
}
struct Reviewed {
    id: Id,
    review: AudioPlayReview,
}
pub(super) struct SavedAudioView {
    pending: Option<Pending>,
    // Stop discards the authority to publish results immediately, but the
    // exact nonce/kind remains until the real worker-return callback.
    cancelled_job: Option<(Id, JobKind)>,
    roster: Option<Roster>,
    selected: Option<usize>,
    review: Option<Reviewed>,
    status: String,
}
impl SavedAudioView {
    pub(super) fn new() -> Self {
        Self {
            pending: None,
            cancelled_job: None,
            roster: None,
            selected: None,
            review: None,
            status: "Probe local outputs explicitly. Nothing has been played.".into(),
        }
    }
    #[cfg(all(test, feature = "desktop-smoke"))]
    pub(super) fn install_inert_fixture_probe(&mut self) -> Id {
        self.clear_review();
        let id = Id::new_v4();
        self.roster = Some(Roster {
            id,
            probe: audio_supervisor::inert_audio_probe_for_desktop_fixture(),
        });
        id
    }
    fn clear_review(&mut self) {
        self.roster = None;
        self.selected = None;
        self.review = None;
    }
    fn accepts_completion(&self, nonce: Id, kind: JobKind) -> bool {
        self.pending.as_ref().is_some_and(|p| {
            p.nonce == nonce && p.kind == kind && !p.cancel.load(Ordering::Acquire)
        })
    }
    fn review_selection(&self) -> Option<(Id, usize)> {
        if self.pending.is_some() {
            return None;
        }
        self.roster
            .as_ref()
            .zip(self.selected)
            .filter(|(roster, index)| *index < roster.probe.outputs().len())
            .map(|(roster, index)| (roster.id, index))
    }
    fn can_review(&self) -> bool {
        self.review_selection().is_some()
    }
    fn review_id(&self) -> Option<Id> {
        self.review.as_ref().map(|r| r.id)
    }
    fn pending_nonce(&self) -> Option<Id> {
        self.pending.as_ref().map(|p| p.nonce)
    }
    fn cancel_pending(&mut self, nonce: Id) -> bool {
        if self.pending_nonce() != Some(nonce) {
            return false;
        }
        let Some(pending) = self.pending.take() else {
            return false;
        };
        self.cancelled_job = Some((pending.nonce, pending.kind));
        drop(pending); // signal cancellation, not a worker-reap claim
        self.clear_review();
        self.status = "Stopping local audio operation. No automatic retry.".into();
        true
    }
    fn finish_cancelled(&mut self, nonce: Id, kind: JobKind) -> bool {
        if self.pending.is_some() || self.cancelled_job != Some((nonce, kind)) {
            return false;
        }
        self.cancelled_job = None;
        self.status = "Local audio operation ended after Stop. No automatic retry.".into();
        true
    }
}
fn pane(pin: &Pin) -> Option<SavedMediaPane> {
    match pin.pane {
        DotPane::Media => Some(SavedMediaPane::Media),
        DotPane::Library => Some(SavedMediaPane::Library),
        _ => None,
    }
}
enum JobResult {
    Probe(Box<AudioProbe>),
    Play(AudioDrained),
}
impl View {
    fn audio_document_current(&self, handle: DialogId) -> bool {
        self.saved_document.as_ref().is_some_and(|open| {
            open.handle == handle
                && matches!(
                    self.pinned_saved_preview(&open.pin),
                    Some(SavedPreview::Audio(_))
                )
        })
    }
    fn audio_probe_outputs(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.audio_document_current(handle) || self.audio_worker_lease.active() {
            return;
        }
        let nonce = Id::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let Some(open) = self.saved_document.as_mut() else {
            return;
        };
        let SavedView::Audio(audio) = &mut open.view else {
            return;
        };
        if audio.pending.is_some() || !self.audio_worker_lease.reserve(nonce) {
            return;
        }
        audio.clear_review();
        audio.cancelled_job = None;
        audio.pending = Some(Pending {
            nonce,
            kind: JobKind::Probe,
            cancel,
        });
        audio.status = "Probing exact local outputs…".into();
        let pin = open.pin.clone();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            audio_supervisor::probe(&worker_cancel).map(|probe| JobResult::Probe(Box::new(probe)))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.audio_job_finished(handle, &pin, nonce, JobKind::Probe, result, cx)
            });
        })
        .detach();
    }
    fn audio_select_output(
        &mut self,
        handle: DialogId,
        roster_id: Id,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if !self.audio_document_current(handle) || self.audio_worker_lease.active() {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Audio(audio) = &mut open.view
            && audio.pending.is_none()
            && audio
                .roster
                .as_ref()
                .is_some_and(|r| r.id == roster_id && index < r.probe.outputs().len())
        {
            audio.selected = Some(index);
            audio.review = None;
            audio.status =
                "Output selected. Review the exact source and output before Play.".into();
            cx.notify();
        }
    }
    fn audio_review_play(
        &mut self,
        handle: DialogId,
        roster_id: Id,
        expected_index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.audio_worker_lease.active() {
            return;
        }
        let Some(open) = self
            .saved_document
            .as_ref()
            .filter(|open| open.handle == handle)
        else {
            return;
        };
        let SavedView::Audio(audio) = &open.view else {
            return;
        };
        if audio.review_selection() != Some((roster_id, expected_index)) {
            return;
        }
        let Some(pane) = pane(&open.pin) else {
            return;
        };
        let Some(SavedPreview::Audio(source)) = self.pinned_saved_preview(&open.pin) else {
            return;
        };
        let Ok(candidate) = source.review_candidate(&self.data, &self.credentials, pane) else {
            return;
        };
        let (Some(roster), Some(index)) = (&audio.roster, audio.selected) else {
            return;
        };
        let review = roster.probe.review(index, candidate);
        let Some(open) = self.saved_document.as_mut() else {
            return;
        };
        let SavedView::Audio(audio) = &mut open.view else {
            return;
        };
        audio.review = None;
        match review {
            Ok(review) => {
                audio.review = Some(Reviewed {
                    id: Id::new_v4(),
                    review,
                });
                audio.status = "Exact playback review ready. Play is a separate action.".into();
            }
            Err(e) => audio.status = e.to_string(),
        }
        cx.notify();
    }
    fn audio_play_reviewed(&mut self, handle: DialogId, review_id: Id, cx: &mut Context<Self>) {
        if self.audio_worker_lease.active() {
            return;
        }
        let Some(open) = self
            .saved_document
            .as_ref()
            .filter(|open| open.handle == handle)
        else {
            return;
        };
        let SavedView::Audio(audio) = &open.view else {
            return;
        };
        let Some(review) = audio
            .review
            .as_ref()
            .filter(|review| review.id == review_id && audio.pending.is_none())
        else {
            return;
        };
        let Some(pane) = pane(&open.pin) else {
            return;
        };
        let Some(SavedPreview::Audio(source)) = self.pinned_saved_preview(&open.pin) else {
            return;
        };
        let Ok(candidate) = source.review_candidate(&self.data, &self.credentials, pane) else {
            return;
        };
        // This exact Arc source was reviewed, not another equal-looking item.
        if !std::ptr::eq(review.review.candidate(), candidate.as_ref()) {
            return;
        }
        let nonce = Id::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let Some(open) = self.saved_document.as_mut() else {
            return;
        };
        let SavedView::Audio(audio) = &mut open.view else {
            return;
        };
        if audio.review_id() != Some(review_id) || !self.audio_worker_lease.reserve(nonce) {
            return;
        }
        let Some(Reviewed { review, .. }) = audio.review.take() else {
            self.audio_worker_lease.finish(nonce);
            return;
        };
        audio.cancelled_job = None;
        audio.pending = Some(Pending {
            nonce,
            kind: JobKind::Play,
            cancel,
        });
        audio.status = format!(
            "Submitting reviewed PCM to {} ({})…",
            review.output_label(),
            review.output_name()
        );
        let pin = open.pin.clone();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            audio_supervisor::play(review, &worker_cancel).map(JobResult::Play)
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.audio_job_finished(handle, &pin, nonce, JobKind::Play, result, cx)
            });
        })
        .detach();
    }
    fn audio_job_finished(
        &mut self,
        handle: DialogId,
        pin: &Pin,
        nonce: Id,
        kind: JobKind,
        result: std::result::Result<JobResult, AudioFailure>,
        cx: &mut Context<Self>,
    ) {
        // Worker returned and helper reaped. Release exact lease even if
        // current dialog/route changed; never publish a stale callback.
        if !self.audio_worker_lease.finish(nonce) {
            return;
        }
        cx.notify();
        if !self.audio_document_current(handle) {
            return;
        }
        let Some(open) = self.saved_document.as_mut().filter(|open| {
            open.pin.snapshot_id == pin.snapshot_id
                && open.pin.source_sha256 == pin.source_sha256
                && open.pin.target == pin.target
                && open.pin.pane == pin.pane
        }) else {
            return;
        };
        let SavedView::Audio(audio) = &mut open.view else {
            return;
        };
        // Exact cancelled job completion is status-only. Its probe or
        // playback result must never restore a roster/review or imply
        // successful playback after Stop.
        if audio.finish_cancelled(nonce, kind) {
            cx.notify();
            return;
        }
        if !audio.accepts_completion(nonce, kind) {
            return;
        }
        audio.pending = None;
        audio.clear_review();
        match (kind, result) {
            (JobKind::Probe, Ok(JobResult::Probe(probe))) => {
                let count = probe.outputs().len();
                audio.roster = Some(Roster {
                    id: Id::new_v4(),
                    probe: *probe,
                });
                audio.status = if count == 0 {
                    "No eligible local outputs observed.".into()
                } else {
                    format!("{count} eligible local outputs. Choose one explicitly.")
                };
            }
            (JobKind::Play, Ok(JobResult::Play(drained))) => {
                audio.status = format!(
                    "{} PCM frames submitted and local daemon drained. Audible output is not verified.",
                    drained.frames_submitted
                );
            }
            (_, Err(e)) => audio.status = e.to_string(),
            _ => {
                audio.status =
                    "Local audio helper result did not match the requested operation.".into()
            }
        }
        cx.notify();
    }
    fn audio_stop(&mut self, handle: DialogId, nonce: Id, cx: &mut Context<Self>) {
        if !self.audio_document_current(handle) {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Audio(audio) = &mut open.view
            && audio.cancel_pending(nonce)
        {
            cx.notify();
        }
    }
    pub(super) fn saved_audio_body(
        &self,
        handle: DialogId,
        view: &SavedAudioView,
        source: &SavedAudioSource,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let c = source.candidate();
        let name = c
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "WAV".into());
        let busy = self.audio_worker_lease.active();
        let pending = view.pending.is_some();
        let pending_nonce = view.pending_nonce();
        let expected_selection = view.review_selection();
        let expected_review = view.review_id();
        v_flex().id("dot-saved-audio-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(name))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {} saved bytes · {} Hz · {} channels · {} frames · {} ms",c.mime_type(),c.source_bytes(),c.rate(),c.channels(),c.frames(),c.duration_ms())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Source SHA-256: {}",c.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("PCM SHA-256: {}",c.pcm_sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Immutable saved WAV PCM16. No disk reread or output chosen automatically. Playback uses the exact reviewed local output."))
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-audio-probe").small().label(if busy&&!pending{"Stopping previous operation…"}else{"Probe outputs"}).disabled(busy||pending)
                    .on_click(cx.listener(move|this,_,_,cx|this.audio_probe_outputs(handle,cx))))
                .child(Button::new("dot-saved-audio-stop").small().label("Stop").disabled(!pending)
                    .on_click(cx.listener(move|this,_,_,cx|if let Some(nonce)=pending_nonce {this.audio_stop(handle,nonce,cx)}))))
            .when_some(view.roster.as_ref(),|panel,roster|{
                let roster_id=roster.id;
                panel.child(div().id("dot-saved-audio-output-list").max_h(height*0.22).overflow_y_scroll()
                    .child(v_flex().gap_1().children(roster.probe.outputs().iter().enumerate().map(|(index,output)|{
                        let selected=view.selected==Some(index);
                        Button::new(SharedString::from(format!("dot-saved-audio-output-{roster_id}-{}",output.serial())))
                            .small().label(format!("{} · {} · serial {}",output.label(),output.name(),output.serial()))
                            .selected(selected).aria_selected(selected).disabled(busy||pending)
                            .on_click(cx.listener(move|this,_,_,cx|this.audio_select_output(handle,roster_id,index,cx)))
                    }))).test_support())
            })
            .when_some(view.review.as_ref(),|panel,review|{
                panel.child(div().id("dot-saved-audio-review").text_sm().child(format!("Reviewed: {} · {} · serial {} · PCM {}",
                    review.review.output_label(),review.review.output_name(),review.review.output_serial(),review.review.candidate().pcm_sha256())).test_support())
            })
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-audio-review-button").small().label("Review playback").disabled(busy||!view.can_review())
                    .on_click(cx.listener(move|this,_,_,cx|if let Some((roster,index))=expected_selection {this.audio_review_play(handle,roster,index,cx)})))
                .child(Button::new("dot-saved-audio-play").small().primary().label("Play").disabled(busy||pending||view.review.is_none())
                    .on_click(cx.listener(move|this,_,_,cx|if let Some(review_id)=expected_review {this.audio_play_reviewed(handle,review_id,cx)}))))
            .child(div().id("dot-saved-audio-status").text_sm().child(view.status.clone().test_text(view.status.clone())).test_support())
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke"))]
impl View {
    pub(crate) fn audio_test_review_id(&self) -> Option<Id> {
        let SavedView::Audio(view) = &self.saved_document.as_ref()?.view else {
            return None;
        };
        view.review_id()
    }
    pub(crate) fn audio_test_review_action(
        &mut self,
        roster: Id,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.saved_document.as_ref().map(|open| open.handle) {
            self.audio_review_play(handle, roster, index, cx);
        }
    }
    pub(crate) fn audio_test_play_action(&mut self, review: Id, cx: &mut Context<Self>) {
        if let Some(handle) = self.saved_document.as_ref().map(|open| open.handle) {
            self.audio_play_reviewed(handle, review, cx);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{AudioWorkerLease, JobKind, Pending, SavedAudioView};
    use conclave::Id;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    #[test]
    fn saved_audio_stop_status_changes_only_after_exact_cancelled_worker_returns() {
        let mut lease = AudioWorkerLease::default();
        let mut view = SavedAudioView::new();
        let old = Id::new_v4();
        let new = Id::new_v4();
        let flag = Arc::new(AtomicBool::new(false));
        assert!(lease.reserve(old));
        view.pending = Some(Pending {
            nonce: old,
            kind: JobKind::Play,
            cancel: flag.clone(),
        });
        assert!(!view.cancel_pending(new));
        assert!(!flag.load(Ordering::Acquire));
        assert!(view.cancel_pending(old));
        assert!(flag.load(Ordering::Acquire));
        assert!(view.status.starts_with("Stopping"));
        assert!(!view.accepts_completion(old, JobKind::Play));
        assert!(view.roster.is_none() && view.review.is_none());
        assert!(!lease.reserve(new));
        assert!(!lease.finish(new));
        assert!(!view.finish_cancelled(new, JobKind::Play));
        assert!(!view.finish_cancelled(old, JobKind::Probe));
        assert!(view.status.starts_with("Stopping"));
        // Worker callback releases the exact lease before updating status.
        assert!(lease.finish(old));
        assert!(view.finish_cancelled(old, JobKind::Play));
        assert!(
            view.status
                .starts_with("Local audio operation ended after Stop")
        );
        assert!(!view.finish_cancelled(old, JobKind::Play));
        assert!(lease.reserve(new));
        view.pending = Some(Pending {
            nonce: new,
            kind: JobKind::Probe,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        assert!(!lease.finish(old));
        assert!(!view.finish_cancelled(old, JobKind::Play));
        assert!(view.accepts_completion(new, JobKind::Probe));
        assert!(!view.cancel_pending(old));
    }

    #[test]
    fn saved_audio_initial_review_absent_and_cancelled_lease_drains_exactly() {
        let mut lease = AudioWorkerLease::default();
        let mut view = SavedAudioView::new();
        assert!(!view.can_review() && view.review.is_none() && view.selected.is_none());
        let first = Id::new_v4();
        let second = Id::new_v4();
        let flag = Arc::new(AtomicBool::new(false));
        assert!(lease.reserve(first));
        view.pending = Some(Pending {
            nonce: first,
            kind: JobKind::Probe,
            cancel: flag.clone(),
        });
        assert!(view.accepts_completion(first, JobKind::Probe));
        assert_eq!(view.pending_nonce(), Some(first));
        assert_ne!(view.pending_nonce(), Some(second));
        assert!(!view.accepts_completion(first, JobKind::Play));
        assert!(!view.accepts_completion(second, JobKind::Probe));
        drop(view);
        assert!(flag.load(Ordering::Acquire));
        assert!(!lease.reserve(second));
        assert!(!lease.finish(second));
        assert!(lease.finish(first));
        assert!(lease.reserve(second));
        assert!(!lease.finish(first));
        assert!(lease.finish(second));
    }
}
