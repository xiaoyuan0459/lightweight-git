mod commands;
mod data_dir;
mod feedback;

use commands::AppState;
use git_core::GitRunner;
use serde::Serialize;
use std::sync::Arc;
use storage::Storage;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use workspace::WorkspaceManager;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StaleSummaryEvent {
    worktree_id: String,
    degraded: Option<String>,
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let resolved_data_dir = data_dir::resolve_app_data_dir(
                std::env::var_os("LIGHTWEIGHT_GIT_DATA_DIR").as_deref(),
                std::env::current_exe().ok().as_deref(),
                &app.path().app_data_dir()?,
                app.path().app_local_data_dir().ok().as_deref(),
                cfg!(all(windows, not(debug_assertions))),
            )?;
            let data_dir = resolved_data_dir.path.clone();

            let db_path = data_dir.join("state.sqlite3");
            let storage = Storage::open(&db_path)?;

            let app_handle = app.handle().clone();
            let on_stale = Arc::new(move |worktree_id: &str, degraded: Option<String>| {
                let _ = app_handle.emit(
                    "repo-summary-stale",
                    StaleSummaryEvent {
                        worktree_id: worktree_id.to_string(),
                        degraded,
                    },
                );
            });

            let workspace = Arc::new(WorkspaceManager::new(storage, GitRunner::new(), on_stale)?);

            // Optional headless/benchmark seed list without touching repository directories.
            if let Some(seed_file) = std::env::var_os("LIGHTWEIGHT_GIT_SEED_REPOS_FILE") {
                if let Ok(content) = std::fs::read_to_string(seed_file) {
                    let mut seeded_ids = Vec::new();
                    for line in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        if let Ok(rec) = workspace.add_repository(std::path::Path::new(line), true) {
                            seeded_ids.push(rec.worktree_id);
                        }
                    }
                    if std::env::var_os("LIGHTWEIGHT_GIT_BENCH_VISIT_ALL").as_deref() == Some(std::ffi::OsStr::new("1")) {
                        tauri::async_runtime::block_on(async {
                            for id in &seeded_ids {
                                let _ = workspace.refresh_snapshot(id, workspace::TaskPriority::Background).await;
                            }
                        });
                    }
                    if let Some(first_id) = seeded_ids.first() {
                        let _ = workspace.focus_repo(first_id);
                    }
                }
            }

            let is_light = workspace.get_settings().map(|s| s.theme == "light").unwrap_or(false);
            app.manage(AppState::new(workspace, &data_dir));

            let bg_color = if is_light {
                tauri::window::Color(0xE9, 0xEA, 0xEE, 0xFF)
            } else {
                tauri::window::Color(0x26, 0x28, 0x2C, 0xFF)
            };
            let initial_theme = if is_light { tauri::Theme::Light } else { tauri::Theme::Dark };

            let mut win_builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Lightweight Git")
                .inner_size(1360.0, 840.0)
                .min_inner_size(960.0, 600.0)
                .background_color(bg_color)
                .theme(Some(initial_theme));

            #[cfg(not(target_os = "macos"))]
            {
                win_builder = win_builder.decorations(false).shadow(true);
            }
            #[cfg(target_os = "macos")]
            {
                win_builder = win_builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
            }

            if let Some(webview_dir) = resolved_data_dir.webview_dir() {
                std::fs::create_dir_all(&webview_dir)?;
                win_builder = win_builder.data_directory(webview_dir);
            }

            win_builder.build()?;
            Ok(())
        })
        .invoke_handler(command_handler())
        .run(tauri::generate_context!())
        .expect("error while running Lightweight Git");
}

