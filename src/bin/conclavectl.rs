//! Scriptable smoke/administration entry point. No secrets in command arguments.
use conclave::{
    Account, Delivery, Message, Provider, Role, SendOutcome, Store, active_route::RouteUse,
};
use std::{env, process::ExitCode, sync::atomic::AtomicBool};
use uuid::Uuid;
fn usage() {
    println!(
        "conclavectl --version (-V)\nconclavectl --help (-h)\nconclavectl status\nconclavectl providers\nconclavectl add <provider> <name> <endpoint> <model>\nconclavectl image-preview <approved-root> <image-file>\nconclavectl dot-outbox <account-id> [offset] (local delivery journal)\nconclavectl dot-outbox-archive <account-id> <unknown-message-id> confirm-local-review (local marker only)\nconclavectl dot-files-preview <account-id> <approved-root> <prompt> <file> <display-name> <mime> [more triples]\nconclavectl dot-send-files <account-id> <approved-root> <approval-sha256> <prompt> <file> <display-name> <mime> [more triples] (CONCLAVE_API_KEY)\nconclavectl send-image <account-id> <approved-root> <image-file> <approved-image-sha256> <prompt> (CONCLAVE_API_KEY)\nconclavectl dot-auth-status <account-id> inspect-import-stdin (local-only approved credential JSON on stdin; unverified claims)\nconclavectl dot-workspace <account-id> <workspace-id-or-default>\nconclavectl dot-download <account-id> <remote-message-id> <file-id> <new-output-path> (CONCLAVE_API_KEY)\nconclavectl dots <account-id> (CONCLAVE_API_KEY)\nconclavectl dot-profile-create <account-id> <name> [color] (interactive review; CONCLAVE_API_KEY)\nconclavectl dot-rate-limits <account-id>\nconclavectl dot-model-roster <account-id>\nconclavectl dot-delete <account-id> <profile-or-page> <target-id> (interactive review)\nconclavectl dot-select <account-id> <profile-id> (CONCLAVE_API_KEY)\nconclavectl dot-library-download <account-id> <observed-node-id> <observed-file-id> <new-output-path> (CONCLAVE_API_KEY)\nconclavectl dot-memory-export <account-id> (explicit private account/workspace memories to stdout)\nconclavectl dot-memory-snapshot <account-id> <new-absolute-md-path> confirm-private-export (global account/workspace memories, selected exact root goal if supported, local room cache)\nconclavectl dot-runtime-status <account-id> (read-only)\nconclavectl dot-runtime-change <account-id> <profile-id> <expected-running-or-paused> <pause-or-resume>\nconclavectl dot-library <account-id> (read-only, CONCLAVE_API_KEY)\nconclavectl dot-page-create <account-id> <document-or-spatial> <title> (explicit create)\nconclavectl dot-threads <account-id> (read-only, CONCLAVE_API_KEY)\nconclavectl dot-goal <account-id> (read-only, CONCLAVE_API_KEY)\nconclavectl dot-goal-set <account-id> <thread-id> <expected-goal-sha256> <goal>\nconclavectl dot-goal-clear <account-id> <thread-id> <expected-goal-sha256>\nconclavectl dot-celsius <account-id> (one bounded observation session)\nconclavectl dot-live <account-id> (single bounded subscription, CONCLAVE_API_KEY)\nconclavectl dot-history <account-id> [after-message-id] (CONCLAVE_API_KEY)\nconclavectl chats <account-id>\nconclavectl chat-new <account-id> <title>\nconclavectl chat-select <account-id> <default-or-session-id>\nconclavectl prompts [query]\nconclavectl prompt-add <title> <trigger-or-dash> <category-or-dash> <body>\nconclavectl prompt-edit <id> <title> <trigger-or-dash> <category-or-dash> <body>\nconclavectl prompt-show <id>\nconclavectl prompt-pin <id> <yes-or-no>\nconclavectl prompt-delete <id> confirm-delete\nconclavectl schedules\nconclavectl schedule-add <account-id> <name> <delay-minutes> <repeat-minutes-or-once> <prompt>\nconclavectl schedule-calendar <account-id> <name> <daily@HH:MMZ-or-weekdays@HH:MMZ-or-weekly@mon@HH:MMZ-or-...@HH:MM[IANA]-or-once@RFC3339-or-cron@5-fields[IANA]> <prompt>\nconclavectl schedule-run-now <schedule-id> (CONCLAVE_API_KEY)\nconclavectl schedule-tick <account-id>  (CONCLAVE_API_KEY environment; only that account)\nconclavectl schedule-pause <schedule-id>\nconclavectl schedule-resume <schedule-id>\nconclavectl schedule-edit <schedule-id> <name> <prompt> (saves paused)\nconclavectl schedule-rearm-once <schedule-id> <delay-minutes> (paused unconsumed relative once only)\nconclavectl schedule-history <schedule-id>\nconclavectl schedule-delete <schedule-id> confirm-delete (paused or consumed only)\nconclavectl gemweb-list <account-id> (CONCLAVE_API_KEY = credential JSON)\nconclavectl gemweb-select <account-id> <conversation-id>\nconclavectl gemweb-history <account-id>\nconclavectl agy-list <account-id> (CONCLAVE_API_KEY = credential JSON)\nconclavectl agy-select <account-id> <conversation-id>\nconclavectl agy-history <account-id>\nconclavectl orca-bots <account-id>\nconclavectl orca-chats <account-id> <bot>\nconclavectl orca-select <account-id> <bot> <session>\nconclavectl orca-history <account-id>\nconclavectl cue-agents <account-id> (CONCLAVE_API_KEY = Manus API key)\nconclavectl cue-select <account-id> <agent-id>\nconclavectl cue-history <account-id>\nconclavectl cue-stop <account-id>\nconclavectl ds-targets <account-id> (CONCLAVE_API_KEY = explicit Cookie)\nconclavectl ds-select <account-id> <bot:id-or-room:id>\nconclavectl ds-history <account-id>\nconclavectl settings <account-id> <model> <temperature-or-default> <system-instruction>\nconclavectl models <account-id>  (CONCLAVE_API_KEY environment)\nconclavectl search <query>\nconclavectl proxy <account-id> <proxy-url-or-direct>\nconclavectl send <account-id> <message>    (CONCLAVE_API_KEY environment)\nCONCLAVE_DATA_PATH overrides the local metadata path. No automatic retry."
    );
    println!(
        "conclavectl transcript-html-preview <account|group> <id> <new-absolute-html-path>\nconclavectl transcript-html-export <account|group> <id> <new-absolute-html-path> <approval-sha256>"
    );
    println!(
        "conclavectl transcript-json-preview <account|group> <id> <new-absolute-json-path>\nconclavectl transcript-json-export <account|group> <id> <new-absolute-json-path> <exported-at-ms> <approval-sha256>"
    );
    println!(
        "conclavectl dot-memory-snapshot-verified <account-id> <new-absolute-md-path> confirm-verified-read (explicit direct DM read, interactive final save)"
    );
    eprint!("{}", conclave::dot_native_cli::NATIVE_CLI_USAGE);
}
fn main() -> ExitCode {
    #[cfg(not(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64")))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--internal-pdf-worker"))
    {
        return ExitCode::from(2);
    }
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    if let Some(code) = conclave::pdf_worker::internal_worker_entry() {
        return ExitCode::from(code);
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
fn run() -> conclave::Result<()> {
    use conclave::build_identity::{BuildIdentity, StandaloneFlag, standalone_flag};
    let os_args: Vec<_> = env::args_os().skip(1).collect();
    match standalone_flag(&os_args, true) {
        Some(StandaloneFlag::Version) => {
            println!("{}", BuildIdentity::compiled().line("conclavectl"));
            return Ok(());
        }
        Some(StandaloneFlag::Help) => {
            usage();
            return Ok(());
        }
        Some(StandaloneFlag::Invalid) => {
            return Err(conclave::Error::Invalid(
                "use one standalone --version or --help flag",
            ));
        }
        None => {}
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let store = Store::configured_path()?.lock()?;
    let mut data = store.load()?;
    let native_args: Vec<_> = args.iter().map(String::as_str).collect();
    conclave::active_route::preflight_cli_route(&data, &native_args)?;
    if conclave::dot_native_cli::handle_native_cli(&mut data, &store, &native_args)? {
        return Ok(());
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["status"] => println!(
            "{}",
            serde_json::json!({"accounts":data.accounts.len(),"rooms":data.rooms.len(),"messages":data.conversations.values().map(|c|c.messages.len()).sum::<usize>()})
        ),
        [
            command @ ("transcript-html-preview" | "transcript-html-export"),
            kind,
            id,
            output,
            ..,
        ] => {
            let id = Uuid::parse_str(id)
                .map_err(|_| conclave::Error::Invalid("transcript target ID"))?;
            let target = match *kind {
                "account" => conclave::export_html::TranscriptTarget::DirectAccount(id),
                "group" => conclave::export_html::TranscriptTarget::Group(id),
                _ => return Err(conclave::Error::Invalid("transcript target kind")),
            };
            let expected = if *command == "transcript-html-export" {
                if args.len() != 5 {
                    return Err(conclave::Error::Invalid("review SHA required"));
                }
                Some(args[4].as_str())
            } else {
                if args.len() != 4 {
                    return Err(conclave::Error::Invalid("preview arguments"));
                }
                None
            };
            let review = conclave::export_html::HtmlExportReview::prepare(
                &data,
                target,
                std::path::Path::new(output),
            )?;
            if let Some(expected) = expected {
                review.save(&data, expected)?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(review.summary())
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        [
            "transcript-json-preview" | "transcript-json-export",
            kind,
            id,
            output,
            ..,
        ] => {
            let id = Uuid::parse_str(id)
                .map_err(|_| conclave::Error::Invalid("transcript target ID"))?;
            let target = match *kind {
                "account" => conclave::export_html::TranscriptTarget::DirectAccount(id),
                "group" => conclave::export_html::TranscriptTarget::Group(id),
                _ => return Err(conclave::Error::Invalid("transcript target kind")),
            };
            let path = std::path::Path::new(output);
            let review = if args[0] == "transcript-json-preview" && args.len() == 4 {
                conclave::export_json::JsonExportReview::prepare(&data, target, path)?
            } else if args[0] == "transcript-json-export" && args.len() == 6 {
                let exported_at_ms = args[4]
                    .parse::<u64>()
                    .map_err(|_| conclave::Error::Invalid("export timestamp"))?;
                let review = conclave::export_json::JsonExportReview::prepare_at(
                    &data,
                    target,
                    path,
                    exported_at_ms,
                )?;
                review.save(&data, &args[5])?;
                review
            } else {
                return Err(conclave::Error::Invalid(
                    "JSON export preview or timestamp and review SHA required",
                ));
            };
            println!(
                "{}",
                serde_json::to_string_pretty(review.summary())
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["providers"] => {
            for p in Provider::ALL {
                println!(
                    "{}\t{}\t{}",
                    serde_json::to_value(p).unwrap().as_str().unwrap(),
                    p.label(),
                    if p.supported() {
                        "available"
                    } else {
                        "planned"
                    }
                );
            }
        }
        ["add", p, name, url, model] => {
            let p: Provider = serde_json::from_value(serde_json::Value::String((*p).into()))
                .map_err(|_| conclave::Error::Invalid("provider"))?;
            if !p.supported() {
                return Err(conclave::Error::Unsupported);
            }
            let a = Account::new(name, p, url, model)?;
            let id = a.id;
            data.add_account(a)?;
            store.save(&data)?;
            println!("{id}");
        }
        ["image-preview", root, file] => {
            let scope = conclave::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
            let image = conclave::attachment::PreparedImage::open(
                &scope,
                std::path::Path::new(file),
                true,
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(image.receipt())
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-outbox", id] | ["dot-outbox", id, _] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let offset = args
                .get(2)
                .map(|v| {
                    v.parse::<usize>()
                        .map_err(|_| conclave::Error::Invalid("offset"))
                })
                .transpose()?
                .unwrap_or(0);
            let view = data.dot_outbox(id, offset, conclave::dot_outbox::MAX_OUTBOX_PAGE, true)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&view).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-outbox-archive", id, message, "confirm-local-review"] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let mid =
                Uuid::parse_str(message).map_err(|_| conclave::Error::Invalid("message id"))?;
            let at = store.archive_dot_unknown(&mut data, id, mid, true)?;
            println!(
                "{}",
                serde_json::json!({"status":"archived_unknown","reviewed_at_ms":at,"remote_delivery":"unknown"})
            );
        }
        ["dot-auth-status", id, "inspect-import-stdin"] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Management)?.account();
            let draft = conclave::dot_credentials::CredentialImport::prepare_reader(
                a,
                std::io::stdin().lock(),
            )?;
            let secret = draft.into_session_secret(a, true)?;
            let status =
                conclave::dot_auth_status::inspect(a, Some(secret.as_str()), conclave::now_ms())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&status).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-workspace", id, workspace] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.account_mut(id)?
                .set_dot_account_id(if *workspace == "default" {
                    ""
                } else {
                    workspace
                })?;
            data.reconcile_unsent_routes();
            store.save(&data)?;
            println!("Dot workspace route saved");
        }
        ["dot-download", id, message, file, output] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Direct)?.account();
            let target = data.dot_download_target(id, message, file)?;
            let destination =
                conclave::export::PinnedOutput::prepare(std::path::Path::new(output))?;
            let secret = data
                .active_account_for(a, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
            let result = worker.pin.adapter()?.dot_download(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                &target,
                &worker.cancel,
            );
            let downloaded = worker.finish_passive(&store, &mut data, result)?;
            downloaded.save_pinned(&destination)?;
            println!(
                "{}",
                serde_json::to_string_pretty(downloaded.receipt())
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["dots", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker
                .pin
                .adapter()?
                .dot_profiles(worker.pin.account(), Some(worker.secret.as_str()));
            let rows = worker.finish_passive(&store, &mut data, result)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-profile-create", id, name] | ["dot-profile-create", id, name, _] => {
            use std::io::IsTerminal;
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(conclave::Error::Invalid(
                    "profile creation requires interactive review",
                ));
            }
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let a = worker.pin.account();
            let secret = Some(worker.secret.as_str());
            let adapter = worker.pin.adapter()?;
            let color = args.get(3).map(String::as_str);
            let receipt = execute_cli_interactive_management_change(
                &store,
                &mut data,
                &worker,
                || adapter.dot_preview_create_profile_color(a, secret, name, color, &worker.cancel),
                |_, draft| {
                    if !draft.matches(a) || !draft.matches_inputs(name, color) {
                        return Err(conclave::Error::Conflict);
                    }
                    eprintln!(
                        "Create Dot {:?} in account {:?} ({id}), workspace {:?}; {} existing, create_additional={}. This creates and initializes a remote profile/thread, but does not select it.",
                        draft.name(),
                        a.name,
                        a.dot_account_id.as_deref().unwrap_or("credential default"),
                        draft.existing_count(),
                        draft.additional()
                    );
                    eprintln!("Requested color: {:?}", draft.color());
                    exact_cli_review_confirmation(
                        "CREATE",
                        std::io::stdin().lock(),
                        std::io::stderr().lock(),
                    )
                },
                |draft| {
                    adapter.dot_create_profile(a, secret, draft, &worker.cancel).inspect_err(|_| {
                    eprintln!("Creation not confirmed; refresh profiles before trying again. No retry.")
                })
                },
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| conclave::Error::Local)?
            );
        }
        [command @ ("dot-rate-limits" | "dot-model-roster"), id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Management)?.account();
            if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
                return Err(conclave::Error::Unsupported);
            }
            let worker = CliDotWorker::capture_management(&data, id)?;
            let adapter = worker.pin.adapter()?;
            let result = if *command == "dot-rate-limits" {
                let observed = adapter.dot_rate_limits(
                    worker.pin.account(),
                    Some(worker.secret.as_str()),
                    &worker.cancel,
                );
                serde_json::to_value(worker.finish_passive(&store, &mut data, observed)?)
            } else {
                let observed = adapter.dot_model_roster(
                    worker.pin.account(),
                    Some(worker.secret.as_str()),
                    &worker.cancel,
                );
                serde_json::to_value(worker.finish_passive(&store, &mut data, observed)?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&result.map_err(|_| conclave::Error::Local)?)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-delete", id, "page", target_id] => {
            use std::io::IsTerminal;
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(conclave::Error::Invalid(
                    "deletion requires interactive review",
                ));
            }
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let a = worker.pin.account();
            let secret = Some(worker.secret.as_str());
            let adapter = worker.pin.adapter()?;
            let kind = conclave::dot::DeleteKind::Page;
            let receipt = execute_cli_interactive_management_change(
                &store,
                &mut data,
                &worker,
                || adapter.dot_preview_delete(a, secret, kind, target_id, &worker.cancel),
                |state, draft| {
                    if !draft.matches(a)
                        || draft.kind() != kind
                        || draft.id() != *target_id
                        || !draft.matches_credential(worker.secret.as_str())
                    {
                        return Err(conclave::Error::Conflict);
                    }
                    // This is the existing authenticated Library roster row,
                    // not a claim of independent server ACL ownership.
                    state.check_dot_delete_unpinned(draft)?;
                    eprintln!(
                        "Permanently delete remote {:?} {:?} ({:?}) for account {:?} ({id}), workspace {:?}. No local history removed. Remote completion may not be confirmed.",
                        draft.kind(),
                        draft.title(),
                        draft.id(),
                        a.name,
                        a.dot_account_id.as_deref().unwrap_or("credential default")
                    );
                    exact_cli_review_confirmation(
                        "DELETE",
                        std::io::stdin().lock(),
                        std::io::stderr().lock(),
                    )?;
                    state.check_dot_delete_unpinned(draft)
                },
                |draft| {
                    adapter.dot_delete_reviewed(a, secret, draft, &worker.cancel).inspect_err(|_| {
                    eprintln!("Deletion not confirmed. Refresh remote roster before any manual retry.")
                })
                },
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-delete", id, kind, target_id] => {
            use std::io::{IsTerminal, Write};
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(conclave::Error::Invalid(
                    "deletion requires interactive review",
                ));
            }
            let kind = match *kind {
                "profile" => conclave::dot::DeleteKind::Profile,
                "page" => conclave::dot::DeleteKind::Page,
                _ => return Err(conclave::Error::Invalid("deletion target kind")),
            };
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let adapter = data.adapter_for_active(a, RouteUse::Management)?;
            let cancel = AtomicBool::new(false);
            let draft = adapter.dot_preview_delete(
                a,
                secret.as_ref().map(|s| s.as_str()),
                kind,
                target_id,
                &cancel,
            )?;
            data.check_dot_delete_unpinned(&draft)?;
            eprintln!(
                "Permanently delete remote {:?} {:?} ({:?}) for account {:?} ({id}), workspace {:?}. No local history removed. Remote completion may not be confirmed.",
                draft.kind(),
                draft.title(),
                draft.id(),
                a.name,
                a.dot_account_id.as_deref().unwrap_or("credential default")
            );
            eprint!("Type DELETE to approve exactly one request: ");
            std::io::stderr()
                .flush()
                .map_err(|_| conclave::Error::Local)?;
            let mut confirm = String::new();
            std::io::stdin()
                .read_line(&mut confirm)
                .map_err(|_| conclave::Error::Local)?;
            if confirm.trim() != "DELETE" {
                return Err(conclave::Error::Cancelled);
            }
            let receipt = adapter
                .dot_delete_reviewed(a, secret.as_ref().map(|s| s.as_str()), draft, &cancel)
                .inspect_err(|_| {
                    eprintln!(
                        "Deletion not confirmed. Refresh remote roster before any manual retry."
                    )
                })?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-select", id, profile] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            let secret = secret
                .as_deref()
                .ok_or(conclave::Error::MissingCredential)?;
            let blocked = std::collections::BTreeSet::new();
            let plan = conclave::dot_profile_switch::ProfileSwitchPlan::new(
                &data, id, profile, None, &blocked,
            )?;
            let cancel = AtomicBool::new(false);
            let verified = data
                .adapter_for_active(&a, RouteUse::Direct)?
                .dot_verify_profile_switch(plan, Some(secret.as_str()), &cancel)?;
            let p = store.save_verified_dot_profile_switch(
                &mut data,
                verified,
                secret.as_str(),
                &blocked,
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&p).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-library-download", id, node, file, output] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.active_account(id, RouteUse::Management)?;
            let destination =
                conclave::export::PinnedOutput::prepare(std::path::Path::new(output))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let adapter = worker.pin.adapter()?;
            let item = execute_cli_library_download(
                &store,
                &mut data,
                &worker,
                || adapter.dot_library(worker.pin.account(), Some(worker.secret.as_str()), 25),
                |roster| {
                    let target = roster.download_target(worker.pin.account(), node, file)?;
                    adapter.dot_download(
                        worker.pin.account(),
                        Some(worker.secret.as_str()),
                        &target,
                        &worker.cancel,
                    )
                },
            )?;
            item.save_pinned(&destination)?;
            println!(
                "{}",
                serde_json::to_string_pretty(item.receipt()).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-memory-snapshot", id, output, "confirm-private-export"] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let path = std::path::Path::new(output);
            let destination = conclave::export::PinnedOutput::markdown(path)?;
            let plan = conclave::dot_memory_snapshot::FastMemoryPlan::new(&data, id)?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = plan.collect_active(&data, Some(worker.secret.as_str()), &worker.cancel);
            let doc = worker.finish_fast_memory_collect(&store, &mut data, &plan, result)?;
            doc.save_pinned(&destination)?;
            println!(
                "Private Markdown saved: {} global memory rows, {} local room records, root goal observed: {}. Completeness unknown.",
                doc.memory_count(),
                doc.local_history_count(),
                doc.goal_observed()
            );
        }
        [
            "dot-memory-snapshot-verified",
            id,
            output,
            "confirm-verified-read",
        ] => {
            use std::io::Write as _;
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let secret = data
                .active_account(id, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            let mut credentials = conclave::Credentials::default();
            credentials.set(id, secret.as_str().to_owned())?;
            let plan = conclave::dot_memory_snapshot::VerifiedFastMemoryPlan::prepare(
                &data,
                &credentials,
                id,
                std::path::Path::new(output),
            )?;
            // The collector uses this very plan's pin and cancellation Arc,
            // not a newly captured route or replacement collection plan.
            let lease = plan.worker_pin().cancellation();
            let leases = std::collections::BTreeMap::from([(id, lease)]);
            let result = plan.collect(secret.as_str());
            let observed = finish_verified_memory_collect(
                &store,
                &mut data,
                &credentials,
                &plan,
                leases.get(&id),
                result,
            )?;
            let doc = plan.finish(observed, &data, &credentials)?;
            let summary = doc.summary();
            // Do not print private memory text to a terminal or pipeline.
            // This exact in-process document and pinned path are reviewed
            // once; rejecting/EOF creates no file or remote write.
            eprintln!(
                "Review verified snapshot to {} ({} bytes): {} global rows, {} local cache rows, root goal observed: {}; {} verified room text rows, parser skipped {}, deleted {}, nontext/ambiguous {}, budget omitted {}, more observed: {}. Completeness unknown.",
                doc.output_path().display(),
                doc.preview().len(),
                doc.memory_count(),
                doc.local_history_count(),
                doc.goal_observed(),
                summary.included,
                summary.skipped_by_parser,
                summary.deleted,
                summary.nontext_or_ambiguous,
                summary.omitted_by_budget,
                summary.has_more
            );
            eprint!("Type SAVE to write this exact private document: ");
            std::io::stderr()
                .flush()
                .map_err(|_| conclave::Error::Local)?;
            let mut confirm = String::new();
            std::io::stdin()
                .read_line(&mut confirm)
                .map_err(|_| conclave::Error::Local)?;
            if confirm.trim() != "SAVE" {
                return Err(conclave::Error::Cancelled);
            }
            doc.save(&data, &credentials, true)?;
            println!("Private verified Markdown saved; no transcript merge or remote send.");
        }
        ["dot-memory-export", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker.pin.adapter()?.dot_account_memories(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                &worker.cancel,
            );
            let observed = worker.finish_passive(&store, &mut data, result)?;
            // Output JSON escapes untrusted text controls; never save memory contents to the local database.
            let output = serde_json::json!({
                "source": "chatgpt_global_memory_observation",
                "account_id": observed.account_id(),
                "workspace_id": observed.workspace_id(),
                "complete": false,
                "memories": observed.contents().collect::<Vec<_>>()
            });
            serde_json::to_writer_pretty(std::io::stdout().lock(), &output)
                .map_err(|_| conclave::Error::Local)?;
            println!();
        }
        ["dot-runtime-status", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker
                .pin
                .adapter()?
                .dot_runtime_status(worker.pin.account(), Some(worker.secret.as_str()));
            let status = worker.finish_passive(&store, &mut data, result)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&status).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-runtime-change", id, profile, expected, desired] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let expected = match *expected {
                "running" => false,
                "paused" => true,
                _ => return Err(conclave::Error::Invalid("expected runtime state")),
            };
            let paused = match *desired {
                "pause" => true,
                "resume" => false,
                _ => return Err(conclave::Error::Invalid("runtime change")),
            };
            let worker = CliDotWorker::capture_management(&data, id)?;
            let a = worker.pin.account();
            let secret = Some(worker.secret.as_str());
            let adapter = worker.pin.adapter()?;
            let confirmed = execute_cli_reviewed_management_change(
                &store,
                &mut data,
                &worker,
                || adapter.dot_runtime_status(a, secret),
                |status| {
                    if status.profile != *profile || status.paused != expected {
                        return Err(conclave::Error::Conflict);
                    }
                    let change = conclave::dot::RuntimeChange::new(a, status, paused)?;
                    adapter.dot_change_runtime(a, secret, change, &worker.cancel)
                },
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&confirmed).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-library", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker.pin.adapter()?.dot_library(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                25,
            );
            let roster = worker.finish_passive(&store, &mut data, result)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&roster).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-page-create", id, layout, title] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let layout = match *layout {
                "document" => conclave::dot::PageLayout::Document,
                "spatial" => conclave::dot::PageLayout::Spatial,
                _ => return Err(conclave::Error::Invalid("page layout")),
            };
            let worker = CliDotWorker::capture_management(&data, id)?;
            let a = worker.pin.account();
            let draft = conclave::dot::PageDraft::new(a, title, layout)?;
            let adapter = worker.pin.adapter()?;
            let receipt = execute_cli_management_mutation(&store, &mut data, &worker, || {
                adapter.dot_create_page(a, Some(worker.secret.as_str()), draft, &worker.cancel)
            })?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-threads", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker
                .pin
                .adapter()?
                .dot_threads(worker.pin.account(), Some(worker.secret.as_str()));
            let rows = worker.finish_passive(&store, &mut data, result)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-goal", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Management)?.account();
            if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
                return Err(conclave::Error::Unsupported);
            }
            if a.remote_profile.is_none() || a.remote_room.is_none() {
                return Err(conclave::Error::Invalid("choose Dot profile first"));
            }
            let worker = CliDotWorker::capture_management(&data, id)?;
            let result = worker.pin.adapter()?.dot_goal(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                &worker.cancel,
            );
            let goal = worker.finish_passive(&store, &mut data, result)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"observation":goal,"sha256":goal.fingerprint()?})
                )
                .map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-goal-set", id, thread, sha, _] | ["dot-goal-clear", id, thread, sha] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let worker = CliDotWorker::capture_management(&data, id)?;
            let a = worker.pin.account();
            let secret = Some(worker.secret.as_str());
            let adapter = worker.pin.adapter()?;
            let goal = execute_cli_reviewed_management_change(
                &store,
                &mut data,
                &worker,
                || adapter.dot_goal(a, secret, &worker.cancel),
                |prior| {
                    if prior.thread != *thread || prior.fingerprint()? != *sha {
                        return Err(conclave::Error::Conflict);
                    }
                    let change = if let Some(desired) = args.get(4) {
                        conclave::dot_goal::GoalChange::set(prior, desired)?
                    } else {
                        conclave::dot_goal::GoalChange::clear(prior)?
                    };
                    adapter.dot_change_goal(a, secret, &change, &worker.cancel)
                },
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"observation":goal,"sha256":goal.fingerprint()?})
                )
                .map_err(|_| conclave::Error::Local)?
            );
        }
        ["dot-celsius", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
            let result = worker.pin.adapter()?.dot_celsius(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                &worker.cancel,
                |event| {
                    if let conclave::dot_celsius::CelsiusEvent::Activity { busy, label } =
                        &event.event
                    {
                        println!("{}", serde_json::json!({"busy":busy,"label":label}));
                    }
                    if matches!(
                        &event.event,
                        conclave::dot_celsius::CelsiusEvent::RefreshHint
                    ) {
                        // Unit signal only: no raw remote ID or actor.
                        data.merge_celsius_observation(id, event)?;
                        println!("{}", serde_json::json!({"history_refresh_hint":true}));
                        return Ok(());
                    }
                    let mut next = data.clone();
                    let merged = next.merge_celsius_observation(id, event)?;
                    if merged.added > 0 || merged.updated > 0 {
                        store.save(&next)?;
                        data = next;
                        println!("{}", serde_json::json!({"merge":merged}));
                    }
                    Ok(())
                },
            );
            let n = worker.finish_passive(&store, &mut data, result)?;
            println!("{}", serde_json::json!({"observed":n,"stream":"closed"}));
        }
        ["dot-live", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
            let result = worker.pin.adapter()?.dot_live(
                worker.pin.account(),
                Some(worker.secret.as_str()),
                &worker.cancel,
                |event| {
                    match event {
                        conclave::dot::LiveObservation::Message(page) => {
                            let mut next = data.clone();
                            let merged = next.merge_dot_page(id, *page)?;
                            if merged.added > 0 || merged.updated > 0 {
                                store.save(&next)?;
                                data = next;
                            }
                            println!("{}", serde_json::json!({"message_merge":merged}));
                        }
                        conclave::dot::LiveObservation::Activity { busy, label } => {
                            println!("{}", serde_json::json!({"busy":busy,"label":label}))
                        }
                        conclave::dot::LiveObservation::RefreshHint => {
                            println!("{}", serde_json::json!({"history_refresh_hint":true}));
                        }
                    }
                    Ok(())
                },
            );
            let n = worker.finish_passive(&store, &mut data, result)?;
            println!("{}", serde_json::json!({"observed":n,"stream":"closed"}));
        }
        ["dot-history", id] | ["dot-history", id, _] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            let after = args.get(2).map(String::as_str);
            if let Some(after) = after {
                conclave::dot_history_cursor::check_direct_after_anchor(&data, id, after).map_err(
                    |_| {
                        conclave::Error::Invalid(
                            "cursor must be a unique live accepted message in this Dot room",
                        )
                    },
                )?;
            }
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
            let credential = conclave::dot_history_cursor::HistoryCredential::capture(
                &data,
                &worker.credentials,
                id,
                RouteUse::Direct,
            )?;
            let scan_result = worker.pin.adapter()?.dot_history_catch_up(
                worker.pin.account(),
                &credential,
                after,
                &worker.cancel,
            );
            let scan = worker.finish_passive(&store, &mut data, scan_result)?;
            let report = scan.report().clone();
            let observed = scan.observed_ids().clone();
            let tombstones = scan.observed_deletions();
            let result = scan.merge_direct(&mut data, &worker.credentials)?;
            // Return only currently visible observed rows in canonical local
            // order; never print stale deleted content or opaque cursor tokens.
            let messages = data
                .messages(id)
                .iter()
                .filter(|m| {
                    m.remote_id.as_deref().is_some_and(|remote| {
                        observed.contains(remote)
                            && data.dot_message_deleted_at(id, remote).is_none()
                    })
                })
                .cloned()
                .collect::<Vec<_>>();
            store.save(&data)?;
            println!(
                "{}",
                serde_json::json!({"messages":messages,"has_more":report.has_more,"skipped":report.skipped,"merge":result,"tombstones":tombstones,"scan":report})
            );
        }
        ["chats", id] => {
            let account =
                Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.account(account)?;
            if !conclave::sessions::supported(a.provider) {
                return Err(conclave::Error::Unsupported);
            }
            println!(
                "{}",
                serde_json::json!({"active":a.local_session,"default":"Default chat","sessions":data.local_sessions.iter().filter(|r|r.account==account).collect::<Vec<_>>()})
            );
        }
        ["chat-new", id, title] => {
            let account =
                Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let session = data.create_local_session(account, title)?;
            store.save(&data)?;
            println!("{session}");
        }
        ["chat-select", id, session] => {
            let account =
                Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let session = if *session == "default" {
                None
            } else {
                Some(Uuid::parse_str(session).map_err(|_| conclave::Error::Invalid("session id"))?)
            };
            data.select_local_session(account, session)?;
            store.save(&data)?;
            println!("{}", data.local_title(account)?);
        }
        ["prompts"] | ["prompts", _] => {
            let query = args.get(1).map(String::as_str).unwrap_or_default();
            let rows = data.prompts.search(query)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).map_err(|_| conclave::Error::Local)?
            );
        }
        ["prompt-add", title, alias, category, body] => {
            let draft = conclave::prompts::PromptDraft::new(
                title,
                body,
                None,
                (*category != "-").then(|| category.to_string()),
                (*alias != "-").then(|| alias.to_string()),
            )?;
            let id = data.prompts.create(draft, conclave::now_ms())?;
            store.save(&data)?;
            println!("{id}");
        }
        ["prompt-edit", id, title, alias, category, body] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("prompt id"))?;
            let description = data.prompts.get(id)?.draft.description.clone();
            let draft = conclave::prompts::PromptDraft::new(
                title,
                body,
                description,
                (*category != "-").then(|| category.to_string()),
                (*alias != "-").then(|| alias.to_string()),
            )?;
            data.prompts.update(id, draft, conclave::now_ms())?;
            store.save(&data)?;
        }
        ["prompt-show", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("prompt id"))?;
            print!("{}", data.prompts.get(id)?.draft.body);
        }
        ["prompt-pin", id, flag @ ("yes" | "no")] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("prompt id"))?;
            data.prompts.pin(id, *flag == "yes", conclave::now_ms())?;
            store.save(&data)?;
        }
        ["prompt-delete", id, "confirm-delete"] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("prompt id"))?;
            data.prompts.delete(id)?;
            store.save(&data)?;
        }
        ["schedules"] => println!(
            "{}",
            serde_json::to_string_pretty(&data.schedules).map_err(|_| conclave::Error::Local)?
        ),
        ["schedule-add", id, name, delay, repeat, prompt] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let account = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let delay = delay
                .parse()
                .map_err(|_| conclave::Error::Invalid("delay minutes"))?;
            let repeat = if *repeat == "once" {
                None
            } else {
                Some(
                    repeat
                        .parse()
                        .map_err(|_| conclave::Error::Invalid("repeat minutes"))?,
                )
            };
            let job = conclave::schedule::Schedule::new(
                account,
                name,
                prompt,
                conclave::now_ms(),
                delay,
                repeat,
            )?;
            let sid = data.add_schedule(job)?;
            store.save(&data)?;
            println!("{sid}");
        }
        ["schedule-calendar", id, name, rule, prompt] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let account = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let job = if rule.starts_with("once@") {
                let instant = conclave::schedule_once::AbsoluteOnce::parse(rule)?;
                conclave::schedule::Schedule::new_absolute_once(
                    account,
                    name,
                    prompt,
                    conclave::now_ms(),
                    instant,
                )?
            } else if rule.starts_with("cron@") {
                let cron = conclave::schedule_cron::CronRule::parse(rule)?;
                conclave::schedule::Schedule::new_cron(
                    account,
                    name,
                    prompt,
                    conclave::now_ms(),
                    cron,
                )?
            } else if rule.contains('[') {
                let calendar = conclave::schedule_zone::ZonedCalendarRule::parse(rule)?;
                conclave::schedule::Schedule::new_zoned_calendar(
                    account,
                    name,
                    prompt,
                    conclave::now_ms(),
                    calendar,
                )?
            } else {
                let calendar = conclave::schedule::CalendarRule::parse_utc(rule)?;
                conclave::schedule::Schedule::new_calendar(
                    account,
                    name,
                    prompt,
                    conclave::now_ms(),
                    calendar,
                )?
            };
            let sid = data.add_schedule(job)?;
            store.save(&data)?;
            println!("{sid}");
        }
        [command @ ("schedule-pause" | "schedule-resume"), id] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            if *command == "schedule-pause" {
                data.pause_schedule(sid)?;
            } else {
                data.resume_schedule(sid, conclave::now_ms())?;
            }
            store.save(&data)?;
        }
        ["schedule-edit", id, name, prompt] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            data.edit_schedule(sid, name, prompt)?;
            store.save(&data)?;
            println!("Schedule edited and paused; explicit reauthorization required.");
        }
        ["schedule-rearm-once", id, delay] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            let delay = delay
                .parse()
                .map_err(|_| conclave::Error::Invalid("delay minutes"))?;
            data.rearm_once_schedule(sid, conclave::now_ms(), delay)?;
            store.save(&data)?;
        }
        ["schedule-history", id] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            let schedule = data
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .ok_or(conclave::Error::NotFound)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&schedule.history)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["schedule-delete", id, "confirm-delete"] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            data.delete_schedule(sid)?;
            store.save(&data)?;
        }
        ["schedule-run-now", id] => {
            let sid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("schedule id"))?;
            let schedule = data
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .ok_or(conclave::Error::NotFound)?;
            if schedule.absolute_once.is_some() {
                return Err(conclave::Error::Conflict);
            }
            let account = schedule.target.clone();
            data.active_account_for(&account, RouteUse::Direct)?;
            let secret = data
                .active_account_for(&account, RouteUse::Direct)?
                .cli_credential()
                .filter(|s| !s.trim().is_empty());
            let available = secret.is_some()
                || account.provider == Provider::Hermes
                    && account.base_url.starts_with("http://127.0.0.1:");
            let dispatch =
                store.claim_manual(&mut data, sid, conclave::now_ms(), false, available)?;
            let result = data
                .adapter_for_active(&dispatch.account, RouteUse::Direct)
                .and_then(|adapter| {
                    adapter.send(
                        &dispatch.account,
                        secret.as_ref().map(|s| s.as_str()),
                        std::slice::from_ref(&dispatch.message),
                        dispatch.run,
                        &AtomicBool::new(false),
                    )
                });
            let outcome = complete_cli_scheduled_attempt(
                &store,
                &mut data,
                dispatch,
                result,
                conclave::now_ms(),
                report_cli_challenge_pause,
            )?;
            println!("{sid} {outcome:?}");
        }
        ["schedule-tick", id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let active = data.active_account(aid, RouteUse::Management)?;
            if active.owner() != conclave::room_ownership::RoomOwner::Direct {
                return Ok(());
            }
            let account = active.account().clone();
            let secret = data
                .active_account_for(&account, RouteUse::Direct)?
                .cli_credential()
                .filter(|s| !s.trim().is_empty());
            let available = secret.is_some()
                || account.provider == Provider::Hermes
                    && account.base_url.starts_with("http://127.0.0.1:");
            let now = conclave::now_ms();
            let due: Vec<_> = data
                .schedules
                .iter()
                .filter(|s| s.target.id == aid && s.due(now))
                .map(|s| s.id)
                .collect();
            for sid in due {
                // The preceding exact challenge completion can pause all
                // future work for this account, including this frozen row.
                let now = conclave::now_ms();
                if !data
                    .schedules
                    .iter()
                    .any(|s| s.id == sid && s.target.id == aid && s.due(now))
                {
                    println!("{sid} skipped");
                    continue;
                }
                let Some(dispatch) = store.claim_due(&mut data, sid, now, false, available)? else {
                    println!("{sid} skipped");
                    continue;
                };
                let result = data
                    .adapter_for_active(&dispatch.account, RouteUse::Direct)
                    .and_then(|adapter| {
                        adapter.send(
                            &dispatch.account,
                            secret.as_ref().map(|s| s.as_str()),
                            std::slice::from_ref(&dispatch.message),
                            dispatch.run,
                            &AtomicBool::new(false),
                        )
                    });
                let outcome = complete_cli_scheduled_attempt(
                    &store,
                    &mut data,
                    dispatch,
                    result,
                    conclave::now_ms(),
                    report_cli_challenge_pause,
                )?;
                println!("{sid} {outcome:?}");
            }
        }
        [command @ ("gemweb-list" | "gemweb-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let adapter = data.adapter_for_active(a, RouteUse::Management)?;
            let value = if *command == "gemweb-list" {
                serde_json::to_value(
                    adapter.gemweb_conversations(a, secret.as_ref().map(|s| s.as_str()))?,
                )
            } else {
                serde_json::to_value(
                    adapter.gemweb_history(a, secret.as_ref().map(|s| s.as_str()))?,
                )
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| conclave::Error::Local)?)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["gemweb-select", id, conversation] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            let rows = data
                .adapter_for_active(&a, RouteUse::Direct)?
                .gemweb_conversations(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !rows.iter().any(|r| r.id == *conversation) {
                return Err(conclave::Error::NotFound);
            }
            data.switch_remote(aid, a.gemini_web_conversation.as_deref(), conversation)?;
            data.account_mut(aid)?.gemini_web_conversation = Some((*conversation).into());
            store.save(&data)?;
            println!("Gemini Web conversation selected");
        }
        [command @ ("agy-list" | "agy-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let adapter = data.adapter_for_active(a, RouteUse::Management)?;
            let value = if *command == "agy-list" {
                serde_json::to_value(
                    adapter.agy_conversations(a, secret.as_ref().map(|s| s.as_str()))?,
                )
            } else {
                serde_json::to_value(adapter.agy_history(a, secret.as_ref().map(|s| s.as_str()))?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| conclave::Error::Local)?)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["agy-select", id, conversation] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            let rows = data
                .adapter_for_active(&a, RouteUse::Direct)?
                .agy_conversations(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !rows.iter().any(|r| r.id == *conversation) {
                return Err(conclave::Error::NotFound);
            }
            data.switch_remote(aid, a.antigravity_conversation.as_deref(), conversation)?;
            data.account_mut(aid)?.antigravity_conversation = Some((*conversation).into());
            store.save(&data)?;
            println!("Antigravity conversation selected");
        }
        [command @ ("orca-bots" | "orca-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let c = data.adapter_for_active(a, RouteUse::Management)?;
            let stop = AtomicBool::new(false);
            let value = if *command == "orca-bots" {
                serde_json::to_value(c.orca_bots(a, &stop)?)
            } else {
                serde_json::to_value(c.orca_read(a, &stop)?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| conclave::Error::Local)?)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["orca-chats", id, bot] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let chats = data
                .adapter_for_active(a, RouteUse::Management)?
                .orca_chats(a, bot, &AtomicBool::new(false))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&chats).map_err(|_| conclave::Error::Local)?
            );
        }
        ["orca-select", id, bot, session] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let chats = data.adapter_for_active(&a, RouteUse::Direct)?.orca_chats(
                &a,
                bot,
                &AtomicBool::new(false),
            )?;
            let chat = chats
                .into_iter()
                .find(|c| c.session == *session)
                .ok_or(conclave::Error::NotFound)?;
            data.switch_remote(aid, a.orca_session.as_deref(), &chat.session)?;
            let a = data.account_mut(aid)?;
            a.orca_bot = Some(chat.bot);
            a.orca_session = Some(chat.session);
            store.save(&data)?;
            println!("Orca session selected");
        }
        [command @ ("cue-agents" | "cue-history" | "cue-stop"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let adapter = data.adapter_for_active(a, RouteUse::Management)?;
            if *command == "cue-stop" {
                adapter.cue_stop(a, secret.as_ref().map(|s| s.as_str()))?;
                println!("Cue accepted stop request");
            } else {
                let value = if *command == "cue-agents" {
                    serde_json::to_value(
                        adapter.cue_agents(a, secret.as_ref().map(|s| s.as_str()))?,
                    )
                } else {
                    serde_json::to_value(
                        adapter.cue_history(a, secret.as_ref().map(|s| s.as_str()))?,
                    )
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value.map_err(|_| conclave::Error::Local)?)
                        .map_err(|_| conclave::Error::Local)?
                );
            }
        }
        ["cue-select", id, agent_id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            let agents = data
                .adapter_for_active(&a, RouteUse::Direct)?
                .cue_agents(&a, secret.as_ref().map(|s| s.as_str()))?;
            let agent = agents
                .into_iter()
                .find(|r| r.id == *agent_id)
                .ok_or(conclave::Error::NotFound)?;
            data.switch_remote(aid, a.cue_task.as_deref(), &agent.task)?;
            let a = data.account_mut(aid)?;
            a.cue_agent = Some(agent.id);
            a.cue_task = Some(agent.task);
            store.save(&data)?;
            println!("Cue task selected");
        }
        [command @ ("ds-targets" | "ds-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(aid, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let adapter = data.adapter_for_active(a, RouteUse::Management)?;
            let value = if *command == "ds-targets" {
                serde_json::to_value(adapter.ds_targets(a, secret.as_ref().map(|s| s.as_str()))?)
            } else {
                serde_json::to_value(adapter.ds_history(a, secret.as_ref().map(|s| s.as_str()))?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| conclave::Error::Local)?)
                    .map_err(|_| conclave::Error::Local)?
            );
        }
        ["ds-select", id, key] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data
                .active_account(aid, RouteUse::Direct)?
                .account()
                .clone();
            conclave::dsbot::parse_target(key)?;
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            let targets = data
                .adapter_for_active(&a, RouteUse::Direct)?
                .ds_targets(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !targets
                .iter()
                .any(|t| t.key().ok().as_deref() == Some(*key))
            {
                return Err(conclave::Error::NotFound);
            }
            data.switch_remote(aid, a.ds_target.as_deref(), key)?;
            data.account_mut(aid)?.ds_target = Some((*key).into());
            store.save(&data)?;
            println!("DS Bot target selected");
        }
        ["settings", id, model, temp, system] => {
            let aid = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.account_mut(aid)?.set_generation(model, temp, system)?;
            store.save(&data)?;
            println!("API settings saved");
        }
        ["models", id] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            let a = data.active_account(id, RouteUse::Management)?.account();
            let secret = data
                .active_account_for(a, RouteUse::Management)?
                .cli_credential();
            let models = data
                .adapter_for_active(a, RouteUse::Management)?
                .models(a, secret.as_ref().map(|s| s.as_str()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&models).map_err(|_| conclave::Error::Local)?
            );
        }
        ["search", query] => {
            let result = conclave::search::search(&data, query, 100)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&result).map_err(|_| conclave::Error::Local)?
            );
        }
        ["proxy", id, route] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.account_mut(id)?
                .set_proxy(if *route == "direct" { "" } else { route })?;
            data.reconcile_unsent_routes();
            store.save(&data)?;
            println!("Network route saved");
        }
        ["dot-files-preview", id, root, prompt, files @ ..] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account();
            let (prepared, journal) = prepare_dot_files(a, root, prompt, files)?;
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "account_name":a.name, "endpoint":a.base_url,"proxy":a.proxy,
                "prompt":prompt, "journal":journal,
                "warning":"Raw files (including embedded metadata) will be uploaded only after exact manifest approval"
            })).map_err(|_|conclave::Error::Local)?);
            drop(prepared);
        }
        [
            "dot-send-files" | "send-files",
            id,
            root,
            sha,
            prompt,
            files @ ..,
        ] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            conclave::room_dispatch_fence::require_direct_write_idle(&data, id)?;
            let (prepared, journal) = prepare_dot_files(&a, root, prompt, files)?;
            if *sha != journal.approval_sha256 {
                return Err(conclave::Error::Conflict);
            }
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential()
                .ok_or(conclave::Error::MissingCredential)?;
            if secret.trim().is_empty()
                || secret.len() > 16384
                || secret.chars().any(char::is_control)
            {
                return Err(conclave::Error::Invalid("credential"));
            }
            let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
            let msg = Message::new_dot_file(&a, (*prompt).into(), journal.clone())?;
            let approved = prepared.approve(&a, &msg, &journal.files, true)?;
            store.claim_dot_file_message(&mut data, id, msg.clone())?;
            let report = approved.send_report(
                worker.pin.account(),
                &msg,
                Some(worker.secret.as_str()),
                &worker.cancel,
            );
            let result = worker.finish_file(&store, &mut data, &msg, report);
            if result.is_err()
                && let Some(diagnostic) = data
                    .messages(id)
                    .iter()
                    .find(|m| m.id == msg.id)
                    .and_then(|m| m.dot_file_upload.as_ref())
                    .and_then(|j| j.last_failure.as_ref())
            {
                eprintln!("{}", diagnostic.label());
            }
            match result? {
                SendOutcome::Accepted {
                    remote_id: Some(remote_id),
                } => println!(
                    "{}",
                    serde_json::json!({"status":"accepted","remote_id":remote_id})
                ),
                _ => return Err(conclave::Error::Protocol),
            }
        }
        ["send-image", id, root, file, sha, prompt] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            if !conclave::attachment::supported(a.provider) {
                return Err(conclave::Error::Unsupported);
            }
            if a.provider == Provider::Dot {
                conclave::room_dispatch_fence::require_direct_write_idle(&data, id)?;
            }
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential()
                .filter(|s| !s.trim().is_empty())
                .ok_or(conclave::Error::MissingCredential)?;
            let scope = conclave::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
            let image = conclave::attachment::PreparedImage::open(
                &scope,
                std::path::Path::new(file),
                true,
            )?;
            let approval = image.approve(sha)?;
            if a.provider == Provider::Dot {
                let worker = CliDotWorker::capture(&data, id, secret.as_str())?;
                let adapter = worker.pin.adapter()?;
                let message =
                    Message::new_dot_image(&a, (*prompt).into(), image.receipt().clone())?;
                let mid = message.id;
                store.claim_dot_image_message(&mut data, id, message.clone())?;
                let result = adapter.send_image(
                    worker.pin.account(),
                    Some(worker.secret.as_str()),
                    std::slice::from_ref(&message),
                    approval,
                    mid,
                    &worker.cancel,
                );
                match worker.finish_image(&store, &mut data, &message, result)? {
                    SendOutcome::Accepted {
                        remote_id: Some(remote_id),
                    } => println!(
                        "{}",
                        serde_json::json!({"status":"accepted","remote_id":remote_id})
                    ),
                    _ => return Err(conclave::Error::Protocol),
                }
                return Ok(());
            }
            let adapter = data.adapter_for_active(&a, RouteUse::Direct)?;
            let mut msg = Message::new(Role::User, (*prompt).into(), None, Delivery::Sending)?;
            msg.image = Some(image.receipt().clone());
            let mid = data.append(id, msg)?;
            store.save(&data)?;
            match adapter.send_image(
                &a,
                Some(secret.as_str()),
                data.messages(id),
                approval,
                mid,
                &AtomicBool::new(false),
            ) {
                Ok(SendOutcome::Reply(text)) => {
                    data.transition(id, mid, Delivery::Accepted)?;
                    data.append(
                        id,
                        Message::new(Role::Assistant, text.clone(), Some(id), Delivery::Accepted)?,
                    )?;
                    store.save(&data)?;
                    println!("{text}");
                }
                Ok(SendOutcome::Accepted { .. }) => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(conclave::Error::Protocol);
                }
                Err(e) => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(e);
                }
            }
        }
        ["send", id, text] => {
            let id = Uuid::parse_str(id).map_err(|_| conclave::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.active_account(id, RouteUse::Direct)?.account().clone();
            if a.provider == Provider::Dot {
                let secret = data
                    .active_account_for(&a, RouteUse::Direct)?
                    .cli_credential();
                let remote_id = send_cli_dot_text(
                    &store,
                    &mut data,
                    id,
                    secret.as_deref().map(String::as_str),
                    text,
                    |pin, secret, expected, cancel| {
                        pin.adapter()?.send(
                            pin.account(),
                            Some(secret),
                            std::slice::from_ref(expected),
                            expected.id,
                            cancel,
                        )
                    },
                )?;
                println!(
                    "{}",
                    serde_json::json!({"status":"accepted","remote_id":remote_id})
                );
                return Ok(());
            }
            let adapter = data.adapter_for_active(&a, RouteUse::Direct)?;
            let msg = Message::new(Role::User, (*text).into(), None, Delivery::Pending)?;
            let mid = data.append(id, msg)?;
            data.transition(id, mid, Delivery::Sending)?;
            store.save(&data)?;
            let secret = data
                .active_account_for(&a, RouteUse::Direct)?
                .cli_credential();
            match adapter.send(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                data.messages(id),
                mid,
                &AtomicBool::new(false),
            ) {
                Ok(SendOutcome::Reply(text)) => {
                    data.transition(id, mid, Delivery::Accepted)?;
                    data.append(
                        id,
                        Message::new(Role::Assistant, text.clone(), Some(id), Delivery::Accepted)?,
                    )?;
                    store.save(&data)?;
                    println!("{text}");
                }
                Ok(SendOutcome::Accepted { remote_id }) => {
                    data.transition(id, mid, Delivery::Accepted)?;
                    store.save(&data)?;
                    println!(
                        "{}",
                        serde_json::json!({"status":"accepted","remote_id":remote_id})
                    );
                }
                Err(e) => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(e);
                }
            }
        }
        _ => return Err(conclave::Error::Invalid("arguments; use --help")),
    }
    Ok(())
}

