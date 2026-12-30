; Module "packages", wave 4. Not written yet: these entries say so.
; Specification: packages/, tools_manager.rs, skills.rs, hot_reload.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI pkg_cli, "typo install, remove, uninstall, list and update"
STUB_CLI pkg_config_cli, "typo config"
STUB pkg_skills
STUB pkg_prompts
