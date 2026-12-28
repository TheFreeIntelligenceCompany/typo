// Provider names and login prompts from Pi's built-in provider definitions.
pub(crate) const PROVIDERS: &[(&str, &str, &str)] = &[
    (
        "amazon-bedrock",
        "Amazon Bedrock",
        "Amazon Bedrock bearer token",
    ),
    ("ant-ling", "Ant Ling", "Ant Ling API key"),
    ("anthropic", "Anthropic", "Anthropic API key"),
    (
        "azure-openai-responses",
        "Azure OpenAI",
        "Azure OpenAI API key",
    ),
    ("baseten", "Baseten", "Baseten API key"),
    ("boundless", "Boundless", "Boundless API key"),
    ("cerebras", "Cerebras", "Cerebras API key"),
    (
        "cloudflare-ai-gateway",
        "Cloudflare AI Gateway",
        "Cloudflare API key",
    ),
    (
        "cloudflare-workers-ai",
        "Cloudflare Workers AI",
        "Cloudflare API key",
    ),
    ("deepseek", "DeepSeek", "DeepSeek API key"),
    ("fireworks", "Fireworks", "Fireworks API key"),
    ("free-pi", "FreePi", "FreePi token"),
    ("free-pi-defense", "FreePi Defense", "FreePi token"),
    ("google", "Google", "Gemini API key"),
    ("google-vertex", "Google Vertex AI", "Google Cloud API key"),
    ("github-copilot", "GitHub Copilot", "GitHub Copilot token"),
    ("radius", "Radius", "Radius API key"),
    ("typesafe", "TypeSafe", "TypeSafe API key"),
    ("groq", "Groq", "Groq API key"),
    ("huggingface", "Hugging Face", "Hugging Face token"),
    ("kimi-coding", "Kimi For Coding", "Kimi API key"),
    ("meta", "Meta", "Meta Model API key"),
    ("minimax", "MiniMax", "MiniMax API key"),
    ("minimax-cn", "MiniMax CN", "MiniMax CN API key"),
    ("mistral", "Mistral", "Mistral API key"),
    ("moonshotai", "Moonshot AI", "Moonshot AI API key"),
    ("moonshotai-cn", "Moonshot AI CN", "Moonshot AI API key"),
    ("nvidia", "NVIDIA", "NVIDIA API key"),
    ("openai", "OpenAI", "OpenAI API key"),
    ("opencode", "OpenCode Zen", "OpenCode API key"),
    ("opencode-go", "OpenCode Go", "OpenCode API key"),
    ("openrouter", "OpenRouter", "OpenRouter API key"),
    (
        "qwen-token-plan",
        "Qwen Token Plan",
        "Qwen Token Plan API key",
    ),
    (
        "qwen-token-plan-cn",
        "Qwen Token Plan CN",
        "Qwen Token Plan CN API key",
    ),
    (
        "qwen-token-plan-individual",
        "Qwen Token Plan Individual",
        "Qwen Token Plan Individual API key",
    ),
    ("together", "Together", "Together API key"),
    ("timp", "TIMP (TEE Inference)", "TIMP proxy token"),
    (
        "vercel-ai-gateway",
        "Vercel AI Gateway",
        "Vercel AI Gateway API key",
    ),
    ("xai", "xAI", "xAI API key"),
    ("xiaomi", "Xiaomi", "Xiaomi API key"),
    (
        "xiaomi-token-plan-ams",
        "Xiaomi Token Plan AMS",
        "Xiaomi Token Plan AMS API key",
    ),
    (
        "xiaomi-token-plan-cn",
        "Xiaomi Token Plan CN",
        "Xiaomi Token Plan CN API key",
    ),
    (
        "xiaomi-token-plan-sgp",
        "Xiaomi Token Plan SGP",
        "Xiaomi Token Plan SGP API key",
    ),
    ("zai", "Z.AI", "Z.AI API key"),
    ("zai-coding-cn", "Z.AI Coding CN", "Z.AI Coding CN API key"),
];