/// A single synchronous Dot worker, captured before its exact operation
/// or Direct local claim. No credential or lease is persisted.
struct CliDotWorker {
    credentials: conclave::Credentials,
    pin: conclave::active_route::WorkerRoutePin,
    secret: zeroize::Zeroizing<String>,
    cancel: std::sync::Arc<AtomicBool>,
    leases: std::collections::BTreeMap<Uuid, std::sync::Arc<AtomicBool>>,
}

impl CliDotWorker {
    fn capture(state: &conclave::Snapshot, id: Uuid, secret: &str) -> conclave::Result<Self> {
        Self::capture_for(state, id, RouteUse::Direct, secret)
    }

    /// Account-level Management already permits an exact current group
    /// owner. Never turn that ownership into a private Direct route.
    fn capture_management(state: &conclave::Snapshot, id: Uuid) -> conclave::Result<Self> {
        let active = state.active_account(id, RouteUse::Management)?;
        if active.account().provider != Provider::Dot {
            return Err(conclave::Error::Unsupported);
        }
        let secret = active
            .cli_credential()
            .ok_or(conclave::Error::MissingCredential)?;
        Self::capture_for(state, id, RouteUse::Management, secret.as_str())
    }

    fn capture_for(
        state: &conclave::Snapshot,
        id: Uuid,
        purpose: RouteUse,
        secret: &str,
    ) -> conclave::Result<Self> {
        use conclave::{Credentials, Error, active_route::WorkerRoutePin};
        if !matches!(purpose, RouteUse::Direct | RouteUse::Management) {
            return Err(Error::Conflict);
        }
        if secret.trim().is_empty() {
            return Err(Error::MissingCredential);
        }
        if secret.trim() != secret {
            return Err(Error::Invalid("credential"));
        }
        let mut credentials = Credentials::default();
        credentials.set(id, secret.to_owned())?;
        let pin = WorkerRoutePin::capture(state, &credentials, id, purpose)?;
        if pin.account().provider != Provider::Dot {
            return Err(Error::Conflict);
        }
        let secret = pin
            .credential(state, &credentials)?
            .ok_or(Error::MissingCredential)?;
        let cancel = pin.cancellation();
        let leases = std::collections::BTreeMap::from([(id, cancel.clone())]);
        Ok(Self {
            credentials,
            pin,
            secret,
            cancel,
            leases,
        })
    }

