//! Translate typed service problems. System and parser details are passed through verbatim.

use companion_service::{
    CommandError, MapBuildProblem, MapIdentityProblem, PLUGIN_FILE, PackageCheck, PluginProblem,
    PluginStep, ServerProblem, UpdateProblem,
};
use gpui_kit::SharedString;

use super::{Explanation, Language, tr};

fn explain(what: SharedString, recovery: SharedString) -> Explanation {
    Explanation { what, recovery }
}

impl Language {
    pub fn server_problem(self, problem: &ServerProblem) -> Explanation {
        let in_data_folder = |what, recovery, dir: &std::path::Path| {
            explain(
                what,
                tr!(
                    self,
                    "server.data_folder",
                    recovery = recovery,
                    dir = dir.display()
                ),
            )
        };
        match problem {
            ServerProblem::DataFolderMissing => explain(
                tr!(self, "server.missing_folder"),
                tr!(self, super::system_key("server.use_windows_account")),
            ),
            ServerProblem::IdentityDamaged { data_dir } => in_data_folder(
                tr!(self, "server.identity_damaged"),
                tr!(self, "server.reset_identity"),
                data_dir,
            ),
            ServerProblem::DeviceListDamaged { data_dir } => in_data_folder(
                tr!(self, "server.device_list_damaged"),
                tr!(self, "server.reset_device_list"),
                data_dir,
            ),
            ServerProblem::DataFolderUnusable { data_dir } => in_data_folder(
                tr!(self, "server.data_folder_unusable"),
                tr!(self, "server.check_permissions"),
                data_dir,
            ),
            ServerProblem::RuntimeFailed => explain(
                tr!(self, "server.runtime_failed"),
                tr!(self, "server.reopen"),
            ),
            ServerProblem::NoNetwork => explain(
                tr!(self, "server.no_network"),
                tr!(self, "server.connect_network"),
            ),
            ServerProblem::PortInUse { port } => explain(
                tr!(self, "server.port_in_use", port = port),
                tr!(self, "server.close_other_program"),
            ),
            ServerProblem::PortDenied { port } => explain(
                tr!(self, super::system_key("server.port_denied"), port = port),
                tr!(self, "server.check_security_software"),
            ),
            ServerProblem::NetworkStartFailed { detail } => explain(
                tr!(self, "server.network_start_failed", detail = detail),
                tr!(self, "server.restart_if_needed"),
            ),
        }
    }