/// More providers Typo knows the address of: id, name, address, API format. Their models
/// are read from the provider when it is connected, so none are bundled.
#[rustfmt::skip]
pub(crate) const STOCK: &[(&str, &str, &str, &str)] = &[
    ("302ai", "302.AI", "https://api.302.ai/v1", "openai-completions"),
    ("abacus", "Abacus RouteLLM", "https://routellm.abacus.ai/v1", "openai-completions"),
    ("ai21", "AI21", "https://api.ai21.com/studio/v1", "openai-completions"),
    ("aihubmix", "AIHubMix", "https://aihubmix.com/v1", "openai-completions"),
    ("aimlapi", "AI/ML API", "https://api.aimlapi.com/v1", "openai-completions"),
    ("alibaba", "Alibaba Cloud (Qwen)", "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", "openai-completions"),
    ("alibaba-cn", "Alibaba Cloud CN (Qwen)", "https://dashscope.aliyuncs.com/compatible-mode/v1", "openai-completions"),
    ("alibaba-coding-plan", "Alibaba Coding Plan", "https://coding-intl.dashscope.aliyuncs.com/v1", "openai-completions"),
    ("amazon-nova", "Amazon Nova", "https://api.nova.amazon.com/v1", "openai-completions"),
    ("arcee", "Arcee AI", "https://api.arcee.ai/api/v1", "openai-completions"),
    ("berget", "Berget AI", "https://api.berget.ai/v1", "openai-completions"),
    ("byteplus", "BytePlus ModelArk", "https://ark.ap-southeast.bytepluses.com/api/v3", "openai-completions"),
    ("cheaperinference", "Cheaper Inference", "https://api.cheaperinference.com/v1", "openai-completions"),
    ("chutes", "Chutes", "https://llm.chutes.ai/v1", "openai-completions"),
    ("cohere", "Cohere", "https://api.cohere.ai/compatibility/v1", "openai-completions"),
    ("cortecs", "Cortecs", "https://api.cortecs.ai/v1", "openai-completions"),
    ("crusoe", "Crusoe Cloud", "https://api.inference.crusoecloud.com/v1", "openai-completions"),
    ("deepinfra", "DeepInfra", "https://api.deepinfra.com/v1/openai", "openai-completions"),
    ("digitalocean", "DigitalOcean", "https://inference.do-ai.run/v1", "openai-completions"),
    ("edenai", "Eden AI", "https://api.edenai.run/v3", "openai-completions"),
    ("evroc", "evroc", "https://models.think.evroc.com/v1", "openai-completions"),
    ("featherless", "Featherless", "https://api.featherless.ai/v1", "openai-completions"),
    ("friendli", "FriendliAI", "https://api.friendli.ai/serverless/v1", "openai-completions"),
    ("gmicloud", "GMI Cloud", "https://api.gmi-serving.com/v1", "openai-completions"),
    ("greenpt", "GreenPT", "https://api.greenpt.ai/v1", "openai-completions"),
    ("helicone", "Helicone", "https://ai-gateway.helicone.ai/v1", "openai-completions"),
    ("hetzner", "Hetzner", "https://inference.hetzner.com/v1", "openai-completions"),
    ("hpc-ai", "HPC-AI", "https://api.hpc-ai.com/inference/v1", "openai-completions"),
    ("hyperbolic", "Hyperbolic", "https://api.hyperbolic.xyz/v1", "openai-completions"),
    ("inception", "Inception", "https://api.inceptionlabs.ai/v1", "openai-completions"),
    ("inference-net", "Inference.net", "https://api.inference.net/v1", "openai-completions"),
    ("io-net", "io.net", "https://api.intelligence.io.solutions/api/v1", "openai-completions"),
    ("jan", "Jan", "http://127.0.0.1:1337/v1", "openai-completions"),
    ("kilo", "Kilo Gateway", "https://api.kilo.ai/api/gateway", "openai-completions"),
    ("llama-cpp", "llama.cpp server", "http://127.0.0.1:8080/v1", "openai-completions"),
    ("llmgateway", "LLM Gateway", "https://api.llmgateway.io/v1", "openai-completions"),
    ("lmstudio", "LM Studio", "http://127.0.0.1:1234/v1", "openai-completions"),
    ("longcat", "LongCat", "https://api.longcat.chat/openai", "openai-completions"),
    ("lyber", "Lyber (abliterated)", "https://api.lyber.ai/v1", "openai-completions"),
    ("modelscope", "ModelScope", "https://api-inference.modelscope.cn/v1", "openai-completions"),
    ("morph", "Morph", "https://api.morphllm.com/v1", "openai-completions"),
    ("nano-gpt", "NanoGPT", "https://nano-gpt.com/api/v1", "openai-completions"),
    ("nearai", "NEAR AI", "https://cloud-api.near.ai/v1", "openai-completions"),
    ("nebius", "Nebius Token Factory", "https://api.tokenfactory.nebius.com/v1", "openai-completions"),
    ("novita", "Novita AI", "https://api.novita.ai/openai/v1", "openai-completions"),
    ("nscale", "Nscale", "https://inference.api.nscale.com/v1", "openai-completions"),
    ("ollama", "Ollama", "http://127.0.0.1:11434/v1", "openai-completions"),
    ("ollama-cloud", "Ollama Cloud", "https://ollama.com/v1", "openai-completions"),
    ("opper", "Opper", "https://api.opper.ai/v3/compat", "openai-completions"),
    ("ovhcloud", "OVHcloud", "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1", "openai-completions"),
    ("parasail", "Parasail", "https://api.parasail.io/v1", "openai-completions"),
    ("perplexity", "Perplexity", "https://api.perplexity.ai/v1", "openai-responses"),
    ("phala", "Phala", "https://inference.phala.com/v1", "openai-completions"),
    ("poe", "Poe", "https://api.poe.com/v1", "openai-completions"),
    ("poolside", "Poolside", "https://inference.poolside.ai/v1", "openai-completions"),
    ("prime-intellect", "Prime Intellect", "https://api.pinference.ai/api/v1", "openai-completions"),
    ("qiniu", "Qiniu", "https://api.qnaigc.com/v1", "openai-completions"),
    ("regolo", "Regolo AI", "https://api.regolo.ai/v1", "openai-completions"),
    ("reka", "Reka", "https://api.reka.ai/v1", "openai-completions"),
    ("requesty", "Requesty", "https://router.requesty.ai/v1", "openai-completions"),
    ("sakana", "Sakana AI", "https://api.sakana.ai/v1", "openai-completions"),
    ("sambanova", "SambaNova", "https://api.sambanova.ai/v1", "openai-completions"),
    ("sarvam", "Sarvam AI", "https://api.sarvam.ai/v2", "openai-completions"),
    ("scaleway", "Scaleway", "https://api.scaleway.ai/v1", "openai-completions"),
    ("siliconflow", "SiliconFlow", "https://api.siliconflow.com/v1", "openai-completions"),
    ("siliconflow-cn", "SiliconFlow CN", "https://api.siliconflow.cn/v1", "openai-completions"),
    ("stackit", "STACKIT", "https://api.openai-compat.model-serving.eu01.onstackit.cloud/v1", "openai-completions"),
    ("stepfun", "StepFun", "https://api.stepfun.ai/v1", "openai-completions"),
    ("stepfun-cn", "StepFun CN", "https://api.stepfun.com/v1", "openai-completions"),
    ("surplusintelligence", "Surplus Intelligence", "https://api.surplusintelligence.ai/v1", "openai-completions"),
    ("synthetic", "Synthetic", "https://api.synthetic.new/openai/v1", "openai-completions"),
    ("tencent", "Tencent TokenHub", "https://tokenhub.tencentmaas.com/v1", "openai-completions"),
    ("tinfoil", "Tinfoil", "https://inference.tinfoil.sh/v1", "openai-completions"),
    ("upstage", "Upstage", "https://api.upstage.ai/v1", "openai-completions"),
    ("venice", "Venice AI", "https://api.venice.ai/api/v1", "openai-completions"),
    ("vllm", "vLLM", "http://127.0.0.1:8000/v1", "openai-completions"),
    ("volcengine", "Volcengine Ark", "https://ark.cn-beijing.volces.com/api/v3", "openai-completions"),
    ("vultr", "Vultr", "https://api.vultrinference.com/v1", "openai-completions"),
    ("wandb", "Weights & Biases", "https://api.inference.wandb.ai/v1", "openai-completions"),
    ("writer", "Writer", "https://api.writer.com/v1", "openai-completions"),
    ("zenmux", "ZenMux", "https://zenmux.ai/api/v1", "openai-completions"),
    ("zhipuai", "Zhipu AI (GLM)", "https://open.bigmodel.cn/api/paas/v4", "openai-completions"),
];