    fn require_current(&self, state: &conclave::Snapshot) -> conclave::Result<()> {
        let lease = self.leases.get(&self.pin.account().id);
        if !lease.is_some_and(|registered| std::sync::Arc::ptr_eq(registered, &self.cancel)) {
            return Err(conclave::Error::Conflict);
        }
        self.pin
            .require_current_callback(state, &self.credentials, lease)
    }

    /// Only an actual typed first-party challenge can pause this account's
    /// future schedules. Preserve every original result (including the
    /// challenge itself if its durable local pause fails).
    fn finish_passive<T>(
        &self,
        store: &Store,
        state: &mut conclave::Snapshot,
        result: conclave::Result<T>,
    ) -> conclave::Result<T> {
        if let Err(error @ conclave::Error::DotChallenge) = &result {
            let lease = self.leases.get(&self.pin.account().id);
            let completion = if lease
                .is_some_and(|registered| std::sync::Arc::ptr_eq(registered, &self.cancel))
            {
                store.pause_dot_challenge_schedules(
                    state,
                    &self.credentials,
                    &self.pin,
                    lease,
                    error,
                )
            } else {
                Err(conclave::Error::Conflict)
            };
            report_cli_passive_pause(completion);
        }
        result
    }

    /// The already reviewed Fast plan must still match its original
    /// account, lifecycle and history-deletion witness on a challenge.
    fn finish_fast_memory_collect<T>(
        &self,
        store: &Store,
        state: &mut conclave::Snapshot,
        plan: &conclave::dot_memory_snapshot::FastMemoryPlan,
        result: conclave::Result<T>,
    ) -> conclave::Result<T> {
        if matches!(&result, Err(conclave::Error::DotChallenge))
            && !plan.matches(state, self.pin.account().id)
        {
            report_cli_challenge_pause(false);
            return result;
        }
        self.finish_passive(store, state, result)
    }