    pub fn map_build_problem(self, problem: &MapBuildProblem) -> Explanation {
        match problem {
            MapBuildProblem::UnknownProfile => explain(
                tr!(self, "map_build.unknown_profile"),
                tr!(self, "map_build.choose_profile"),
            ),
            MapBuildProblem::ProfileNotFound { name } => explain(
                tr!(self, "map_build.profile_not_found", name = name),
                tr!(self, "map_build.check_steam_cloud"),
            ),
            MapBuildProblem::ProfileFileMissing { name } => explain(
                tr!(self, "map_build.profile_file_missing", name = name),
                tr!(self, "map_build.open_profile"),
            ),
            MapBuildProblem::ProfileUnreadable { name, detail } => explain(
                tr!(
                    self,
                    "map_build.profile_unreadable",
                    name = name,
                    detail = detail
                ),
                tr!(self, "map_build.save_profile"),
            ),
            MapBuildProblem::ProfileUnmappable {
                name,
                detail,
                mod_fault,
            } => explain(
                tr!(
                    self,
                    "map_build.profile_unmappable",
                    name = name,
                    detail = detail.trim_end_matches('.'),
                ),
                if *mod_fault {
                    tr!(self, "map_build.reinstall_mod")
                } else {
                    tr!(self, "map_build.save_profile")
                },
            ),
            MapBuildProblem::GameNotFound(game) => explain(
                tr!(self, "map_build.game_not_found", game = game.name()),
                tr!(self, "map_build.install_game"),
            ),
            MapBuildProblem::GameUnreadable { game, detail } => explain(
                tr!(
                    self,
                    "map_build.game_unreadable",
                    game = game.name(),
                    detail = detail
                ),
                tr!(self, "map_build.verify_game_files"),
            ),
            MapBuildProblem::GameFilesChanged { detail } => explain(
                tr!(self, "map_build.game_files_changed", detail = detail),
                tr!(self, "map_build.retry_verify_files"),
            ),
            MapBuildProblem::ProfilesUnreadable { detail } => explain(
                tr!(self, "map_build.profiles_unreadable", detail = detail),
                tr!(self, "map_build.check_user_folder"),
            ),
            MapBuildProblem::BuilderNotStarted { detail } => explain(
                tr!(self, "map_build.builder_not_started", detail = detail),
                tr!(self, "map_build.reinstall_app"),
            ),
            MapBuildProblem::BuildFailed { detail } => explain(
                tr!(self, "map_build.build_failed", detail = detail),
                tr!(self, "map_build.check_folders_and_mods"),
            ),
            MapBuildProblem::ModUnreadable { name, detail } => explain(
                tr!(
                    self,
                    "map_build.mod_unreadable",
                    name = name,
                    detail = detail
                ),
                tr!(self, "map_build.replace_mod"),
            ),
            MapBuildProblem::StagingNotCleared { detail } => explain(
                tr!(self, "map_build.staging_not_cleared", detail = detail),
                tr!(self, "map_build.check_data_folder"),
            ),
            MapBuildProblem::StagingNotCreated { detail } => explain(
                tr!(self, "map_build.staging_not_created", detail = detail),
                tr!(self, "map_build.check_data_folder"),
            ),
            MapBuildProblem::PackageRejected(check) => {
                let reason = match check {
                    PackageCheck::NoPackage => tr!(self, "map_build.package_missing"),
                    PackageCheck::OtherSource => tr!(self, "map_build.package_other_source"),
                    PackageCheck::OtherProfile => tr!(self, "map_build.package_other_profile"),
                    PackageCheck::WrongGameOrModule => {
                        tr!(self, "map_build.package_wrong_game_or_module")
                    }
                    PackageCheck::MapId => tr!(self, "map_build.package_wrong_map_id"),
                    PackageCheck::Manifest => tr!(self, "map_build.package_bad_manifest"),
                };
                explain(
                    tr!(self, "map_build.package_rejected", reason = reason),
                    tr!(self, "map_build.retry_package_rejected"),
                )
            }
            MapBuildProblem::PackageNotMoved { detail } => explain(
                tr!(self, "map_build.package_not_moved", detail = detail),
                tr!(self, "map_build.check_folder_writable"),
            ),
        }
    }

    /// Whether [`Self::map_build_problem`] sends the user to the game's folders in Settings for this one.
    pub fn is_fixed_in_settings(problem: &MapBuildProblem) -> bool {
        matches!(
            problem,
            MapBuildProblem::ProfileNotFound { .. }
                | MapBuildProblem::GameNotFound(_)
                | MapBuildProblem::GameUnreadable { .. }
                | MapBuildProblem::ProfilesUnreadable { .. }
                | MapBuildProblem::BuildFailed { .. }
        )
    }

    pub fn map_identity_problem(self, problem: &MapIdentityProblem) -> Explanation {
        match problem {
            MapIdentityProblem::LogNotFound { game, path } => explain(
                tr!(self, "map_identity.log_not_found", path = path.display()),
                tr!(self, "map_identity.start_game_once", game = game.name()),
            ),
            MapIdentityProblem::LogBusy => explain(
                tr!(self, "map_identity.log_busy"),
                tr!(self, "map_identity.wait"),
            ),
            MapIdentityProblem::LogUnreadable { detail } => explain(
                tr!(self, "map_identity.log_unreadable", detail = detail),
                tr!(self, "map_identity.check_log_file"),
            ),
            MapIdentityProblem::PluginMissing => explain(
                tr!(self, "map_identity.plugin_missing"),
                tr!(self, "map_identity.check_plugin"),
            ),
            MapIdentityProblem::OtherSession => explain(
                tr!(self, "map_identity.other_session"),
                tr!(self, "map_identity.wait_or_restart"),
            ),
            MapIdentityProblem::NoMapLoaded => explain(
                tr!(self, "map_identity.no_map_loaded"),
                tr!(self, "map_identity.wait_for_profile"),
            ),
            MapIdentityProblem::UnsupportedMod { name, reason } => explain(
                tr!(
                    self,
                    "map_identity.unsupported_mod",
                    name = name,
                    reason = reason
                ),
                tr!(self, "map_identity.replace_mod"),
            ),
            MapIdentityProblem::FilesChanged => explain(
                tr!(self, "map_identity.files_changed"),
                tr!(self, "map_identity.restart"),
            ),
            MapIdentityProblem::Unidentified { detail } => explain(
                tr!(self, "map_identity.unidentified", detail = detail),
                tr!(self, "map_identity.restart_or_report"),
            ),
        }
    }