/// Other names people type for a provider. The search finds them, and an exact one opens it.
#[rustfmt::skip]
const ALSO: &[(&str, &[&str])] = &[
    ("alibaba", &["qwen", "dashscope", "aliyun"]),
    ("amazon-bedrock", &["aws", "bedrock"]),
    ("anthropic", &["claude", "sonnet", "opus", "haiku"]),
    ("azure-openai-responses", &["azure", "microsoft"]),
    ("github-copilot", &["copilot"]),
    ("google", &["gemini", "google gemini", "google ai studio"]),
    ("google-vertex", &["vertex", "gcp"]),
    ("huggingface", &["hf"]),
    ("kimi-coding", &["kimi code"]),
    ("lmstudio", &["lms"]),
    ("moonshotai", &["kimi", "moonshot"]),
    ("nvidia", &["nim"]),
    ("openai", &["chatgpt", "gpt"]),
    ("openai-codex", &["codex"]),
    ("together", &["together ai"]),
    ("vercel-ai-gateway", &["vercel"]),
    ("wandb", &["wandb", "w&b"]),
    ("xai", &["grok"]),
    ("zai", &["glm", "zhipu"]),
];

/// The words the search also finds a provider by.
pub(crate) fn also(id: &str) -> String {
    ALSO.iter().find(|(key, _)| *key == id).map_or_else(String::new, |(_, words)| words.join(" "))
}