    fn finish_file(
        self,
        store: &Store,
        state: &mut conclave::Snapshot,
        expected: &Message,
        report: conclave::dot_upload::FileSendReport,
    ) -> conclave::Result<SendOutcome> {
        let id = self.pin.account().id;
        let lease = self.leases.get(&id);
        if report.reported_dot_challenge_for(expected) {
            let completion = store.finish_dot_file_challenge(
                state,
                &self.credentials,
                &self.pin,
                lease,
                expected,
                &report,
            );
            report_cli_challenge_pause(completion.is_ok());
            completion?;
            return report.into_result();
        }
        self.pin
            .require_current_callback(state, &self.credentials, lease)?;
        store.finish_dot_file_report(state, id, expected, report)
    }

    fn finish_image(
        self,
        store: &Store,
        state: &mut conclave::Snapshot,
        expected: &Message,
        result: conclave::Result<SendOutcome>,
    ) -> conclave::Result<SendOutcome> {
        let id = self.pin.account().id;
        let lease = self.leases.get(&id);
        if matches!(&result, Err(conclave::Error::DotChallenge)) {
            let completion = store.finish_dot_image_challenge(
                state,
                &self.credentials,
                &self.pin,
                lease,
                expected,
                &result,
            );
            report_cli_challenge_pause(completion.is_ok());
            completion?;
            return result;
        }
        self.pin
            .require_current_callback(state, &self.credentials, lease)?;
        store.finish_dot_image_message(state, id, expected, result)
    }
}

