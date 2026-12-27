"""Run Typo as a Harbor agent: --agent typo_agent:Typo

Typo takes Pi's flags, settings folder and JSON events, so Harbor's Pi agent does everything
except the installation. The `pi` command in the task's container is Typo.
"""

import json
import shlex
from typing import override

from harbor.agents.installed.node_install import nvm_node_install_snippet
from harbor.agents.installed.pi import _REMOTE_PI_CONFIG_DIR, Pi, PiOptions
from harbor.environments.base import BaseEnvironment
from pydantic import Field


class TypoOptions(PiOptions):
    append_system_prompt: str | None = Field(
        default=None,
        description=(
            "Text appended to the system prompt, to try out prompt wording against a "
            "released build before baking it into one."
        ),
    )
    vision: bool = Field(
        default=False,
        description=(
            "Declare that the endpoint's model takes images, so Typo sends them instead of "
            "dropping them. Harbor writes a minimal model entry for a custom endpoint and "
            "cannot know this; set it only for a model you have confirmed accepts images."
        ),
    )
    settings: dict[str, object] | None = Field(
        default=None,
        description=(
            "Entries for Typo's settings.json, to measure a setting's effect against a "
            "released build. Harbor's isolated config directory holds the file, so the "
            "task's own machine keeps none of it."
        ),
    )


class Typo(Pi):
    options_model = TypoOptions
    options: TypoOptions

    @override
    async def _write_custom_models_json(self, environment, models_json) -> None:
        await super()._write_custom_models_json(environment, models_json)
        if not self.options.settings:
            return
        path = (_REMOTE_PI_CONFIG_DIR / "settings.json").as_posix()
        await self._upload_config_text(
            environment,
            content=json.dumps(self.options.settings, indent=2) + "\n",
            remote_path=path,
            filename="settings.json",
        )
        await self.exec_as_agent(environment, command=f"chmod 600 {shlex.quote(path)}")

    @override
    def _build_custom_models_json(self, access, model_id):
        models_json = super()._build_custom_models_json(access, model_id)
        if models_json is None and (self.options.vision or self.options.settings):
            # Harbor writes a models.json only for an endpoint with its own base URL. Without one
            # the run would quietly use the stock configuration, and an A/B would compare a build
            # with itself.
            raise ValueError(
                "vision and settings need a custom endpoint: give the agent a base URL "
                "(OPENAI_BASE_URL or the provider's) and model_api, or drop these options"
            )
        if models_json is None or not self.options.vision:
            return models_json
        for provider in models_json.get("providers", {}).values():
            for model in provider.get("models", []):
                model["input"] = ["text", "image"]
        return models_json

    @staticmethod
    @override
    def name() -> str:
        return "typo"

    @override
    def build_cli_flags(self) -> str:
        flags = super().build_cli_flags()
        if not self.options.append_system_prompt:
            return flags
        extra = f"--append-system-prompt {shlex.quote(self.options.append_system_prompt)}"
        return f"{flags} {extra}" if flags else extra

    @override
    def _reads_prompt_from_stdin(self) -> bool:
        return True  # Harbor decides this by Pi's version numbers.

    @override
    async def install(self, environment: BaseEnvironment) -> None:
        if self.mcp_servers or self.options.max_turns is not None:
            raise ValueError("MCP servers and max_turns use Pi-only add-ons in Harbor")
        await self.ensure_system_dependencies(environment, ("curl",))
        package = shlex.quote(f"free-typo-code@{self._version or 'latest'}")
        await self.exec_as_agent(
            environment,
            command=(
                "set -euo pipefail; "
                f"{nvm_node_install_snippet()} && npm install -g {package} && "
                'ln -sf "$(command -v typo)" "$(dirname "$(command -v typo)")/pi" && '
                # The npm package only warns when its download failed.
                "pi --version"
            ),
        )