fn command_handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        feedback::feedback_report,
        feedback::save_feedback_log,
        commands::open_feedback_folder,
        feedback::record_ui_fault,
        commands::open_workspace,
        commands::list_repositories,
        commands::add_repository,
        commands::init_repository,
        commands::clone_repository,
        commands::remove_repository,
        commands::trust_repository,
        commands::toggle_favorite,
        commands::set_live_watch,
        commands::focus_repo,
        commands::refresh_snapshot,
        commands::read_status,
        commands::read_snapshot_detail,
        commands::relocate_repository,
        commands::expand_untracked_dir,
        commands::read_log,
        commands::read_log_next_page,
        commands::list_log_authors,
        commands::read_commit_detail,
        commands::read_diff,
        commands::list_branches,
        commands::create_branch,
        commands::checkout_branch,
        commands::checkout_remote_branch,
        commands::rename_branch,
        commands::list_remotes,
        commands::add_remote,
        commands::remove_remote,
        commands::set_remote_url,
        commands::fetch_single_repo,
        commands::set_git_credentials,
        commands::clear_git_credentials,
        commands::get_vault_status,
        commands::initialize_vault,
        commands::unlock_vault,
        commands::lock_vault,
        commands::change_vault_password,
        commands::reset_vault,
        commands::validate_credential_vault_file,
        commands::export_credential_vault,
        commands::import_credential_vault,
        commands::list_account_profiles,
        commands::save_account_profile,
        commands::delete_account_profile,
        commands::get_repo_credential_state,
        commands::switch_repo_account,
        commands::set_repo_use_http_path,
        commands::purge_repo_os_credentials,
        commands::test_repo_remote_auth,
        commands::get_fork_workflow_status,
        commands::sync_with_upstream,
        commands::list_github_pull_requests,
        commands::create_github_pull_request,
        commands::list_gitlab_merge_requests,
        commands::create_gitlab_merge_request,
        commands::resolve_revision,
        commands::compare_revisions,
        commands::stage_paths,
        commands::stage_tracked_only,
        commands::stage_all,
        commands::unstage_paths,
        commands::stage_hunk,
        commands::unstage_hunk,
        commands::stage_lines,
        commands::unstage_lines,
        commands::revert_working_paths,
        commands::merge_ref,
        commands::rebase_onto,
        commands::cherry_pick_commit,
        commands::revert_commit,
        commands::continue_ongoing_op,
        commands::skip_ongoing_op,
        commands::abort_ongoing_op,
        commands::read_conflict_sides,
        commands::resolve_conflict,
        commands::list_stashes,
        commands::read_stash_detail,
        commands::stash_save,
        commands::stash_apply,
        commands::stash_pop,
        commands::stash_drop,
        commands::list_shelves,
        commands::preview_shelf,
        commands::shelve_changes,
        commands::unshelve,
        commands::delete_shelf,
        commands::list_changelists,
        commands::create_changelist,
        commands::rename_changelist,
        commands::delete_changelist,
        commands::assign_paths_to_changelist,
        commands::list_tags,
        commands::create_tag,
        commands::delete_tag,
        commands::push_tag,
        commands::delete_local_branch,
        commands::read_file_history,
        commands::read_file_blame,
        commands::preview_reset,
        commands::read_reset_page,
        commands::reset_to_commit,
        commands::uncommit_head,
        commands::plan_interactive_rebase,
        commands::execute_interactive_rebase,
        commands::reword_commit,
        commands::create_fixup_commit,
        commands::find_cherry_picked_oids,
        commands::list_worktrees,
        commands::add_worktree,
        commands::remove_worktree,
        commands::set_worktree_lock,
        commands::prune_worktrees,
        commands::inspect_repo_capabilities,
        commands::list_lfs_files,
        commands::lfs_pull,
        commands::lfs_fetch,
        commands::lfs_prune,
        commands::unshallow_repo,
        commands::update_submodules,
        commands::set_sparse_checkout,
        commands::read_exclude_file,
        commands::write_exclude_file,
        commands::list_tree_at_revision,
        commands::read_blob_at_revision,
        commands::read_block_history,
        commands::read_combined_diffs,
        commands::stage_intent_to_add,
        commands::stash_clear,
        commands::create_patch,
        commands::apply_patch_text,
        commands::import_patch_to_shelf,
        commands::rename_shelf,
        commands::set_default_changelist,
        commands::read_gpg_config,
        commands::write_gpg_config,
        commands::read_repo_user_identity,
        commands::write_repo_user_identity,
        commands::list_repo_hooks,
        commands::read_repo_hook,
        commands::write_repo_hook,
        commands::set_repo_hook_enabled,
        commands::delete_repo_hook,
        commands::set_repo_hooks_path,
        commands::get_remote_review_url,
        commands::launch_external_diff,
        commands::open_external_url,
        commands::plan_operation,
        commands::execute_plan,
        commands::cancel_task,
        commands::save_view_state,
        commands::save_draft,
        commands::load_draft,
        commands::list_commit_message_history,
        commands::list_operation_logs,
        commands::reveal_in_file_manager,
        commands::get_settings,
        commands::update_settings,
        commands::check_recovery,
        commands::apply_recovery,
        commands::dismiss_recovery,
        commands::get_diagnostics,
        commands::clear_caches,
    ]
}

#[cfg(test)]
mod e2e;