    pub fn command_error(self, error: &CommandError) -> SharedString {
        match error {
            CommandError::BuildingUnavailable => tr!(self, "command.building_unavailable"),
            CommandError::DeletingUnavailable => tr!(self, "command.deleting_unavailable"),
            CommandError::PluginInstallUnavailable => {
                tr!(self, "command.plugin_install_unavailable")
            }
            CommandError::ServiceUnavailable(problem) => {
                self.server_problem(problem).to_string().into()
            }
            CommandError::NoPairedDevices => tr!(self, "command.no_paired_devices"),
            CommandError::NoMaps => tr!(self, "command.no_maps"),
            CommandError::NoUserFolder(game) => {
                tr!(self, "command.no_user_folder", game = game.name())
            }
            CommandError::NetworkNotRunning => tr!(self, "command.network_not_running"),
            CommandError::TooManyDevices { max } => {
                tr!(self, "command.too_many_devices", max = max)
            }
            CommandError::NoPairingAddress => tr!(self, "command.no_pairing_address"),
            CommandError::PairingCodeFailed => tr!(self, "command.pairing_code_failed"),
            CommandError::DeviceAlreadyRemoved => tr!(self, "command.device_already_removed"),
            CommandError::DeviceListNotSaved => tr!(self, "command.device_list_not_saved"),
            CommandError::SwitchNotSaved => tr!(self, "command.switch_not_saved"),
            CommandError::BuildAlreadyRunning => tr!(self, "command.build_already_running"),
            CommandError::BuildNotStarted { detail } => {
                tr!(self, "command.build_not_started", detail = detail)
            }
            CommandError::BuildRunning => tr!(self, "command.build_running"),
            CommandError::MapGone => tr!(self, "map_gone"),
            CommandError::MapNotDeleted { detail } => {
                tr!(self, "command.map_not_deleted", detail = detail)
            }
            CommandError::Plugin(problem) => self.plugin_problem(problem),
            CommandError::UpdateUnavailable => tr!(self, "command.update_unavailable"),
        }
    }

    pub fn update_problem(self, problem: &UpdateProblem) -> SharedString {
        match problem {
            UpdateProblem::Unreachable { detail } => {
                tr!(self, "update.unreachable", detail = detail)
            }
            UpdateProblem::Unreadable => tr!(self, "update.unreadable"),
            UpdateProblem::Damaged => tr!(self, "update.damaged"),
            UpdateProblem::NotWritten { folder, detail } => tr!(
                self,
                "update.not_written",
                folder = folder.display(),
                detail = detail,
            ),
        }
    }

    fn plugin_problem(self, problem: &PluginProblem) -> SharedString {
        let doing = |step: &PluginStep| match step {
            PluginStep::CreateFolder => tr!(self, "plugin.create_folder"),
            PluginStep::Write => tr!(self, "plugin.write"),
            PluginStep::ReplaceOld => tr!(self, "plugin.replace_old"),
            PluginStep::PutInPlace => tr!(self, "plugin.put_in_place"),
            PluginStep::Remove => tr!(self, "plugin.remove"),
        };
        match problem {
            PluginProblem::BundleMissing => tr!(self, "plugin.bundle_missing"),
            PluginProblem::GameNotFound(game) => {
                tr!(self, "plugin.game_not_found", game = game.name())
            }
            PluginProblem::GameRunning(game) => {
                tr!(self, "plugin.game_running", game = game.name())
            }
            // Copying the file by hand is no way out of a removal.
            PluginProblem::Denied {
                step: PluginStep::Remove,
                dir,
            } => tr!(
                self,
                super::system_key("plugin.remove_denied"),
                dir = dir.display(),
                PLUGIN_FILE = PLUGIN_FILE,
            ),
            PluginProblem::Denied { step, dir } => tr!(
                self,
                super::system_key("plugin.denied"),
                action = doing(step),
                dir = dir.display(),
                PLUGIN_FILE = PLUGIN_FILE,
            ),
            PluginProblem::Failed { step, dir, detail } => tr!(
                self,
                "plugin.failed",
                action = doing(step),
                dir = dir.display(),
                detail = detail,
            ),
            PluginProblem::CopyMismatch => tr!(self, "plugin.copy_mismatch"),
            PluginProblem::InstalledMismatch => tr!(self, "plugin.installed_mismatch"),
        }
    }
}