/// Retain the exact old TTY token semantics and prompt. The production
/// caller checks both terminals before constructing a worker.
fn exact_cli_review_confirmation(
    token: &str,
    mut input: impl std::io::BufRead,
    mut output: impl std::io::Write,
) -> conclave::Result<()> {
    write!(output, "Type {token} to approve exactly one request: ")
        .map_err(|_| conclave::Error::Local)?;
    output.flush().map_err(|_| conclave::Error::Local)?;
    let mut confirm = String::new();
    input
        .read_line(&mut confirm)
        .map_err(|_| conclave::Error::Local)?;
    if confirm.trim() != token {
        return Err(conclave::Error::Cancelled);
    }
    Ok(())
}

/// Existing interactive preview and explicit token approval remain separate.
/// The same original worker/credential owns both operations. A preview
/// marker cannot reach confirmation; a mutation marker remains unconfirmed
/// (the operation's existing diagnostic) with an exact local pause.
fn execute_cli_interactive_management_change<P, T>(
    store: &Store,
    state: &mut conclave::Snapshot,
    worker: &CliDotWorker,
    preview: impl FnOnce() -> conclave::Result<P>,
    review: impl FnOnce(&conclave::Snapshot, &P) -> conclave::Result<()>,
    apply: impl FnOnce(P) -> conclave::Result<T>,
) -> conclave::Result<T> {
    worker.require_current(state)?;
    let draft = worker.finish_passive(store, state, preview())?;
    review(state, &draft)?;
    worker.require_current(state)?;
    worker.finish_passive(store, state, apply(draft))
}

/// One explicitly reviewed mutation for the known current local account.
/// The actual core operation retains its exact existing review and wire
/// semantics; a challenge does not establish whether a remote write occurred.
fn execute_cli_management_mutation<T>(
    store: &Store,
    state: &mut conclave::Snapshot,
    worker: &CliDotWorker,
    mutate: impl FnOnce() -> conclave::Result<T>,
) -> conclave::Result<T> {
    worker.require_current(state)?;
    let result = mutate();
    if matches!(&result, Err(conclave::Error::DotChallenge)) {
        eprintln!(
            "Remote change unconfirmed. Read the exact target before another manual change. No retry."
        );
    }
    worker.finish_passive(store, state, result)
}

/// Runtime and Goal preserve the original exact user review of the prior
/// state. A first read error cannot advance to the approved mutation.
fn execute_cli_reviewed_management_change<P, T>(
    store: &Store,
    state: &mut conclave::Snapshot,
    worker: &CliDotWorker,
    read: impl FnOnce() -> conclave::Result<P>,
    mutate: impl FnOnce(P) -> conclave::Result<T>,
) -> conclave::Result<T> {
    worker.require_current(state)?;
    let prior = worker.finish_passive(store, state, read())?;
    execute_cli_management_mutation(store, state, worker, || mutate(prior))
}

/// Library download is one explicit two-step workflow under the same
/// Management worker. A rejected roster (including a reported challenge)
/// is never followed by file lookup/download or any alternate route.
fn execute_cli_library_download<R, T>(
    store: &Store,
    state: &mut conclave::Snapshot,
    worker: &CliDotWorker,
    roster: impl FnOnce() -> conclave::Result<R>,
    fetch: impl FnOnce(R) -> conclave::Result<T>,
) -> conclave::Result<T> {
    worker.require_current(state)?;
    let roster = worker.finish_passive(store, state, roster())?;
    worker.require_current(state)?;
    worker.finish_passive(store, state, fetch(roster))
}

/// No replacement pin: a verified collection owns its exact original
/// account/credential/deletion witness and cancellation lease.
fn finish_verified_memory_collect<T>(
    store: &Store,
    state: &mut conclave::Snapshot,
    credentials: &conclave::Credentials,
    plan: &conclave::dot_memory_snapshot::VerifiedFastMemoryPlan,
    lease: Option<&std::sync::Arc<AtomicBool>>,
    result: conclave::Result<T>,
) -> conclave::Result<T> {
    if let Err(error @ conclave::Error::DotChallenge) = &result {
        let pin = plan.worker_pin();
        let completion = if plan.matches(state, credentials, pin.account().id) {
            store.pause_dot_challenge_schedules(state, credentials, pin, lease, error)
        } else {
            Err(conclave::Error::Conflict)
        };
        report_cli_passive_pause(completion);
    }
    result
}

fn report_cli_passive_pause(completion: conclave::Result<usize>) {
    match completion {
        Ok(0) => eprintln!(
            "Dot challenge reported; this account has no enabled future schedules. No retry."
        ),
        completion => report_cli_challenge_pause(completion.is_ok()),
    }
}

/// The synchronous schedule still owns its exact original claimed route.
/// Report a real marker even if local persistence fails before stdout or
/// another frozen due-row decision; never announce a stale pause as saved.
fn complete_cli_scheduled_attempt(
    store: &Store,
    state: &mut conclave::Snapshot,
    dispatch: conclave::schedule::Dispatch,
    result: conclave::Result<SendOutcome>,
    now: u64,
    report: impl FnOnce(bool),
) -> conclave::Result<conclave::schedule::Outcome> {
    let marker = dispatch.account.provider == Provider::Dot
        && matches!(&result, Err(conclave::Error::DotChallenge));
    let account = dispatch.account.id;
    let current = marker
        && state
            .schedules
            .iter()
            .any(|schedule| schedule.id == dispatch.schedule && schedule.calendar_available())
        && state
            .active_account_for(&dispatch.account, RouteUse::Direct)
            .is_ok();
    let completion = store.complete_cli_schedule_dispatch(state, dispatch, result, now);
    if marker {
        let paused = current
            && completion.is_ok()
            && !state.schedules.iter().any(|schedule| {
                schedule.target.id == account
                    && schedule.target.provider == Provider::Dot
                    && schedule.next_at_ms.is_some()
            });
        report(paused);
    }
    completion
}

fn report_cli_challenge_pause(committed: bool) {
    if committed {
        eprintln!(
            "Dot challenge reported; future enabled schedules for this account were paused. No retry."
        );
    } else {
        eprintln!(
            "Dot challenge reported; schedule pause not saved. Manually pause this account's enabled schedules before running scheduled work. Complete verification on the official ChatGPT site if requested. No retry."
        );
    }
}

/// Synchronous CLI owns the locked workspace and one session-only worker.
/// The supplied operation is invoked once, only after the exact claim saves.
fn send_cli_dot_text(
    store: &Store,
    state: &mut conclave::Snapshot,
    id: Uuid,
    secret: Option<&str>,
    text: &str,
    send: impl FnOnce(
        &conclave::active_route::WorkerRoutePin,
        &str,
        &Message,
        &AtomicBool,
    ) -> conclave::Result<SendOutcome>,
) -> conclave::Result<String> {
    use conclave::{Credentials, Error, active_route::WorkerRoutePin};
    let secret = secret
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::MissingCredential)?;
    // Credentials normalizes whitespace. Never silently send a different
    // credential from the explicit CLI input.
    if secret.trim() != secret {
        return Err(Error::Invalid("credential"));
    }
    let mut credentials = Credentials::default();
    credentials.set(id, secret.to_owned())?;
    let pin = WorkerRoutePin::capture(state, &credentials, id, RouteUse::Direct)?;
    if pin.account().provider != Provider::Dot {
        return Err(Error::Conflict);
    }
    let secret = pin
        .credential(state, &credentials)?
        .ok_or(Error::MissingCredential)?;
    let cancel = pin.cancellation();
    let mut leases = std::collections::BTreeMap::from([(id, cancel.clone())]);
    let message = Message::new(Role::User, text.into(), None, Delivery::Sending)?;
    store.claim_dot_text_message(state, id, message.clone())?;
    let result = send(&pin, secret.as_str(), &message, &cancel);
    let completion = store.finish_dot_text_message_ref(
        state,
        &credentials,
        &mut leases,
        &pin,
        &message,
        &result,
    );
    if matches!(&result, Err(Error::DotChallenge)) {
        if completion
            .as_ref()
            .is_ok_and(|report| report.challenge_account == Some(id))
        {
            eprintln!(
                "Dot challenge reported; future enabled schedules for this account were paused. No retry."
            );
        } else {
            eprintln!(
                "Dot challenge reported; schedule pause not saved. Manually pause this account's enabled schedules before running scheduled work. Complete verification on the official ChatGPT site if requested. No retry."
            );
        }
    }
    let report = completion?;
    match result {
        Ok(SendOutcome::Accepted {
            remote_id: Some(remote),
        }) if report.delivery == Delivery::Accepted => Ok(remote),
        Ok(_) => Err(Error::Protocol),
        Err(error) => Err(error),
    }
}

fn prepare_dot_files(
    account: &Account,
    root: &str,
    prompt: &str,
    files: &[&str],
) -> conclave::Result<(
    conclave::dot_upload::PreparedFiles,
    conclave::DotFileJournal,
)> {
    if prompt.len() > conclave::MAX_TEXT
        || files.is_empty()
        || !files.len().is_multiple_of(3)
        || files.len() / 3 > conclave::dot_upload::MAX_FILES
    {
        return Err(conclave::Error::Invalid(
            "provide optional caption (empty argument for files only) and 1-8 file/name/MIME triples",
        ));
    }
    let selections: Vec<_> = files
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| conclave::dot_upload::FileSelection {
            path: std::path::Path::new(f[0]),
            name: f[1],
            mime_type: f[2],
        })
        .collect();
    let scope = conclave::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
    let prepared = conclave::dot_upload::PreparedFiles::open(&scope, account, &selections, true)?;
    let journal = conclave::DotFileJournal::new(account, prompt, prepared.receipts())?;
    Ok((prepared, journal))
}