/// Letters and digits only, so `deep-seek` and `Deep Seek` are `deepseek`.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The provider someone means by its ID, its name, or another name for it.
pub(crate) fn named(text: &str) -> Option<&'static str> {
    let text = squeeze(text);
    if text.is_empty() {
        return None;
    }
    let is = |name: &str| squeeze(name) == text;
    let known = || PROVIDERS.iter().map(|(id, name, _)| (*id, *name)).chain(STOCK.iter().map(|(id, name, ..)| (*id, *name)));
    known()
        .find(|(id, _)| is(id))
        .or_else(|| known().find(|(_, name)| is(name)))
        .map(|(id, _)| id)
        .or_else(|| ALSO.iter().find(|(_, words)| words.iter().any(|word| is(word))).map(|(id, _)| *id))
}

/// Where a provider hands out keys, and how its keys start when only its own do.
#[rustfmt::skip]
const KEYS: &[(&str, &str, &str)] = &[
    ("anthropic", "sk-ant-", "console.anthropic.com/settings/keys"),
    ("cerebras", "csk-", "cloud.cerebras.ai"),
    ("deepseek", "", "platform.deepseek.com/api_keys"),
    ("google", "AIza", "aistudio.google.com/apikey"),
    ("groq", "gsk_", "console.groq.com/keys"),
    ("huggingface", "hf_", "huggingface.co/settings/tokens"),
    ("mistral", "", "console.mistral.ai/api-keys"),
    ("nvidia", "nvapi-", "build.nvidia.com"),
    ("openai", "sk-proj-", "platform.openai.com/api-keys"),
    ("openrouter", "sk-or-", "openrouter.ai/keys"),
    ("perplexity", "pplx-", "perplexity.ai/settings/api"),
    ("xai", "xai-", "console.x.ai"),
];

