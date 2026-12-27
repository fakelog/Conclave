//! Scriptable smoke/administration entry point. No secrets in command arguments.
use dotpool::{Account, Adapter, Delivery, Message, Provider, Role, SendOutcome, Store};
use std::{env, process::ExitCode, sync::atomic::AtomicBool};
use uuid::Uuid;
fn usage() {
    println!(
        "dotpoolctl status\ndotpoolctl providers\ndotpoolctl add <provider> <name> <endpoint> <model>\ndotpoolctl image-preview <approved-root> <image-file>\ndotpoolctl dot-outbox <account-id> [offset] (local delivery journal)\ndotpoolctl dot-outbox-archive <account-id> <unknown-message-id> confirm-local-review (local marker only)\ndotpoolctl dot-files-preview <account-id> <approved-root> <prompt> <file> <display-name> <mime> [more triples]\ndotpoolctl dot-send-files <account-id> <approved-root> <approval-sha256> <prompt> <file> <display-name> <mime> [more triples] (DOTPOOL_API_KEY)\ndotpoolctl send-image <account-id> <approved-root> <image-file> <approved-image-sha256> <prompt> (DOTPOOL_API_KEY)\ndotpoolctl dot-workspace <account-id> <workspace-id-or-default>\ndotpoolctl dot-download <account-id> <remote-message-id> <file-id> <new-output-path> (DOTPOOL_API_KEY)\ndotpoolctl dots <account-id> (DOTPOOL_API_KEY)\ndotpoolctl dot-profile-create <account-id> <name> [color] (interactive review; DOTPOOL_API_KEY)\ndotpoolctl dot-rate-limits <account-id>\ndotpoolctl dot-model-roster <account-id>\ndotpoolctl dot-delete <account-id> <profile-or-page> <target-id> (interactive review)\ndotpoolctl dot-select <account-id> <profile-id> (DOTPOOL_API_KEY)\ndotpoolctl dot-library-download <account-id> <observed-node-id> <observed-file-id> <new-output-path> (DOTPOOL_API_KEY)\ndotpoolctl dot-memory-export <account-id> (explicit private account/workspace memories to stdout)\ndotpoolctl dot-memory-snapshot <account-id> <new-absolute-md-path> confirm-private-export (global account/workspace memories, selected exact root goal if supported, local room cache)\ndotpoolctl dot-runtime-status <account-id> (read-only)\ndotpoolctl dot-runtime-change <account-id> <profile-id> <expected-running-or-paused> <pause-or-resume>\ndotpoolctl dot-library <account-id> (read-only, DOTPOOL_API_KEY)\ndotpoolctl dot-page-create <account-id> <document-or-spatial> <title> (explicit create)\ndotpoolctl dot-threads <account-id> (read-only, DOTPOOL_API_KEY)\ndotpoolctl dot-goal <account-id> (read-only, DOTPOOL_API_KEY)\ndotpoolctl dot-goal-set <account-id> <thread-id> <expected-goal-sha256> <goal>\ndotpoolctl dot-goal-clear <account-id> <thread-id> <expected-goal-sha256>\ndotpoolctl dot-celsius <account-id> (one bounded observation session)\ndotpoolctl dot-live <account-id> (single bounded subscription, DOTPOOL_API_KEY)\ndotpoolctl dot-history <account-id> [after-message-id] (DOTPOOL_API_KEY)\ndotpoolctl chats <account-id>\ndotpoolctl chat-new <account-id> <title>\ndotpoolctl chat-select <account-id> <default-or-session-id>\ndotpoolctl prompts [query]\ndotpoolctl prompt-add <title> <trigger-or-dash> <category-or-dash> <body>\ndotpoolctl prompt-edit <id> <title> <trigger-or-dash> <category-or-dash> <body>\ndotpoolctl prompt-show <id>\ndotpoolctl prompt-pin <id> <yes-or-no>\ndotpoolctl prompt-delete <id> confirm-delete\ndotpoolctl schedules\ndotpoolctl schedule-add <account-id> <name> <delay-minutes> <repeat-minutes-or-once> <prompt>\ndotpoolctl schedule-calendar <account-id> <name> <daily@HH:MMZ-or-weekly@mon@HH:MMZ> <prompt>\ndotpoolctl schedule-run-now <schedule-id> (DOTPOOL_API_KEY)\ndotpoolctl schedule-tick <account-id>  (DOTPOOL_API_KEY environment; only that account)\ndotpoolctl schedule-pause <schedule-id>\ndotpoolctl schedule-resume <schedule-id>\ndotpoolctl schedule-edit <schedule-id> <name> <prompt> (saves paused)\ndotpoolctl schedule-rearm-once <schedule-id> <delay-minutes> (paused unconsumed once only)\ndotpoolctl schedule-history <schedule-id>\ndotpoolctl schedule-delete <schedule-id> confirm-delete (paused or consumed only)\ndotpoolctl gemweb-list <account-id> (DOTPOOL_API_KEY = credential JSON)\ndotpoolctl gemweb-select <account-id> <conversation-id>\ndotpoolctl gemweb-history <account-id>\ndotpoolctl agy-list <account-id> (DOTPOOL_API_KEY = credential JSON)\ndotpoolctl agy-select <account-id> <conversation-id>\ndotpoolctl agy-history <account-id>\ndotpoolctl orca-bots <account-id>\ndotpoolctl orca-chats <account-id> <bot>\ndotpoolctl orca-select <account-id> <bot> <session>\ndotpoolctl orca-history <account-id>\ndotpoolctl cue-agents <account-id> (DOTPOOL_API_KEY = Manus API key)\ndotpoolctl cue-select <account-id> <agent-id>\ndotpoolctl cue-history <account-id>\ndotpoolctl cue-stop <account-id>\ndotpoolctl ds-targets <account-id> (DOTPOOL_API_KEY = explicit Cookie)\ndotpoolctl ds-select <account-id> <bot:id-or-room:id>\ndotpoolctl ds-history <account-id>\ndotpoolctl settings <account-id> <model> <temperature-or-default> <system-instruction>\ndotpoolctl models <account-id>  (DOTPOOL_API_KEY environment)\ndotpoolctl search <query>\ndotpoolctl proxy <account-id> <proxy-url-or-direct>\ndotpoolctl send <account-id> <message>    (DOTPOOL_API_KEY environment)\nDOTPOOL_DATA_PATH overrides the local metadata path. No automatic retry."
    );
    eprint!("{}", dotpool::dot_native_cli::NATIVE_CLI_USAGE);
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
fn run() -> dotpool::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let store = env::var_os("DOTPOOL_DATA_PATH")
        .map_or_else(Store::default_path, |p| Ok(Store::new(p.into())))?
        .lock()?;
    let mut data = store.load()?;
    let native_args: Vec<_> = args.iter().map(String::as_str).collect();
    if dotpool::dot_native_cli::handle_native_cli(&mut data, &store, &native_args)? {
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
                .map_err(|_| dotpool::Error::Invalid("provider"))?;
            if !p.supported() {
                return Err(dotpool::Error::Unsupported);
            }
            let a = Account::new(name, p, url, model)?;
            let id = a.id;
            data.add_account(a)?;
            store.save(&data)?;
            println!("{id}");
        }
        ["image-preview", root, file] => {
            let scope = dotpool::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
            let image =
                dotpool::attachment::PreparedImage::open(&scope, std::path::Path::new(file), true)?;
            println!(
                "{}",
                serde_json::to_string_pretty(image.receipt()).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-outbox", id] | ["dot-outbox", id, _] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let offset = args
                .get(2)
                .map(|v| {
                    v.parse::<usize>()
                        .map_err(|_| dotpool::Error::Invalid("offset"))
                })
                .transpose()?
                .unwrap_or(0);
            let view = data.dot_outbox(id, offset, dotpool::dot_outbox::MAX_OUTBOX_PAGE, true)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&view).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-outbox-archive", id, message, "confirm-local-review"] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let mid =
                Uuid::parse_str(message).map_err(|_| dotpool::Error::Invalid("message id"))?;
            let at = store.archive_dot_unknown(&mut data, id, mid, true)?;
            println!(
                "{}",
                serde_json::json!({"status":"archived_unknown","reviewed_at_ms":at,"remote_delivery":"unknown"})
            );
        }
        ["dot-workspace", id, workspace] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.account_mut(id)?
                .set_dot_account_id(if *workspace == "default" {
                    ""
                } else {
                    workspace
                })?;
            store.save(&data)?;
            println!("Dot workspace route saved");
        }
        ["dot-download", id, message, file, output] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let target = data.dot_download_target(id, message, file)?;
            let destination = std::path::Path::new(output);
            if destination
                .try_exists()
                .map_err(|_| dotpool::Error::Local)?
            {
                return Err(dotpool::Error::Conflict);
            }
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let downloaded = Adapter::for_account(a)?.dot_download(
                a,
                secret.as_ref().map(|s| s.as_str()),
                &target,
                &AtomicBool::new(false),
            )?;
            downloaded.save_new(destination)?;
            println!(
                "{}",
                serde_json::to_string_pretty(downloaded.receipt())
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dots", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let rows =
                Adapter::for_account(a)?.dot_profiles(a, secret.as_ref().map(|s| s.as_str()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-profile-create", id, name] | ["dot-profile-create", id, name, _] => {
            use std::io::{IsTerminal, Write};
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(dotpool::Error::Invalid(
                    "profile creation requires interactive review",
                ));
            }
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
            let cancel = AtomicBool::new(false);
            let draft = adapter.dot_preview_create_profile_color(
                a,
                secret.as_ref().map(|s| s.as_str()),
                name,
                args.get(3).map(String::as_str),
                &cancel,
            )?;
            eprintln!(
                "Create Dot {:?} in account {:?} ({id}), workspace {:?}; {} existing, create_additional={}. This creates and initializes a remote profile/thread, but does not select it.",
                draft.name(),
                a.name,
                a.dot_account_id.as_deref().unwrap_or("credential default"),
                draft.existing_count(),
                draft.additional()
            );
            eprintln!("Requested color: {:?}", draft.color());
            eprint!("Type CREATE to approve exactly one request: ");
            std::io::stderr()
                .flush()
                .map_err(|_| dotpool::Error::Local)?;
            let mut confirm = String::new();
            std::io::stdin()
                .read_line(&mut confirm)
                .map_err(|_| dotpool::Error::Local)?;
            if confirm.trim() != "CREATE" {
                return Err(dotpool::Error::Cancelled);
            }
            let receipt = adapter
                .dot_create_profile(a, secret.as_ref().map(|s| s.as_str()), draft, &cancel)
                .inspect_err(|_| {
                    eprintln!(
                        "Creation not confirmed; refresh profiles before trying again. No retry."
                    )
                })?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| dotpool::Error::Local)?
            );
        }
        [command @ ("dot-rate-limits" | "dot-model-roster"), id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let secret = secret.as_ref().map(|s| s.as_str());
            let adapter = Adapter::for_account(a)?;
            let cancel = AtomicBool::new(false);
            let result = if *command == "dot-rate-limits" {
                serde_json::to_value(adapter.dot_rate_limits(a, secret, &cancel)?)
            } else {
                serde_json::to_value(adapter.dot_model_roster(a, secret, &cancel)?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&result.map_err(|_| dotpool::Error::Local)?)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-delete", id, kind, target_id] => {
            use std::io::{IsTerminal, Write};
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(dotpool::Error::Invalid(
                    "deletion requires interactive review",
                ));
            }
            let kind = match *kind {
                "profile" => dotpool::dot::DeleteKind::Profile,
                "page" => dotpool::dot::DeleteKind::Page,
                _ => return Err(dotpool::Error::Invalid("deletion target kind")),
            };
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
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
                .map_err(|_| dotpool::Error::Local)?;
            let mut confirm = String::new();
            std::io::stdin()
                .read_line(&mut confirm)
                .map_err(|_| dotpool::Error::Local)?;
            if confirm.trim() != "DELETE" {
                return Err(dotpool::Error::Cancelled);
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
                serde_json::to_string_pretty(&receipt).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-select", id, profile] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let p = Adapter::for_account(&a)?.dot_profile(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                profile,
            )?;
            data.choose_dot(id, &p)?;
            store.save(&data)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&p).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-library-download", id, node, file, output] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let destination = std::path::Path::new(output);
            if destination
                .try_exists()
                .map_err(|_| dotpool::Error::Local)?
            {
                return Err(dotpool::Error::Conflict);
            }
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let secret = secret.as_ref().map(|s| s.as_str());
            let adapter = Adapter::for_account(a)?;
            let roster = adapter.dot_library(a, secret, 25)?;
            let target = roster.download_target(a, node, file)?;
            let item = adapter.dot_download(a, secret, &target, &AtomicBool::new(false))?;
            item.save_new(destination)?;
            println!(
                "{}",
                serde_json::to_string_pretty(item.receipt()).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-memory-snapshot", id, output, "confirm-private-export"] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let path = std::path::Path::new(output);
            dotpool::dot_memory_snapshot::validate_destination(path)?;
            let plan = dotpool::dot_memory_snapshot::FastMemoryPlan::new(&data, id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let doc = plan.collect(secret.as_ref().map(|s| s.as_str()), &AtomicBool::new(false))?;
            doc.save_new(path)?;
            println!(
                "Private Markdown saved: {} global memory rows, {} local room records, root goal observed: {}. Completeness unknown.",
                doc.memory_count(),
                doc.local_history_count(),
                doc.goal_observed()
            );
        }
        ["dot-memory-export", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let observed = Adapter::for_account(a)?.dot_account_memories(
                a,
                secret.as_ref().map(|s| s.as_str()),
                &AtomicBool::new(false),
            )?;
            // Output JSON escapes untrusted text controls; never save to the local database.
            let output = serde_json::json!({
                "source": "chatgpt_global_memory_observation",
                "account_id": observed.account_id(),
                "workspace_id": observed.workspace_id(),
                "complete": false,
                "memories": observed.contents().collect::<Vec<_>>()
            });
            serde_json::to_writer_pretty(std::io::stdout().lock(), &output)
                .map_err(|_| dotpool::Error::Local)?;
            println!();
        }
        ["dot-runtime-status", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let status = Adapter::for_account(a)?
                .dot_runtime_status(a, secret.as_ref().map(|s| s.as_str()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&status).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-runtime-change", id, profile, expected, desired] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let expected = match *expected {
                "running" => false,
                "paused" => true,
                _ => return Err(dotpool::Error::Invalid("expected runtime state")),
            };
            let paused = match *desired {
                "pause" => true,
                "resume" => false,
                _ => return Err(dotpool::Error::Invalid("runtime change")),
            };
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let secret = secret.as_ref().map(|s| s.as_str());
            let adapter = Adapter::for_account(a)?;
            let status = adapter.dot_runtime_status(a, secret)?;
            if status.profile != *profile || status.paused != expected {
                return Err(dotpool::Error::Conflict);
            }
            let change = dotpool::dot::RuntimeChange::new(a, status, paused)?;
            let confirmed =
                adapter.dot_change_runtime(a, secret, change, &AtomicBool::new(false))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&confirmed).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-library", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let roster =
                Adapter::for_account(a)?.dot_library(a, secret.as_ref().map(|s| s.as_str()), 25)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&roster).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-page-create", id, layout, title] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let layout = match *layout {
                "document" => dotpool::dot::PageLayout::Document,
                "spatial" => dotpool::dot::PageLayout::Spatial,
                _ => return Err(dotpool::Error::Invalid("page layout")),
            };
            let draft = dotpool::dot::PageDraft::new(a, title, layout)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let receipt = Adapter::for_account(a)?.dot_create_page(
                a,
                secret.as_ref().map(|s| s.as_str()),
                draft,
                &AtomicBool::new(false),
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&receipt).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-threads", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let rows =
                Adapter::for_account(a)?.dot_threads(a, secret.as_ref().map(|s| s.as_str()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-goal", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let goal = Adapter::for_account(a)?.dot_goal(
                a,
                secret.as_ref().map(|s| s.as_str()),
                &AtomicBool::new(false),
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"observation":goal,"sha256":goal.fingerprint()?})
                )
                .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-goal-set", id, thread, sha, _] | ["dot-goal-clear", id, thread, sha] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let secret = secret.as_ref().map(|s| s.as_str());
            let adapter = Adapter::for_account(a)?;
            let cancel = AtomicBool::new(false);
            let prior = adapter.dot_goal(a, secret, &cancel)?;
            if prior.thread != *thread || prior.fingerprint()? != *sha {
                return Err(dotpool::Error::Conflict);
            }
            let change = if let Some(desired) = args.get(4) {
                dotpool::dot_goal::GoalChange::set(prior, desired)?
            } else {
                dotpool::dot_goal::GoalChange::clear(prior)?
            };
            let goal = adapter.dot_change_goal(a, secret, &change, &cancel)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"observation":goal,"sha256":goal.fingerprint()?})
                )
                .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["dot-celsius", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let n = Adapter::for_account(&a)?.dot_celsius(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                &AtomicBool::new(false),
                |event| {
                    if let dotpool::dot_celsius::CelsiusEvent::Activity { busy, label } =
                        &event.event
                    {
                        println!("{}", serde_json::json!({"busy":busy,"label":label}));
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
            )?;
            println!("{}", serde_json::json!({"observed":n,"stream":"closed"}));
        }
        ["dot-live", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let n = Adapter::for_account(&a)?.dot_live(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                &AtomicBool::new(false),
                |event| {
                    match event {
                        dotpool::dot::LiveObservation::Message(page) => {
                            let mut next = data.clone();
                            let merged = next.merge_dot_page(id, *page)?;
                            if merged.added > 0 || merged.updated > 0 {
                                store.save(&next)?;
                                data = next;
                            }
                            println!("{}", serde_json::json!({"message_merge":merged}));
                        }
                        dotpool::dot::LiveObservation::Activity { busy, label } => {
                            println!("{}", serde_json::json!({"busy":busy,"label":label}))
                        }
                    }
                    Ok(())
                },
            )?;
            println!("{}", serde_json::json!({"observed":n,"stream":"closed"}));
        }
        ["dot-history", id] | ["dot-history", id, _] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let after = args.get(2).map(String::as_str);
            if let Some(after) = after
                && !data
                    .messages(id)
                    .iter()
                    .any(|m| m.remote_id.as_deref() == Some(after))
            {
                return Err(dotpool::Error::Invalid(
                    "cursor not observed in this Dot room",
                ));
            }
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let page = Adapter::for_account(&a)?.dot_history_page(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                after,
                32,
            )?;
            let messages = page.messages().to_vec();
            let has_more = page.has_more();
            let skipped = page.skipped();
            let result = data.merge_dot_page(id, page)?;
            store.save(&data)?;
            println!(
                "{}",
                serde_json::json!({"messages":messages,"has_more":has_more,"skipped":skipped,"merge":result})
            );
        }
        ["chats", id] => {
            let account = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(account)?;
            if !dotpool::sessions::supported(a.provider) {
                return Err(dotpool::Error::Unsupported);
            }
            println!(
                "{}",
                serde_json::json!({"active":a.local_session,"default":"Default chat","sessions":data.local_sessions.iter().filter(|r|r.account==account).collect::<Vec<_>>()})
            );
        }
        ["chat-new", id, title] => {
            let account = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let session = data.create_local_session(account, title)?;
            store.save(&data)?;
            println!("{session}");
        }
        ["chat-select", id, session] => {
            let account = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let session = if *session == "default" {
                None
            } else {
                Some(Uuid::parse_str(session).map_err(|_| dotpool::Error::Invalid("session id"))?)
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
                serde_json::to_string_pretty(&rows).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["prompt-add", title, alias, category, body] => {
            let draft = dotpool::prompts::PromptDraft::new(
                title,
                body,
                None,
                (*category != "-").then(|| category.to_string()),
                (*alias != "-").then(|| alias.to_string()),
            )?;
            let id = data.prompts.create(draft, dotpool::now_ms())?;
            store.save(&data)?;
            println!("{id}");
        }
        ["prompt-edit", id, title, alias, category, body] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("prompt id"))?;
            let description = data.prompts.get(id)?.draft.description.clone();
            let draft = dotpool::prompts::PromptDraft::new(
                title,
                body,
                description,
                (*category != "-").then(|| category.to_string()),
                (*alias != "-").then(|| alias.to_string()),
            )?;
            data.prompts.update(id, draft, dotpool::now_ms())?;
            store.save(&data)?;
        }
        ["prompt-show", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("prompt id"))?;
            print!("{}", data.prompts.get(id)?.draft.body);
        }
        ["prompt-pin", id, flag @ ("yes" | "no")] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("prompt id"))?;
            data.prompts.pin(id, *flag == "yes", dotpool::now_ms())?;
            store.save(&data)?;
        }
        ["prompt-delete", id, "confirm-delete"] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("prompt id"))?;
            data.prompts.delete(id)?;
            store.save(&data)?;
        }
        ["schedules"] => println!(
            "{}",
            serde_json::to_string_pretty(&data.schedules).map_err(|_| dotpool::Error::Local)?
        ),
        ["schedule-add", id, name, delay, repeat, prompt] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let account = data.account(aid)?.clone();
            let delay = delay
                .parse()
                .map_err(|_| dotpool::Error::Invalid("delay minutes"))?;
            let repeat = if *repeat == "once" {
                None
            } else {
                Some(
                    repeat
                        .parse()
                        .map_err(|_| dotpool::Error::Invalid("repeat minutes"))?,
                )
            };
            let job = dotpool::schedule::Schedule::new(
                account,
                name,
                prompt,
                dotpool::now_ms(),
                delay,
                repeat,
            )?;
            let sid = data.add_schedule(job)?;
            store.save(&data)?;
            println!("{sid}");
        }
        ["schedule-calendar", id, name, rule, prompt] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let account = data.account(aid)?.clone();
            let calendar = dotpool::schedule::CalendarRule::parse_utc(rule)?;
            let job = dotpool::schedule::Schedule::new_calendar(
                account,
                name,
                prompt,
                dotpool::now_ms(),
                calendar,
            )?;
            let sid = data.add_schedule(job)?;
            store.save(&data)?;
            println!("{sid}");
        }
        [command @ ("schedule-pause" | "schedule-resume"), id] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            if *command == "schedule-pause" {
                data.pause_schedule(sid)?;
            } else {
                data.resume_schedule(sid, dotpool::now_ms())?;
            }
            store.save(&data)?;
        }
        ["schedule-edit", id, name, prompt] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            data.edit_schedule(sid, name, prompt)?;
            store.save(&data)?;
            println!("Schedule edited and paused; explicit reauthorization required.");
        }
        ["schedule-rearm-once", id, delay] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            let delay = delay
                .parse()
                .map_err(|_| dotpool::Error::Invalid("delay minutes"))?;
            data.rearm_once_schedule(sid, dotpool::now_ms(), delay)?;
            store.save(&data)?;
        }
        ["schedule-history", id] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            let schedule = data
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .ok_or(dotpool::Error::NotFound)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&schedule.history)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["schedule-delete", id, "confirm-delete"] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            data.delete_schedule(sid)?;
            store.save(&data)?;
        }
        ["schedule-run-now", id] => {
            let sid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("schedule id"))?;
            let account = data
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .ok_or(dotpool::Error::NotFound)?
                .target
                .clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(zeroize::Zeroizing::new);
            let available = secret.is_some()
                || account.provider == Provider::Hermes
                    && account.base_url.starts_with("http://127.0.0.1:");
            let dispatch =
                store.claim_manual(&mut data, sid, dotpool::now_ms(), false, available)?;
            let result = Adapter::for_account(&dispatch.account).and_then(|adapter| {
                adapter.send(
                    &dispatch.account,
                    secret.as_ref().map(|s| s.as_str()),
                    &[dispatch.message],
                    dispatch.run,
                    &AtomicBool::new(false),
                )
            });
            let outcome = data.finish_schedule(sid, dispatch.run, result, dotpool::now_ms())?;
            store.save(&data)?;
            println!("{sid} {outcome:?}");
        }
        ["schedule-tick", id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let account = data.account(aid)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(zeroize::Zeroizing::new);
            let available = secret.is_some()
                || account.provider == Provider::Hermes
                    && account.base_url.starts_with("http://127.0.0.1:");
            let now = dotpool::now_ms();
            let due: Vec<_> = data
                .schedules
                .iter()
                .filter(|s| s.target.id == aid && s.due(now))
                .map(|s| s.id)
                .collect();
            for sid in due {
                let Some(dispatch) =
                    store.claim_due(&mut data, sid, dotpool::now_ms(), false, available)?
                else {
                    println!("{sid} skipped");
                    continue;
                };
                let result = Adapter::for_account(&dispatch.account).and_then(|adapter| {
                    adapter.send(
                        &dispatch.account,
                        secret.as_ref().map(|s| s.as_str()),
                        &[dispatch.message],
                        dispatch.run,
                        &AtomicBool::new(false),
                    )
                });
                let outcome = data.finish_schedule(sid, dispatch.run, result, dotpool::now_ms())?;
                store.save(&data)?;
                println!("{sid} {outcome:?}");
            }
        }
        [command @ ("gemweb-list" | "gemweb-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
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
                serde_json::to_string_pretty(&value.map_err(|_| dotpool::Error::Local)?)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["gemweb-select", id, conversation] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let rows = Adapter::for_account(&a)?
                .gemweb_conversations(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !rows.iter().any(|r| r.id == *conversation) {
                return Err(dotpool::Error::NotFound);
            }
            data.switch_remote(aid, a.gemini_web_conversation.as_deref(), conversation)?;
            data.account_mut(aid)?.gemini_web_conversation = Some((*conversation).into());
            store.save(&data)?;
            println!("Gemini Web conversation selected");
        }
        [command @ ("agy-list" | "agy-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
            let value = if *command == "agy-list" {
                serde_json::to_value(
                    adapter.agy_conversations(a, secret.as_ref().map(|s| s.as_str()))?,
                )
            } else {
                serde_json::to_value(adapter.agy_history(a, secret.as_ref().map(|s| s.as_str()))?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| dotpool::Error::Local)?)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["agy-select", id, conversation] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let rows = Adapter::for_account(&a)?
                .agy_conversations(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !rows.iter().any(|r| r.id == *conversation) {
                return Err(dotpool::Error::NotFound);
            }
            data.switch_remote(aid, a.antigravity_conversation.as_deref(), conversation)?;
            data.account_mut(aid)?.antigravity_conversation = Some((*conversation).into());
            store.save(&data)?;
            println!("Antigravity conversation selected");
        }
        [command @ ("orca-bots" | "orca-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let c = Adapter::for_account(a)?;
            let stop = AtomicBool::new(false);
            let value = if *command == "orca-bots" {
                serde_json::to_value(c.orca_bots(a, &stop)?)
            } else {
                serde_json::to_value(c.orca_read(a, &stop)?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| dotpool::Error::Local)?)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["orca-chats", id, bot] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let chats = Adapter::for_account(a)?.orca_chats(a, bot, &AtomicBool::new(false))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&chats).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["orca-select", id, bot, session] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?.clone();
            let chats = Adapter::for_account(&a)?.orca_chats(&a, bot, &AtomicBool::new(false))?;
            let chat = chats
                .into_iter()
                .find(|c| c.session == *session)
                .ok_or(dotpool::Error::NotFound)?;
            data.switch_remote(aid, a.orca_session.as_deref(), &chat.session)?;
            let a = data.account_mut(aid)?;
            a.orca_bot = Some(chat.bot);
            a.orca_session = Some(chat.session);
            store.save(&data)?;
            println!("Orca session selected");
        }
        [command @ ("cue-agents" | "cue-history" | "cue-stop"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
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
                    serde_json::to_string_pretty(&value.map_err(|_| dotpool::Error::Local)?)
                        .map_err(|_| dotpool::Error::Local)?
                );
            }
        }
        ["cue-select", id, agent_id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?.clone();
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let agents =
                Adapter::for_account(&a)?.cue_agents(&a, secret.as_ref().map(|s| s.as_str()))?;
            let agent = agents
                .into_iter()
                .find(|r| r.id == *agent_id)
                .ok_or(dotpool::Error::NotFound)?;
            data.switch_remote(aid, a.cue_task.as_deref(), &agent.task)?;
            let a = data.account_mut(aid)?;
            a.cue_agent = Some(agent.id);
            a.cue_task = Some(agent.task);
            store.save(&data)?;
            println!("Cue task selected");
        }
        [command @ ("ds-targets" | "ds-history"), id] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let adapter = Adapter::for_account(a)?;
            let value = if *command == "ds-targets" {
                serde_json::to_value(adapter.ds_targets(a, secret.as_ref().map(|s| s.as_str()))?)
            } else {
                serde_json::to_value(adapter.ds_history(a, secret.as_ref().map(|s| s.as_str()))?)
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&value.map_err(|_| dotpool::Error::Local)?)
                    .map_err(|_| dotpool::Error::Local)?
            );
        }
        ["ds-select", id, key] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(aid)?.clone();
            dotpool::dsbot::parse_target(key)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let targets =
                Adapter::for_account(&a)?.ds_targets(&a, secret.as_ref().map(|s| s.as_str()))?;
            if !targets
                .iter()
                .any(|t| t.key().ok().as_deref() == Some(*key))
            {
                return Err(dotpool::Error::NotFound);
            }
            data.switch_remote(aid, a.ds_target.as_deref(), key)?;
            data.account_mut(aid)?.ds_target = Some((*key).into());
            store.save(&data)?;
            println!("DS Bot target selected");
        }
        ["settings", id, model, temp, system] => {
            let aid = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.account_mut(aid)?.set_generation(model, temp, system)?;
            store.save(&data)?;
            println!("API settings saved");
        }
        ["models", id] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            let a = data.account(id)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            let models = Adapter::for_account(a)?.models(a, secret.as_ref().map(|s| s.as_str()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&models).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["search", query] => {
            let result = dotpool::search::search(&data, query, 100)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&result).map_err(|_| dotpool::Error::Local)?
            );
        }
        ["proxy", id, route] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.account_mut(id)?
                .set_proxy(if *route == "direct" { "" } else { route })?;
            store.save(&data)?;
            println!("Network route saved");
        }
        ["dot-files-preview", id, root, prompt, files @ ..] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?;
            let (prepared, journal) = prepare_dot_files(a, root, prompt, files)?;
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "account_name":a.name, "endpoint":a.base_url,"proxy":a.proxy,
                "prompt":prompt, "journal":journal,
                "warning":"Raw files (including embedded metadata) will be uploaded only after exact manifest approval"
            })).map_err(|_|dotpool::Error::Local)?);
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
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let (prepared, journal) = prepare_dot_files(&a, root, prompt, files)?;
            if *sha != journal.approval_sha256 {
                return Err(dotpool::Error::Conflict);
            }
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new)
                .ok_or(dotpool::Error::MissingCredential)?;
            if secret.trim().is_empty()
                || secret.len() > 16384
                || secret.chars().any(char::is_control)
            {
                return Err(dotpool::Error::Invalid("credential"));
            }
            let mut msg = Message::new(Role::User, (*prompt).into(), None, Delivery::Sending)?;
            msg.dot_file_upload = Some(journal.clone());
            let approved = prepared.approve(&a, &msg, &journal.files, true)?;
            store.claim_dot_file_message(&mut data, id, msg.clone())?;
            let result = approved.send(&a, &msg, Some(secret.as_str()), &AtomicBool::new(false));
            match store.finish_dot_file_message(&mut data, id, &msg, result)? {
                SendOutcome::Accepted {
                    remote_id: Some(remote_id),
                } => println!(
                    "{}",
                    serde_json::json!({"status":"accepted","remote_id":remote_id})
                ),
                _ => return Err(dotpool::Error::Protocol),
            }
        }
        ["send-image", id, root, file, sha, prompt] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            if !dotpool::attachment::supported(a.provider) {
                return Err(dotpool::Error::Unsupported);
            }
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(zeroize::Zeroizing::new)
                .ok_or(dotpool::Error::MissingCredential)?;
            let scope = dotpool::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
            let image =
                dotpool::attachment::PreparedImage::open(&scope, std::path::Path::new(file), true)?;
            let approval = image.approve(sha)?;
            let adapter = Adapter::for_account(&a)?;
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
                Ok(SendOutcome::Accepted {
                    remote_id: Some(remote_id),
                }) if a.provider == Provider::Dot => {
                    data.transition(id, mid, Delivery::Accepted)?;
                    let m = data
                        .conversations
                        .get_mut(&id)
                        .and_then(|c| c.messages.iter_mut().find(|m| m.id == mid))
                        .ok_or(dotpool::Error::Conflict)?;
                    m.remote_id = Some(remote_id.clone());
                    store.save(&data)?;
                    println!(
                        "{}",
                        serde_json::json!({"status":"accepted","remote_id":remote_id})
                    );
                }
                Ok(SendOutcome::Accepted { .. }) => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(dotpool::Error::Protocol);
                }
                Err(e) => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(e);
                }
            }
        }
        ["send", id, text] => {
            let id = Uuid::parse_str(id).map_err(|_| dotpool::Error::Invalid("account id"))?;
            data.require_direct_owner(id)?;
            let a = data.account(id)?.clone();
            let adapter = Adapter::for_account(&a)?;
            let msg = Message::new(Role::User, (*text).into(), None, Delivery::Pending)?;
            let mid = data.append(id, msg)?;
            data.transition(id, mid, Delivery::Sending)?;
            store.save(&data)?;
            let secret = env::var("DOTPOOL_API_KEY")
                .ok()
                .map(zeroize::Zeroizing::new);
            match adapter.send(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                data.messages(id),
                mid,
                &AtomicBool::new(false),
            ) {
                Ok(SendOutcome::Reply(_)) if a.provider == Provider::Dot => {
                    data.transition(id, mid, Delivery::Unknown)?;
                    store.save(&data)?;
                    return Err(dotpool::Error::Protocol);
                }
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
                    if a.provider == Provider::Dot {
                        let remote = remote_id.as_deref().filter(|r| dotpool::dot::valid_id(r));
                        if remote.is_none()
                            || data
                                .messages(id)
                                .iter()
                                .any(|m| m.remote_id.as_deref() == remote)
                        {
                            data.transition(id, mid, Delivery::Unknown)?;
                            store.save(&data)?;
                            return Err(dotpool::Error::Protocol);
                        }
                    }
                    data.transition(id, mid, Delivery::Accepted)?;
                    if a.provider == Provider::Dot {
                        data.conversations
                            .get_mut(&id)
                            .and_then(|c| c.messages.iter_mut().find(|m| m.id == mid))
                            .ok_or(dotpool::Error::Conflict)?
                            .remote_id = remote_id.clone();
                    }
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
        [] | ["--help"] | ["help"] => usage(),
        _ => return Err(dotpool::Error::Invalid("arguments; use --help")),
    }
    Ok(())
}

fn prepare_dot_files(
    account: &Account,
    root: &str,
    prompt: &str,
    files: &[&str],
) -> dotpool::Result<(dotpool::dot_upload::PreparedFiles, dotpool::DotFileJournal)> {
    if prompt.trim().is_empty()
        || prompt.len() > dotpool::MAX_TEXT
        || files.is_empty()
        || !files.len().is_multiple_of(3)
        || files.len() / 3 > dotpool::dot_upload::MAX_FILES
    {
        return Err(dotpool::Error::Invalid(
            "provide prompt and 1-8 file/name/MIME triples",
        ));
    }
    let selections: Vec<_> = files
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| dotpool::dot_upload::FileSelection {
            path: std::path::Path::new(f[0]),
            name: f[1],
            mime_type: f[2],
        })
        .collect();
    let scope = dotpool::workspace::Scope::new(&[std::path::PathBuf::from(root)])?;
    let prepared = dotpool::dot_upload::PreparedFiles::open(&scope, account, &selections, true)?;
    let journal = dotpool::DotFileJournal::new(account, prompt, prepared.receipts())?;
    Ok((prepared, journal))
}