#[cfg(test)]
mod direct_dot_cli_tests {
    use super::*;
    use conclave::{Error, Snapshot, schedule::Schedule};

    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Uuid, Uuid, Uuid) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut account =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-cli-profile".into());
        account.remote_room = Some("fixture-cli-room".into());
        account.dot_account_id = Some("fixture-cli-workspace".into());
        let mut other = account.clone();
        other.id = Uuid::new_v4();
        other.remote_room = Some("fixture-cli-other-room".into());
        let id = account.id;
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        state.add_account(other.clone()).unwrap();
        let first = state
            .add_schedule(
                Schedule::new(account, "fixture-first", "prompt", 0, 1, Some(10)).unwrap(),
            )
            .unwrap();
        let second = state
            .add_schedule(Schedule::new(other, "fixture-other", "prompt", 0, 1, Some(10)).unwrap())
            .unwrap();
        store.save(&state).unwrap();
        (dir, store, state, id, first, second)
    }

    #[test]
    fn cli_dot_text_exact_one_claim_and_current_challenge_pauses_only_its_local_account() {
        for mode in [
            "challenge",
            "403",
            "transport",
            "accepted",
            "invalid-receipt",
            "reply",
        ] {
            let (dir, store, mut state, id, first, other) = fixture();
            let mut calls = 0;
            let result = send_cli_dot_text(
                &store,
                &mut state,
                id,
                Some("synthetic-cli-token"),
                "literal",
                |pin, secret, message, cancel| {
                    calls += 1;
                    assert_eq!(pin.account().id, id);
                    assert_eq!(secret, "synthetic-cli-token");
                    assert_eq!(message.text, "literal");
                    assert_eq!(message.delivery, Delivery::Sending);
                    assert!(!cancel.load(std::sync::atomic::Ordering::Acquire));
                    let raw = std::fs::read(dir.path().join("workspace.json")).unwrap();
                    let disk: Snapshot = serde_json::from_slice(&raw).unwrap();
                    assert_eq!(disk.messages(id), std::slice::from_ref(message));
                    assert!(
                        !String::from_utf8(raw)
                            .unwrap()
                            .contains("synthetic-cli-token")
                    );
                    match mode {
                        "challenge" => Err(Error::DotChallenge),
                        "403" => Err(Error::Http(403)),
                        "transport" => Err(Error::Transport),
                        "accepted" => Ok(SendOutcome::Accepted {
                            remote_id: Some("fixture-remote".into()),
                        }),
                        "invalid-receipt" => Ok(SendOutcome::Accepted { remote_id: None }),
                        "reply" => Ok(SendOutcome::Reply("untrusted reply".into())),
                        _ => unreachable!(),
                    }
                },
            );
            assert_eq!(calls, 1);
            match mode {
                "challenge" => assert!(matches!(result, Err(Error::DotChallenge))),
                "403" => assert!(matches!(result, Err(Error::Http(403)))),
                "transport" => assert!(matches!(result, Err(Error::Transport))),
                "accepted" => assert_eq!(result.unwrap(), "fixture-remote"),
                _ => assert!(matches!(result, Err(Error::Protocol))),
            }
            let current = store.load().unwrap();
            assert_eq!(current.messages(id).len(), 1);
            assert_eq!(
                current.messages(id)[0].delivery,
                if mode == "accepted" {
                    Delivery::Accepted
                } else {
                    Delivery::Unknown
                }
            );
            assert_eq!(
                current.messages(id)[0].remote_id.as_deref(),
                (mode == "accepted").then_some("fixture-remote")
            );
            assert_eq!(
                current
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some(),
                mode != "challenge"
            );
            assert!(
                current
                    .schedules
                    .iter()
                    .find(|s| s.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
    }

    #[test]
    fn cli_dot_text_invalid_or_missing_credential_never_claims_or_dispatches() {
        let (dir, store, mut state, id, _, _) = fixture();
        let bytes = std::fs::read(dir.path().join("workspace.json")).unwrap();
        for secret in [None, Some(""), Some(" "), Some(" extra"), Some("token\n")] {
            let result =
                send_cli_dot_text(&store, &mut state, id, secret, "literal", |_, _, _, _| {
                    panic!("must not dispatch")
                });
            assert!(matches!(
                result,
                Err(Error::MissingCredential | Error::Invalid(_))
            ));
            assert_eq!(
                std::fs::read(dir.path().join("workspace.json")).unwrap(),
                bytes
            );
            assert!(state.messages(id).is_empty());
        }
    }

    #[test]
    fn cli_dot_challenge_stale_prior_cannot_claim_durable_pause() {
        let (dir, store, mut state, id, first, _) = fixture();
        let path = dir.path().join("workspace.json");
        let mut changed_bytes = Vec::new();
        let result = send_cli_dot_text(
            &store,
            &mut state,
            id,
            Some("synthetic-cli-token"),
            "literal",
            |_, _, message, _| {
                // Simulate a conflicting external write despite the CLI's lock.
                let mut disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(disk.messages(id), std::slice::from_ref(message));
                disk.schedules
                    .iter_mut()
                    .find(|s| s.id == first)
                    .unwrap()
                    .name = "changed fixture".into();
                changed_bytes = serde_json::to_vec(&disk).unwrap();
                std::fs::write(&path, &changed_bytes).unwrap();
                Err(Error::DotChallenge)
            },
        );
        assert!(matches!(result, Err(Error::Conflict)));
        assert_eq!(std::fs::read(&path).unwrap(), changed_bytes);
        let disk: Snapshot = serde_json::from_slice(&changed_bytes).unwrap();
        assert_eq!(disk.messages(id)[0].delivery, Delivery::Sending);
        assert!(
            disk.schedules
                .iter()
                .find(|s| s.id == first)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }

    #[test]
    fn cli_dot_image_challenge_atomic_unknown_and_exact_same_account_pause() {
        for mode in ["challenge", "generic-403", "accepted", "stale-disk"] {
            let (_dir, store, mut state, id, first, other) = fixture();
            let worker = CliDotWorker::capture(&state, id, "synthetic-cli-token").unwrap();
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3]))
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            let image = conclave::attachment::PreparedImage::decode(bytes.get_ref()).unwrap();
            let message = Message::new_dot_image(
                worker.pin.account(),
                "caption".into(),
                image.receipt().clone(),
            )
            .unwrap();
            store
                .claim_dot_image_message(&mut state, id, message.clone())
                .unwrap();
            if mode == "stale-disk" {
                let mut disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                disk.schedules
                    .iter_mut()
                    .find(|s| s.id == first)
                    .unwrap()
                    .name = "changed fixture".into();
                std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
            }
            let prior = std::fs::read(store.path()).unwrap();
            let result = worker.finish_image(
                &store,
                &mut state,
                &message,
                match mode {
                    "generic-403" => Err(Error::Http(403)),
                    "accepted" => Ok(SendOutcome::Accepted {
                        remote_id: Some("fixture-image-accepted".into()),
                    }),
                    _ => Err(Error::DotChallenge),
                },
            );
            match mode {
                "challenge" => assert!(matches!(result, Err(Error::DotChallenge))),
                "generic-403" => assert!(matches!(result, Err(Error::Http(403)))),
                "accepted" => assert!(
                    matches!(result, Ok(SendOutcome::Accepted { remote_id: Some(ref id) }) if id == "fixture-image-accepted")
                ),
                "stale-disk" => {
                    assert!(matches!(result, Err(Error::Conflict)));
                    assert_eq!(std::fs::read(store.path()).unwrap(), prior);
                }
                _ => unreachable!(),
            }
            let raw = std::fs::read(store.path()).unwrap();
            let durable: Snapshot = serde_json::from_slice(&raw).unwrap();
            assert_eq!(
                durable.messages(id)[0].delivery,
                match mode {
                    "accepted" => Delivery::Accepted,
                    "stale-disk" => Delivery::Sending,
                    _ => Delivery::Unknown,
                }
            );
            assert_eq!(
                durable
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some(),
                mode != "challenge"
            );
            assert!(
                durable
                    .schedules
                    .iter()
                    .find(|s| s.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
            assert!(
                !String::from_utf8(raw)
                    .unwrap()
                    .contains("synthetic-cli-token")
            );
        }
    }

    #[test]
    fn direct_passive_cli_challenge_retains_typed_result_and_exact_local_pause() {
        for case in [
            "current",
            "generic403",
            "transport",
            "success",
            "zero",
            "stale-disk",
            "zero-stale",
            "foreign-lease",
            "foreign-cancel",
            "cancelled",
            "credential",
            "route",
        ] {
            let (dir, store, mut state, id, first, other) = fixture();
            let mut observed = Message::new(
                Role::Assistant,
                "fixture observed history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            observed.remote_id = Some("fixture-remote-history".into());
            state.append(id, observed.clone()).unwrap();
            if case.starts_with("zero") {
                state.pause_schedule(first).unwrap();
            }
            store.save(&state).unwrap();
            let mut worker =
                CliDotWorker::capture(&state, id, "synthetic-cli-passive-token").unwrap();
            let _history_credential = conclave::dot_history_cursor::HistoryCredential::capture(
                &state,
                &worker.credentials,
                id,
                RouteUse::Direct,
            )
            .unwrap();
            let destination = dir.path().join("fixture-destination.bin");
            let _pinned = conclave::export::PinnedOutput::prepare(&destination).unwrap();
            let before = std::fs::read(store.path()).unwrap();
            let mut changed_bytes = Vec::new();
            match case {
                "foreign-lease" => {
                    worker
                        .leases
                        .insert(id, std::sync::Arc::new(AtomicBool::new(false)));
                }
                "foreign-cancel" => worker.cancel = std::sync::Arc::new(AtomicBool::new(false)),
                "cancelled" => worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Release),
                "credential" => worker
                    .credentials
                    .set(id, "fixture-replacement-token".into())
                    .unwrap(),
                "route" => {
                    state.account_mut(id).unwrap().remote_room = Some("fixture-changed-room".into())
                }
                "stale-disk" | "zero-stale" => {
                    let mut disk: Snapshot = serde_json::from_slice(&before).unwrap();
                    disk.schedules
                        .iter_mut()
                        .find(|s| s.id == first)
                        .unwrap()
                        .name = "external fixture".into();
                    changed_bytes = serde_json::to_vec(&disk).unwrap();
                    std::fs::write(store.path(), &changed_bytes).unwrap();
                }
                _ => {}
            }
            let result = worker.finish_passive(
                &store,
                &mut state,
                match case {
                    "generic403" => Err(Error::Http(403)),
                    "transport" => Err(Error::Transport),
                    "success" => Ok(b"literal fixture result".to_vec()),
                    _ => Err(Error::DotChallenge),
                },
            );
            match case {
                "generic403" => assert!(matches!(result, Err(Error::Http(403)))),
                "transport" => assert!(matches!(result, Err(Error::Transport))),
                "success" => assert_eq!(result.unwrap(), b"literal fixture result"),
                _ => assert!(matches!(result, Err(Error::DotChallenge))),
            }
            let bytes = std::fs::read(store.path()).unwrap();
            if matches!(case, "stale-disk" | "zero-stale") {
                assert_eq!(bytes, changed_bytes);
            } else if case != "current" {
                assert_eq!(bytes, before, "{case}");
            }
            let disk: Snapshot = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(disk.messages(id), std::slice::from_ref(&observed));
            assert_eq!(
                disk.schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some(),
                !matches!(case, "current" | "zero" | "zero-stale")
            );
            assert!(
                disk.schedules
                    .iter()
                    .find(|s| s.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
            assert!(disk.native_journal.is_empty());
            assert!(!destination.exists());
            assert!(
                !String::from_utf8(bytes)
                    .unwrap()
                    .contains("synthetic-cli-passive-token")
            );
        }
    }

    #[test]
    fn direct_passive_cli_marker_can_commit_exact_initial_recovery_without_new_delivery() {
        let (dir, store, mut state, id, first, _) = fixture();
        let expected = Message::new(
            Role::User,
            "previous literal".into(),
            None,
            Delivery::Sending,
        )
        .unwrap();
        store
            .claim_dot_text_message(&mut state, id, expected.clone())
            .unwrap();
        drop(store);
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = store.load().unwrap();
        assert_eq!(state.messages(id)[0].delivery, Delivery::Unknown);
        let worker = CliDotWorker::capture(&state, id, "synthetic-cli-passive-token").unwrap();
        let result: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::DotChallenge));
        assert!(matches!(result, Err(Error::DotChallenge)));
        let disk: Snapshot = serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        let mut unknown = expected;
        unknown.delivery = Delivery::Unknown;
        assert_eq!(disk.messages(id), std::slice::from_ref(&unknown));
        assert!(
            disk.schedules
                .iter()
                .find(|s| s.id == first)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(disk.native_journal.is_empty());
    }

    #[test]
    fn management_cli_read_marker_pauses_only_its_current_direct_account() {
        let (_dir, store, mut state, id, first, other) = fixture();
        let worker = CliDotWorker::capture_for(
            &state,
            id,
            RouteUse::Management,
            "synthetic-management-token",
        )
        .unwrap();
        let prior = std::fs::read(store.path()).unwrap();
        let ordinary: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::Http(403)));
        assert!(matches!(ordinary, Err(Error::Http(403))));
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        let success = worker.finish_passive(&store, &mut state, Ok("exact observed payload"));
        assert_eq!(success.unwrap(), "exact observed payload");
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        let challenge: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::DotChallenge));
        assert!(matches!(challenge, Err(Error::DotChallenge)));
        let bytes = std::fs::read(store.path()).unwrap();
        let disk: Snapshot = serde_json::from_slice(&bytes).unwrap();
        assert!(
            disk.schedules
                .iter()
                .find(|s| s.id == first)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(
            disk.schedules
                .iter()
                .find(|s| s.id == other)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert!(disk.native_journal.is_empty());
        assert!(disk.messages(id).is_empty());
        assert!(
            !String::from_utf8(bytes)
                .unwrap()
                .contains("synthetic-management-token")
        );
    }

    #[test]
    fn management_cli_group_owner_and_epoch_are_exact_without_direct_access() {
        use conclave::room_ownership::RoomOwner;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "fixture group member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-group-member-profile".into());
        account.remote_room = Some("fixture-group-member-room".into());
        let id = account.id;
        let mut other = account.clone();
        other.id = Uuid::new_v4();
        other.remote_profile = Some("fixture-independent-profile".into());
        other.remote_room = Some("fixture-independent-room".into());
        state.add_account(account.clone()).unwrap();
        state.add_account(other.clone()).unwrap();
        let first = state
            .add_schedule(Schedule::new(account, "first", "prompt", 0, 1, Some(10)).unwrap())
            .unwrap();
        let second = state
            .add_schedule(Schedule::new(other, "second", "prompt", 0, 1, Some(10)).unwrap())
            .unwrap();
        state.pause_schedule(first).unwrap();
        let room = state
            .create_owned_room("fixture group", vec![id], conclave::RoomMode::Manual)
            .unwrap();
        store.save(&state).unwrap();
        assert_eq!(state.room_owner(id).unwrap(), RoomOwner::Group(room));
        let old_epoch = state
            .rooms
            .iter()
            .find(|r| r.id == room)
            .unwrap()
            .member_epoch(id)
            .unwrap();
        assert!(CliDotWorker::capture(&state, id, "synthetic-management-token").is_err());
        assert!(
            CliDotWorker::capture_for(
                &state,
                id,
                RouteUse::Group(room),
                "synthetic-management-token"
            )
            .is_err()
        );
        let worker = CliDotWorker::capture_for(
            &state,
            id,
            RouteUse::Management,
            "synthetic-management-token",
        )
        .unwrap();
        assert!(
            worker
                .pin
                .require_current_callback(&state, &worker.credentials, worker.leases.get(&id))
                .is_ok()
        );
        let prior = std::fs::read(store.path()).unwrap();
        let challenge: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::DotChallenge));
        assert!(matches!(challenge, Err(Error::DotChallenge)));
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        assert_eq!(state.room_owner(id).unwrap(), RoomOwner::Group(room));

        state.remove_owned_member(room, id).unwrap();
        state.resume_schedule(first, 100).unwrap();
        store.save(&state).unwrap();
        assert_eq!(state.room_owner(id).unwrap(), RoomOwner::Direct);
        assert!(
            worker
                .pin
                .require_current_callback(&state, &worker.credentials, worker.leases.get(&id))
                .is_err()
        );
        let prior = std::fs::read(store.path()).unwrap();
        let challenge: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::DotChallenge));
        assert!(matches!(challenge, Err(Error::DotChallenge)));
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == first)
                .unwrap()
                .next_at_ms
                .is_some()
        );

        state.pause_schedule(first).unwrap();
        state.add_owned_member(room, id).unwrap();
        store.save(&state).unwrap();
        assert_eq!(state.room_owner(id).unwrap(), RoomOwner::Group(room));
        assert_ne!(
            state
                .rooms
                .iter()
                .find(|r| r.id == room)
                .unwrap()
                .member_epoch(id)
                .unwrap(),
            old_epoch
        );
        assert!(
            worker
                .pin
                .require_current_callback(&state, &worker.credentials, worker.leases.get(&id))
                .is_err()
        );
        let prior = std::fs::read(store.path()).unwrap();
        let challenge: conclave::Result<()> =
            worker.finish_passive(&store, &mut state, Err(Error::DotChallenge));
        assert!(matches!(challenge, Err(Error::DotChallenge)));
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == second)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert!(CliDotWorker::capture(&state, id, "synthetic-management-token").is_err());
        assert!(state.messages(id).is_empty());
        assert!(state.native_journal.is_empty());
    }

    #[test]
    fn management_library_download_first_failure_aborts_second_and_pause_is_exact() {
        for case in [
            "first-challenge",
            "first-generic403",
            "first-stale",
            "second-challenge",
            "second-generic403",
            "second-stale",
            "success",
            "zero-enabled",
            "foreign-lease",
        ] {
            let (dir, store, mut state, id, first, other) = fixture();
            if case == "zero-enabled" {
                state.pause_schedule(first).unwrap();
                store.save(&state).unwrap();
            }
            let destination = dir.path().join("fixture-library.bin");
            let _pinned = conclave::export::PinnedOutput::prepare(&destination).unwrap();
            let mut worker = CliDotWorker::capture_for(
                &state,
                id,
                RouteUse::Management,
                "synthetic-library-token",
            )
            .unwrap();
            if case == "foreign-lease" {
                worker
                    .leases
                    .insert(id, std::sync::Arc::new(AtomicBool::new(false)));
            }
            let before = std::fs::read(store.path()).unwrap();
            let stale_bytes = std::cell::RefCell::new(Vec::new());
            let replace_raw = || {
                let mut snapshot: Snapshot =
                    serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                snapshot
                    .schedules
                    .iter_mut()
                    .find(|s| s.id == first)
                    .unwrap()
                    .name = "external fixture".into();
                let bytes = serde_json::to_vec(&snapshot).unwrap();
                std::fs::write(store.path(), &bytes).unwrap();
                *stale_bytes.borrow_mut() = bytes;
            };
            let (mut first_calls, mut second_calls) = (0, 0);
            let result = execute_cli_library_download(
                &store,
                &mut state,
                &worker,
                || {
                    first_calls += 1;
                    match case {
                        "first-challenge" | "zero-enabled" => Err(Error::DotChallenge),
                        "first-generic403" => Err(Error::Http(403)),
                        "first-stale" => {
                            replace_raw();
                            Err(Error::DotChallenge)
                        }
                        _ => Ok("exact roster fixture"),
                    }
                },
                |roster| {
                    second_calls += 1;
                    assert_eq!(roster, "exact roster fixture");
                    match case {
                        "second-challenge" => Err(Error::DotChallenge),
                        "second-generic403" => Err(Error::Http(403)),
                        "second-stale" => {
                            replace_raw();
                            Err(Error::DotChallenge)
                        }
                        _ => Ok(b"exact fixture bytes".to_vec()),
                    }
                },
            );
            assert_eq!(first_calls, usize::from(case != "foreign-lease"));
            assert_eq!(
                second_calls,
                usize::from(matches!(
                    case,
                    "second-challenge" | "second-generic403" | "second-stale" | "success"
                ))
            );
            match case {
                "first-generic403" | "second-generic403" => {
                    assert!(matches!(result, Err(Error::Http(403))))
                }
                "foreign-lease" => assert!(matches!(result, Err(Error::Conflict))),
                "success" => assert_eq!(result.unwrap(), b"exact fixture bytes"),
                _ => assert!(matches!(result, Err(Error::DotChallenge))),
            }
            let bytes = std::fs::read(store.path()).unwrap();
            if matches!(case, "first-stale" | "second-stale") {
                assert_eq!(bytes, *stale_bytes.borrow());
            } else if !matches!(case, "first-challenge" | "second-challenge") {
                assert_eq!(bytes, before);
            }
            let disk: Snapshot = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                disk.schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some(),
                !matches!(
                    case,
                    "first-challenge" | "second-challenge" | "zero-enabled"
                )
            );
            assert!(
                disk.schedules
                    .iter()
                    .find(|s| s.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
            assert!(disk.messages(id).is_empty());
            assert!(disk.native_journal.is_empty());
            assert!(!destination.exists());
            assert!(
                !String::from_utf8(bytes)
                    .unwrap()
                    .contains("synthetic-library-token")
            );
        }
    }

    /// Synthetic exact stored deletion evidence, no transport or tombstone
    /// inference from message text. Exercise the already captured plan pin.
    fn delete_fixture_memory_source(state: &mut Snapshot, id: Uuid) {
        let a = state.account(id).unwrap();
        let tombstone = serde_json::json!({"rows":[{
            "scope": {
                "account": id,
                "profile": a.remote_profile,
                "room": a.remote_room,
                "workspace": a.dot_account_id,
            },
            "remote_id": "fixture-memory-source",
            "deleted_at_ms": 100,
        }]});
        let mut json = serde_json::to_value(&*state).unwrap();
        json["dot_tombstones"] = tombstone;
        *state = serde_json::from_value(json).unwrap();
        assert_eq!(
            state.dot_message_deleted_at(id, "fixture-memory-source"),
            Some(100)
        );
    }

    #[test]
    fn memory_snapshot_cli_markers_require_original_plan_and_preserve_destination() {
        use conclave::dot_memory_snapshot::{FastMemoryPlan, VerifiedFastMemoryPlan};
        for verified in [false, true] {
            for case in [
                "current",
                "generic403",
                "success",
                "zero",
                "stale-deletion",
                "stale-disk",
                "foreign-lease",
                "credential",
                "route",
                "cancelled",
            ] {
                let (dir, store, mut state, id, first, other) = fixture();
                let mut message = Message::new(
                    Role::Assistant,
                    "literal fixture history".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                message.remote_id = Some("fixture-memory-source".into());
                state.append(id, message.clone()).unwrap();
                if case == "zero" {
                    state.pause_schedule(first).unwrap();
                }
                store.save(&state).unwrap();
                let path = dir.path().join("fixture-memories.md");
                let observed_result = match case {
                    "generic403" => Err(Error::Http(403)),
                    "success" => Ok("exact observed fixture"),
                    _ => Err(Error::DotChallenge),
                };
                let mut credentials = conclave::Credentials::default();
                credentials
                    .set(id, "synthetic-memory-token".into())
                    .unwrap();
                let mutate = |state: &mut Snapshot| {
                    if case == "stale-deletion" {
                        delete_fixture_memory_source(state, id);
                        store.save(state).unwrap();
                    } else if case == "stale-disk" {
                        let mut disk: Snapshot =
                            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                        disk.schedules
                            .iter_mut()
                            .find(|s| s.id == first)
                            .unwrap()
                            .name = "external fixture".into();
                        std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
                    } else if case == "route" {
                        state.account_mut(id).unwrap().remote_room =
                            Some("changed-memory-room".into());
                    }
                    std::fs::read(store.path()).unwrap()
                };
                let (result, before) = if verified {
                    let plan =
                        VerifiedFastMemoryPlan::prepare(&state, &credentials, id, &path).unwrap();
                    let actual = plan.worker_pin().cancellation();
                    let foreign = std::sync::Arc::new(AtomicBool::new(false));
                    let lease = if case == "foreign-lease" {
                        &foreign
                    } else {
                        &actual
                    };
                    if case == "credential" {
                        credentials
                            .set(id, "replacement-memory-token".into())
                            .unwrap();
                    }
                    if case == "cancelled" {
                        actual.store(true, std::sync::atomic::Ordering::Release);
                    }
                    let before = mutate(&mut state);
                    if case == "stale-deletion" {
                        assert!(!plan.matches(&state, &credentials, id));
                        assert!(
                            plan.worker_pin()
                                .require_current_callback(&state, &credentials, Some(&actual))
                                .is_ok()
                        );
                    }
                    (
                        finish_verified_memory_collect(
                            &store,
                            &mut state,
                            &credentials,
                            &plan,
                            Some(lease),
                            observed_result,
                        ),
                        before,
                    )
                } else {
                    let _pinned = conclave::export::PinnedOutput::markdown(&path).unwrap();
                    let plan = FastMemoryPlan::new(&state, id).unwrap();
                    let mut worker = CliDotWorker::capture_for(
                        &state,
                        id,
                        RouteUse::Management,
                        "synthetic-memory-token",
                    )
                    .unwrap();
                    if case == "foreign-lease" {
                        worker
                            .leases
                            .insert(id, std::sync::Arc::new(AtomicBool::new(false)));
                    }
                    if case == "credential" {
                        worker
                            .credentials
                            .set(id, "replacement-memory-token".into())
                            .unwrap();
                    }
                    if case == "cancelled" {
                        worker
                            .cancel
                            .store(true, std::sync::atomic::Ordering::Release);
                    }
                    let before = mutate(&mut state);
                    if case == "stale-deletion" {
                        assert!(!plan.matches(&state, id));
                        assert!(worker.require_current(&state).is_ok());
                    }
                    (
                        worker.finish_fast_memory_collect(
                            &store,
                            &mut state,
                            &plan,
                            observed_result,
                        ),
                        before,
                    )
                };
                match case {
                    "generic403" => assert!(matches!(result, Err(Error::Http(403)))),
                    "success" => assert_eq!(result.unwrap(), "exact observed fixture"),
                    _ => assert!(matches!(result, Err(Error::DotChallenge))),
                }
                let bytes = std::fs::read(store.path()).unwrap();
                if case != "current" {
                    assert_eq!(bytes, before, "{verified}/{case}");
                }
                let disk: Snapshot = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(disk.messages(id), std::slice::from_ref(&message));
                assert_eq!(
                    disk.schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_some(),
                    !matches!(case, "current" | "zero")
                );
                assert!(
                    disk.schedules
                        .iter()
                        .find(|s| s.id == other)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
                assert!(disk.native_journal.is_empty());
                assert!(!path.exists());
                assert!(
                    !String::from_utf8(bytes)
                        .unwrap()
                        .contains("synthetic-memory-token")
                );
            }
        }
    }

    #[test]
    fn reviewed_management_mutations_exact_marker_stops_first_or_after_one_attempt() {
        use conclave::{
            dot::{PageDraft, PageLayout, RuntimeChange, RuntimeObservation},
            dot_goal::{GoalChange, GoalObservation},
        };
        enum Prior {
            Runtime(RuntimeObservation),
            Goal(GoalObservation),
        }
        for operation in ["runtime", "goal-set", "goal-clear", "page"] {
            for case in [
                "first-marker",
                "first-generic",
                "first-stale",
                "marker",
                "generic",
                "stale",
                "success",
                "mismatch",
                "replace-lease",
                "cancelled",
                "rekey",
                "zero",
            ] {
                if operation == "page"
                    && matches!(
                        case,
                        "first-marker" | "first-generic" | "first-stale" | "mismatch"
                    )
                {
                    continue;
                }
                let (_dir, store, mut state, id, first, other) = fixture();
                // Goal transport only supports the unscoped default
                // account; keep its local schedule target exact as well.
                if operation.starts_with("goal") {
                    state.account_mut(id).unwrap().dot_account_id = None;
                    let account = state.account(id).unwrap().clone();
                    state
                        .schedules
                        .iter_mut()
                        .find(|job| job.id == first)
                        .unwrap()
                        .target = account;
                    store.save(&state).unwrap();
                }
                if case == "zero" {
                    state.pause_schedule(first).unwrap();
                    store.save(&state).unwrap();
                }
                let mut worker = CliDotWorker::capture_for(
                    &state,
                    id,
                    RouteUse::Management,
                    "synthetic-reviewed-token",
                )
                .unwrap();
                match case {
                    "replace-lease" => {
                        worker
                            .leases
                            .insert(id, std::sync::Arc::new(AtomicBool::new(false)));
                    }
                    "cancelled" => worker
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Release),
                    "rekey" => worker
                        .credentials
                        .set(id, "different-synthetic-token".into())
                        .unwrap(),
                    _ => {}
                }
                let prior_bytes = std::fs::read(store.path()).unwrap();
                let stale_bytes = std::cell::RefCell::new(Vec::new());
                let replace_raw = || {
                    let mut newer: Snapshot =
                        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                    newer
                        .schedules
                        .iter_mut()
                        .find(|job| job.id == other)
                        .unwrap()
                        .name = "newer unrelated fixture".into();
                    let raw = serde_json::to_vec(&newer).unwrap();
                    std::fs::write(store.path(), &raw).unwrap();
                    *stale_bytes.borrow_mut() = raw;
                };
                let (mut reads, mut attempts) = (0, 0);
                let a = worker.pin.account();
                let profile = a.remote_profile.clone().unwrap();
                let room = a.remote_room.clone().unwrap();
                let exact_goal = GoalObservation {
                    profile: profile.clone(),
                    room: room.clone(),
                    thread: "fixture-thread".into(),
                    goal: Some("old goal".into()),
                };
                let goal_sha = exact_goal.fingerprint().unwrap();
                let mut mutate = || -> conclave::Result<&'static str> {
                    attempts += 1;
                    match case {
                        "marker" | "zero" => Err(Error::DotChallenge),
                        "generic" => Err(Error::Http(403)),
                        "stale" => {
                            replace_raw();
                            Err(Error::DotChallenge)
                        }
                        _ => Ok("exact confirmed fixture"),
                    }
                };
                let result = if operation == "page" {
                    let draft = PageDraft::new(a, "literal page", PageLayout::Document).unwrap();
                    execute_cli_management_mutation(&store, &mut state, &worker, || {
                        assert!(draft.matches(a));
                        assert_eq!(draft.title(), "literal page");
                        mutate()
                    })
                } else {
                    execute_cli_reviewed_management_change(
                        &store,
                        &mut state,
                        &worker,
                        || {
                            reads += 1;
                            match case {
                                "first-marker" => return Err(Error::DotChallenge),
                                "first-generic" => return Err(Error::Http(403)),
                                "first-stale" => {
                                    replace_raw();
                                    return Err(Error::DotChallenge);
                                }
                                _ => {}
                            }
                            if operation == "runtime" {
                                Ok(Prior::Runtime(RuntimeObservation {
                                    profile: profile.clone(),
                                    room: room.clone(),
                                    paused: case == "mismatch",
                                }))
                            } else {
                                let mut observed = exact_goal.clone();
                                if case == "mismatch" {
                                    observed.goal = Some("changed goal".into());
                                }
                                Ok(Prior::Goal(observed))
                            }
                        },
                        |prior| {
                            match prior {
                                Prior::Runtime(status) => {
                                    if status.profile != profile || status.paused {
                                        return Err(Error::Conflict);
                                    }
                                    let change = RuntimeChange::new(a, status, true)?;
                                    assert!(change.matches(a) && change.desired_paused());
                                }
                                Prior::Goal(observed) => {
                                    if observed.thread != "fixture-thread"
                                        || observed.fingerprint()? != goal_sha
                                    {
                                        return Err(Error::Conflict);
                                    }
                                    let change = if operation == "goal-set" {
                                        GoalChange::set(observed, "new goal")?
                                    } else {
                                        GoalChange::clear(observed)?
                                    };
                                    assert_eq!(change.before(), &exact_goal);
                                    assert_eq!(
                                        change.desired(),
                                        (operation == "goal-set").then_some("new goal")
                                    );
                                }
                            }
                            mutate()
                        },
                    )
                };
                let preflight = matches!(case, "replace-lease" | "cancelled" | "rekey");
                assert_eq!(
                    reads,
                    usize::from(operation != "page" && !preflight),
                    "{operation} {case}"
                );
                assert_eq!(
                    attempts,
                    usize::from(!preflight && !case.starts_with("first-") && case != "mismatch"),
                    "{operation} {case}"
                );
                match case {
                    "success" => assert_eq!(result.unwrap(), "exact confirmed fixture"),
                    "first-marker" | "first-stale" | "marker" | "stale" | "zero" => {
                        assert!(matches!(result, Err(Error::DotChallenge)))
                    }
                    "first-generic" | "generic" => assert!(matches!(result, Err(Error::Http(403)))),
                    "cancelled" => assert!(matches!(result, Err(Error::Cancelled))),
                    _ => assert!(matches!(result, Err(Error::Conflict))),
                }
                let held = matches!(case, "first-marker" | "marker" | "zero");
                assert_eq!(
                    state
                        .schedules
                        .iter()
                        .find(|job| job.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_none(),
                    held,
                    "{operation} {case}"
                );
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|job| job.id == other)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
                let raw = std::fs::read(store.path()).unwrap();
                if matches!(case, "first-stale" | "stale") {
                    assert_eq!(raw, *stale_bytes.borrow());
                } else if !matches!(case, "first-marker" | "marker") {
                    assert_eq!(raw, prior_bytes);
                } else {
                    let disk: Snapshot = serde_json::from_slice(&raw).unwrap();
                    assert_eq!(disk.schedules, state.schedules);
                }
                assert!(state.messages(id).is_empty() && state.native_journal.is_empty());
                assert!(
                    !String::from_utf8(raw)
                        .unwrap()
                        .contains("synthetic-reviewed-token")
                );
            }
        }
    }

    #[test]
    fn cli_scheduled_marker_reports_actual_durable_pause_or_manual_warning_before_return() {
        use conclave::schedule::Outcome;
        for case in [
            "current",
            "stale-disk",
            "stale-route",
            "generic",
            "accepted",
        ] {
            let (_dir, store, mut state, id, first, other) = fixture();
            let dispatch = store
                .claim_due(&mut state, first, 60_000, false, true)
                .unwrap()
                .unwrap();
            if case == "stale-route" {
                state.account_mut(id).unwrap().remote_room = Some("different-room".into());
                store.save(&state).unwrap();
            } else if case == "stale-disk" {
                let mut newer = state.clone();
                newer
                    .schedules
                    .iter_mut()
                    .find(|schedule| schedule.id == other)
                    .unwrap()
                    .name = "newer fixture".into();
                store.save(&newer).unwrap();
            }
            let before = std::fs::read(store.path()).unwrap();
            let prior = serde_json::to_vec(&state).unwrap();
            let notice = std::cell::Cell::new(None);
            let result = complete_cli_scheduled_attempt(
                &store,
                &mut state,
                dispatch,
                match case {
                    "generic" => Err(Error::Http(403)),
                    "accepted" => Ok(SendOutcome::Accepted {
                        remote_id: Some("synthetic-receipt".into()),
                    }),
                    _ => Err(Error::DotChallenge),
                },
                60_001,
                |saved| {
                    assert!(notice.get().is_none());
                    notice.set(Some(saved));
                },
            );
            match case {
                "current" => {
                    assert_eq!(result.unwrap(), Outcome::Unknown);
                    assert_eq!(notice.get(), Some(true));
                }
                "stale-disk" => {
                    assert!(result.is_err());
                    assert_eq!(notice.get(), Some(false));
                    assert_eq!(std::fs::read(store.path()).unwrap(), before);
                    assert_eq!(serde_json::to_vec(&state).unwrap(), prior);
                }
                "stale-route" => {
                    assert_eq!(result.unwrap(), Outcome::Unknown);
                    assert_eq!(notice.get(), Some(false));
                }
                "generic" => {
                    assert_eq!(result.unwrap(), Outcome::Failed);
                    assert_eq!(notice.get(), None);
                }
                "accepted" => {
                    assert_eq!(result.unwrap(), Outcome::Accepted);
                    assert_eq!(notice.get(), None);
                }
                _ => unreachable!(),
            }
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|schedule| schedule.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
    }

    #[test]
    fn interactive_management_marker_never_prompts_or_retries_and_exact_token_still_required() {
        for token in ["CREATE", "DELETE"] {
            for case in [
                "preview-marker",
                "preview-generic",
                "preview-stale",
                "marker",
                "generic",
                "stale",
                "success",
                "wrong-token",
                "lowercase",
                "eof",
                "wrong-draft",
                "cancel-after-review",
                "foreign-lease",
                "cancelled",
                "rekey",
                "zero",
            ] {
                let (_dir, store, mut state, id, first, other) = fixture();
                if case == "zero" {
                    state.pause_schedule(first).unwrap();
                    store.save(&state).unwrap();
                }
                let mut worker = CliDotWorker::capture_for(
                    &state,
                    id,
                    RouteUse::Management,
                    "synthetic-interactive-token",
                )
                .unwrap();
                match case {
                    "foreign-lease" => {
                        worker
                            .leases
                            .insert(id, std::sync::Arc::new(AtomicBool::new(false)));
                    }
                    "cancelled" => worker
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Release),
                    "rekey" => worker
                        .credentials
                        .set(id, "different-fixture-token".into())
                        .unwrap(),
                    _ => {}
                }
                let bytes = std::fs::read(store.path()).unwrap();
                let stale_bytes = std::cell::RefCell::new(Vec::new());
                let replace_raw = || {
                    let mut newer: Snapshot =
                        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                    newer
                        .schedules
                        .iter_mut()
                        .find(|schedule| schedule.id == other)
                        .unwrap()
                        .name = "newer unrelated fixture".into();
                    let bytes = serde_json::to_vec(&newer).unwrap();
                    std::fs::write(store.path(), &bytes).unwrap();
                    *stale_bytes.borrow_mut() = bytes;
                };
                let (mut previews, mut reviews, mut mutations) = (0, 0, 0);
                let mut prompt = Vec::new();
                let result = execute_cli_interactive_management_change(
                    &store,
                    &mut state,
                    &worker,
                    || {
                        previews += 1;
                        match case {
                            "preview-marker" => Err(Error::DotChallenge),
                            "preview-generic" => Err(Error::Http(403)),
                            "preview-stale" => {
                                replace_raw();
                                Err(Error::DotChallenge)
                            }
                            "wrong-draft" => Ok((id, token, "changed title")),
                            _ => Ok((id, token, "exact reviewed title")),
                        }
                    },
                    |state, draft| {
                        reviews += 1;
                        assert_eq!(worker.pin.account(), state.account(id).unwrap());
                        if draft != &(id, token, "exact reviewed title") {
                            return Err(Error::Conflict);
                        }
                        let input = match case {
                            "wrong-token" => {
                                if token == "CREATE" {
                                    "DELETE\n".to_owned()
                                } else {
                                    "CREATE\n".to_owned()
                                }
                            }
                            "lowercase" => format!("{}\n", token.to_ascii_lowercase()),
                            "eof" => String::new(),
                            _ => format!("  {token}  \n"),
                        };
                        exact_cli_review_confirmation(
                            token,
                            std::io::Cursor::new(input),
                            &mut prompt,
                        )?;
                        if case == "cancel-after-review" {
                            worker
                                .cancel
                                .store(true, std::sync::atomic::Ordering::Release);
                        }
                        Ok(())
                    },
                    |draft| {
                        mutations += 1;
                        assert_eq!(draft, (id, token, "exact reviewed title"));
                        match case {
                            "marker" | "zero" => Err(Error::DotChallenge),
                            "generic" => Err(Error::Http(403)),
                            "stale" => {
                                replace_raw();
                                Err(Error::DotChallenge)
                            }
                            _ => Ok("exact synthetic receipt"),
                        }
                    },
                );
                let rejected_worker = matches!(case, "foreign-lease" | "cancelled" | "rekey");
                let reviewed = !rejected_worker && !case.starts_with("preview-");
                let prompted = reviewed && case != "wrong-draft";
                let approved = prompted
                    && !matches!(
                        case,
                        "wrong-token" | "lowercase" | "eof" | "cancel-after-review"
                    );
                assert_eq!(previews, usize::from(!rejected_worker));
                assert_eq!(reviews, usize::from(reviewed));
                assert_eq!(mutations, usize::from(approved));
                if prompted {
                    assert_eq!(
                        String::from_utf8(prompt).unwrap(),
                        format!("Type {token} to approve exactly one request: ")
                    );
                } else {
                    assert!(prompt.is_empty());
                }
                match case {
                    "success" => assert_eq!(result.unwrap(), "exact synthetic receipt"),
                    "preview-marker" | "preview-stale" | "marker" | "stale" | "zero" => {
                        assert!(matches!(result, Err(Error::DotChallenge)))
                    }
                    "preview-generic" | "generic" => {
                        assert!(matches!(result, Err(Error::Http(403))))
                    }
                    "wrong-token" | "lowercase" | "eof" | "cancel-after-review" | "cancelled" => {
                        assert!(matches!(result, Err(Error::Cancelled)))
                    }
                    _ => assert!(matches!(result, Err(Error::Conflict))),
                }
                let held = matches!(case, "preview-marker" | "marker" | "zero");
                assert_eq!(
                    state
                        .schedules
                        .iter()
                        .find(|schedule| schedule.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_none(),
                    held
                );
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|schedule| schedule.id == other)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
                let disk = std::fs::read(store.path()).unwrap();
                if matches!(case, "preview-stale" | "stale") {
                    assert_eq!(disk, *stale_bytes.borrow());
                } else if !matches!(case, "preview-marker" | "marker") {
                    assert_eq!(disk, bytes);
                } else {
                    let saved: Snapshot = serde_json::from_slice(&disk).unwrap();
                    assert_eq!(saved.schedules, state.schedules);
                }
                assert!(state.messages(id).is_empty() && state.native_journal.is_empty());
                assert!(
                    !String::from_utf8(disk)
                        .unwrap()
                        .contains("synthetic-interactive-token")
                );
            }
        }
    }
}