pub(crate) fn key_page(id: &str) -> Option<&'static str> {
    KEYS.iter().find(|(key, ..)| *key == id).map(|(.., page)| *page)
}

/// Whether text starts the way a known provider's keys do.
pub(crate) fn has_key_prefix(text: &str) -> bool {
    text.starts_with("sk-") || KEYS.iter().any(|(_, prefix, _)| !prefix.is_empty() && text.starts_with(prefix))
}

/// The provider a pasted key belongs to, when that is clearly not `id`. Gateways that
/// accept other providers' keys are not in the table, so they are never second-guessed.
pub(crate) fn key_of_another(id: &str, key: &str) -> Option<&'static str> {
    KEYS.iter().find(|(known, ..)| *known == id)?;
    KEYS.iter()
        .find(|(_, prefix, _)| !prefix.is_empty() && key.starts_with(prefix))
        .filter(|(owner, ..)| *owner != id)
        .map(|(owner, ..)| display_name(owner))
}

/// A stock provider by its ID or name.
pub(crate) fn stock(text: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let text = text.trim();
    STOCK.iter().find(|(id, name, ..)| id.eq_ignore_ascii_case(text) || name.eq_ignore_ascii_case(text))
}

/// The name people know a provider by: the one they gave it in `models.json`, else `display_name`.
pub(crate) fn shown_name(id: &str) -> String {
    crate::resources::agent_dir()
        .and_then(|dir| crate::resources::config(&dir, "models.json"))
        .ok()
        .and_then(|config| config["providers"][id]["name"].as_str().map(str::to_owned))
        .map(|name| name.chars().filter(|ch| !ch.is_control()).collect::<String>())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| display_name(id).to_owned())
}

pub(crate) fn display_name(id: &str) -> &str {
    if id == "openai-codex" {
        return "OpenAI Codex";
    }
    if id == crate::claude_code::PROVIDER {
        return crate::claude_code::PROVIDER_NAME;
    }
    PROVIDERS
        .iter()
        .find_map(|&(key, name, _)| (key == id).then_some(name))
        .unwrap_or_else(|| STOCK.iter().find(|(key, ..)| *key == id).map_or(id, |(_, name, ..)| name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_names_and_spellings_find_the_provider() {
        for (typed, id) in [
            ("gemini", "google"), ("Grok", "xai"), ("groq", "groq"), ("deep-seek", "deepseek"), ("Deep Seek", "deepseek"),
            ("claude", "anthropic"), ("ChatGPT", "openai"), ("kimi", "moonshotai"), ("lm studio", "lmstudio"), ("open router", "openrouter"),
        ] {
            assert_eq!(named(typed), Some(id), "{typed}");
        }
        assert_eq!(named("acme"), None);
        assert_eq!(named(" - "), None);
    }

    #[test]
    fn a_key_for_another_provider_is_recognized() {
        assert_eq!(key_of_another("groq", "sk-or-v1-x"), Some("OpenRouter"));
        assert_eq!(key_of_another("deepseek", "sk-ant-api03-x"), Some("Anthropic"));
        assert_eq!(key_of_another("openai", "sk-legacy"), None);
        assert_eq!(key_of_another("groq", "gsk_x"), None);
        // A gateway may take anyone's key.
        assert_eq!(key_of_another("helicone", "sk-or-v1-x"), None);
    }

    #[test]
    fn stock_providers_are_unique_and_do_not_shadow_built_in_ones() {
        let mut seen = std::collections::HashSet::new();
        for (id, name, base, _) in STOCK {
            assert!(seen.insert(id.to_lowercase()), "{id}");
            assert!(!PROVIDERS.iter().any(|(known, known_name, _)| known == id || known_name == name), "{id}");
            let url = url::Url::parse(base).unwrap();
            assert!(url.scheme() == "https" || url.host_str() == Some("127.0.0.1"), "{base}");
            assert!(!base.ends_with('/'), "{base}");
        }
        assert_eq!(stock("DeepInfra").unwrap().0, "deepinfra");
        assert_eq!(display_name("wandb"), "Weights & Biases");
    }
}
