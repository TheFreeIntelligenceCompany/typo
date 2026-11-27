// Interactive OAuth flows for the built-in package SDK providers. Ported from
// Pi 1.0.0 packages/ai/src/auth/oauth/*.ts (MIT) so the extension-visible
// auth.oauth.login callback uses the same prompts, callback servers, device
// polling, request shapes and credentials as the official binary. Network
// access stays on the global fetch, which lets tests substitute a loopback
// implementation, while refresh continues through the native Rust transports.
const PI_BUILTIN_OAUTH_FLOWS = (() => {
    const LOGO_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 800" aria-hidden="true"><path fill="#F09082" d="M165.29 165.29H517.36V400H400V282.65H165.29Z"/><path fill="#4D9ABF" d="M165.29 282.65H282.65V400H400V517.36H282.65V634.72H165.29Z"/><path fill="#F1BE58" d="M517.36 400H634.72V634.72H517.36Z"/></svg>`;

    function escapeHtml(value) {
        return value
            .replaceAll("&", "&amp;")
            .replaceAll("<", "&lt;")
            .replaceAll(">", "&gt;")
            .replaceAll('"', "&quot;")
            .replaceAll("'", "&#39;");
    }

    function renderPage(options) {
        const title = escapeHtml(options.title);
        const heading = escapeHtml(options.heading);
        const message = escapeHtml(options.message);
        const details = options.details ? escapeHtml(options.details) : undefined;
        return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>${title}</title>
  <style>
    :root {
      --text: #fafafa;
      --text-dim: #a1a1aa;
      --page-bg: #09090b;
      --font-sans: ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, "Noto Sans", sans-serif, "Apple Color Emoji", "Segoe UI Emoji", "Segoe UI Symbol", "Noto Color Emoji";
      --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", monospace;
    }
    * { box-sizing: border-box; }
    html { color-scheme: dark; }
    body {
      margin: 0;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 24px;
      background: var(--page-bg);
      color: var(--text);
      font-family: var(--font-sans);
      text-align: center;
    }
    main {
      width: 100%;
      max-width: 560px;
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
    }
    .logo {
      width: 72px;
      height: 72px;
      display: block;
      margin-bottom: 24px;
    }
    h1 {
      margin: 0 0 10px;
      font-size: 28px;
      line-height: 1.15;
      font-weight: 650;
      color: var(--text);
    }
    p {
      margin: 0;
      line-height: 1.7;
      color: var(--text-dim);
      font-size: 15px;
    }
    .details {
      margin-top: 16px;
      font-family: var(--font-mono);
      font-size: 13px;
      color: var(--text-dim);
      white-space: pre-wrap;
      word-break: break-word;
    }
  </style>
</head>
<body>
  <main>
    <div class="logo">${LOGO_SVG}</div>
    <h1>${heading}</h1>
    <p>${message}</p>
    ${details ? `<div class="details">${details}</div>` : ""}
  </main>
</body>
</html>`;
    }

    function oauthSuccessHtml(message) {
        return renderPage({ title: "Authentication successful", heading: "Authentication successful", message });
    }

    function oauthErrorHtml(message, details) {
        return renderPage({ title: "Authentication failed", heading: "Authentication failed", message, details });
    }

    function providerEnv(name) {
        return (typeof process !== "undefined" ? process.env[name] : undefined) || undefined;
    }

    function base64urlEncode(bytes) {
        let binary = "";
        for (const byte of bytes) binary += String.fromCharCode(byte);
        return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "");
    }

    async function generatePKCE() {
        const verifierBytes = new Uint8Array(32);
        crypto.getRandomValues(verifierBytes);
        const verifier = base64urlEncode(verifierBytes);
        const data = new TextEncoder().encode(verifier);
        const hashBuffer = await crypto.subtle.digest("SHA-256", data);
        return { verifier, challenge: base64urlEncode(new Uint8Array(hashBuffer)) };
    }

    function randomHex(byteLength) {
        const bytes = new Uint8Array(byteLength);
        crypto.getRandomValues(bytes);
        return Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
    }

    function randomBase64Url(byteLength) {
        const bytes = new Uint8Array(byteLength);
        crypto.getRandomValues(bytes);
        return base64urlEncode(bytes);
    }

    const CANCEL_MESSAGE = "Login cancelled";
    const TIMEOUT_MESSAGE = "Device flow timed out";
    const SLOW_DOWN_TIMEOUT_MESSAGE =
        "Device flow timed out after one or more slow_down responses. This is often caused by clock drift in WSL or VM environments. Please sync or restart the VM clock and try again.";
    const MINIMUM_INTERVAL_MS = 1000;
    const DEFAULT_POLL_INTERVAL_SECONDS = 5;
    const SLOW_DOWN_INTERVAL_INCREMENT_MS = 5000;

    function abortableSleep(ms, signal, cancelMessage) {
        return new Promise((resolve, reject) => {
            if (signal.aborted) {
                reject(new Error(cancelMessage));
                return;
            }
            const onAbort = () => {
                clearTimeout(timeout);
                reject(new Error(cancelMessage));
            };
            const timeout = setTimeout(() => {
                signal.removeEventListener("abort", onAbort);
                resolve();
            }, ms);
            signal.addEventListener("abort", onAbort, { once: true });
        });
    }

    function sleep(ms, signal) {
        return new Promise((resolve, reject) => {
            if (signal?.aborted) {
                reject(signal.reason);
                return;
            }
            const onAbort = () => {
                clearTimeout(timeout);
                reject(signal.reason);
            };
            const timeout = setTimeout(() => {
                signal?.removeEventListener("abort", onAbort);
                resolve();
            }, ms);
            signal?.addEventListener("abort", onAbort, { once: true });
        });
    }

    async function pollOAuthDeviceCodeFlow(options) {
        const deadline = typeof options.expiresInSeconds === "number"
            ? Date.now() + options.expiresInSeconds * 1000
            : Number.POSITIVE_INFINITY;
        let intervalMs = Math.max(
            MINIMUM_INTERVAL_MS,
            Math.floor((options.intervalSeconds ?? DEFAULT_POLL_INTERVAL_SECONDS) * 1000),
        );
        let slowDownResponses = 0;
        if (options.waitBeforeFirstPoll) {
            const remainingMs = deadline - Date.now();
            if (remainingMs > 0) await abortableSleep(Math.min(intervalMs, remainingMs), options.signal, CANCEL_MESSAGE);
        }
        while (Date.now() < deadline) {
            if (options.signal.aborted) throw new Error(CANCEL_MESSAGE);
            const result = await options.poll();
            if (result.status === "complete") return result.value;
            if (result.status === "failed") throw new Error(result.message);
            if (result.status === "slow_down") {
                slowDownResponses += 1;
                intervalMs = typeof result.intervalSeconds === "number" &&
                    Number.isFinite(result.intervalSeconds) && result.intervalSeconds > 0
                    ? Math.max(MINIMUM_INTERVAL_MS, Math.floor(result.intervalSeconds * 1000))
                    : Math.max(MINIMUM_INTERVAL_MS, intervalMs + SLOW_DOWN_INTERVAL_INCREMENT_MS);
            }
            const remainingMs = deadline - Date.now();
            if (remainingMs <= 0) break;
            await abortableSleep(Math.min(intervalMs, remainingMs), options.signal, CANCEL_MESSAGE);
        }
        throw new Error(slowDownResponses > 0 ? SLOW_DOWN_TIMEOUT_MESSAGE : TIMEOUT_MESSAGE);
    }

    function sendPage(response, status, html) {
        response.writeHead(status, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
        response.end(html);
    }

    async function startOAuthCallbackServer(options) {
        const { createServer } = await import("node:http");
        const { providerName, signal } = options;
        if (signal?.aborted) throw new Error("Login cancelled");
        let resolveWait = () => {};
        let rejectWait = () => {};
        const waitPromise = new Promise((resolve, reject) => {
            resolveWait = resolve;
            rejectWait = reject;
        });
        waitPromise.catch(() => undefined);
        let claimed = false;
        let settled = false;
        let timer;
        const onAbort = () => finish({ error: new Error("Login cancelled") });
        const finish = (result) => {
            if (settled) return;
            settled = true;
            if (timer) clearTimeout(timer);
            signal?.removeEventListener("abort", onAbort);
            if ("error" in result) rejectWait(result.error);
            else resolveWait(result.value);
        };
        const server = createServer((request, response) => {
            void (async () => {
                const url = new URL(request.url ?? "/", "http://localhost");
                if (request.method !== "GET" || url.pathname !== options.path) {
                    sendPage(response, 404, oauthErrorHtml("Callback route not found."));
                    return;
                }
                if (options.state !== undefined && url.searchParams.get("state") !== options.state) {
                    sendPage(response, 400, oauthErrorHtml("State mismatch."));
                    return;
                }
                if (claimed || settled) {
                    sendPage(response, 409, oauthErrorHtml("This sign-in has already been handled."));
                    return;
                }
                const error = url.searchParams.get("error");
                if (error) {
                    const description = url.searchParams.get("error_description") ?? error;
                    sendPage(response, 400, oauthErrorHtml(`${providerName} authorization failed.`, description));
                    finish({ error: new Error(`${providerName} authorization failed: ${description}`) });
                    return;
                }
                const code = url.searchParams.get("code");
                if (!code) {
                    sendPage(response, 400, oauthErrorHtml("Missing authorization code."));
                    return;
                }
                claimed = true;
                try {
                    const value = await options.complete(code);
                    sendPage(response, 200, oauthSuccessHtml(`Signed in to ${providerName}. You may now close this page.`));
                    finish({ value });
                } catch (error) {
                    const failure = error instanceof Error ? error : new Error(String(error));
                    sendPage(response, 502, oauthErrorHtml(`${providerName} sign-in failed.`, failure.message));
                    finish({ error: failure });
                }
            })();
        });
        await new Promise((resolve, reject) => {
            server.once("error", reject);
            server.listen(options.port, options.host, () => {
                server.off("error", reject);
                resolve();
            });
        });
        const address = server.address();
        if (!address || typeof address === "string") {
            server.close();
            throw new Error("OAuth callback server did not bind to TCP");
        }
        server.on("error", error => finish({ error }));
        signal?.addEventListener("abort", onAbort, { once: true });
        if (options.timeoutMs !== undefined) {
            timer = setTimeout(() => finish({ error: new Error(`${providerName} sign-in timed out`) }), options.timeoutMs);
        }
        const redirectHost = options.redirectHost ?? options.host;
        return {
            redirectUri: `http://${redirectHost.includes(":") ? `[${redirectHost}]` : redirectHost}:${address.port}${options.path}`,
            wait: () => waitPromise,
            cancel: () => {
                if (!claimed) finish({ value: undefined });
            },
            close: () => {
                finish({ error: new Error("OAuth callback server closed") });
                server.close();
            },
        };
    }

    async function waitForCallbackOrManualInput(interaction, callback, prompt) {
        const manualAbort = new AbortController();
        let manualError;
        const manual = interaction
            .prompt({ type: "manual_code", ...prompt, signal: manualAbort.signal })
            .then(input => {
                callback?.cancel();
                return input;
            })
            .catch(error => {
                manualError = error instanceof Error ? error : new Error(String(error));
                callback?.cancel();
                return undefined;
            });
        try {
            const value = await callback?.wait();
            if (manualError) throw manualError;
            if (value !== undefined) return { type: "callback", value };
            const input = await manual;
            if (manualError) throw manualError;
            return { type: "manual", input: input ?? "" };
        } finally {
            manualAbort.abort();
        }
    }

    // Anthropic (Claude Pro/Max).
    const ANTHROPIC_CLIENT_ID = atob("OWQxYzI1MGEtZTYxYi00NGQ5LTg4ZWQtNTk0NGQxOTYyZjVl");
    const ANTHROPIC_AUTHORIZE_URL = "https://claude.ai/oauth/authorize";
    const ANTHROPIC_TOKEN_URL = "https://platform.claude.com/v1/oauth/token";
    const ANTHROPIC_CALLBACK_HOST = providerEnv("PI_OAUTH_CALLBACK_HOST") || "127.0.0.1";
    const ANTHROPIC_CALLBACK_PORT = 53692;
    const ANTHROPIC_CALLBACK_PATH = "/callback";
    const ANTHROPIC_REDIRECT_URI = `http://localhost:${ANTHROPIC_CALLBACK_PORT}${ANTHROPIC_CALLBACK_PATH}`;
    const ANTHROPIC_COPY_CODE_REDIRECT_URI = "https://platform.claude.com/oauth/code/callback";
    const ANTHROPIC_SCOPES =
        "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

    function anthropicParseAuthorizationInput(input) {
        const value = input.trim();
        if (!value) return {};
        try {
            const url = new URL(value);
            return {
                code: url.searchParams.get("code") ?? undefined,
                state: url.searchParams.get("state") ?? undefined,
            };
        } catch {}
        if (value.includes("#")) {
            const [code, state] = value.split("#", 2);
            return { code, state };
        }
        if (value.includes("code=")) {
            const params = new URLSearchParams(value);
            return {
                code: params.get("code") ?? undefined,
                state: params.get("state") ?? undefined,
            };
        }
        return { code: value };
    }

    function formatErrorDetails(error) {
        if (error instanceof Error) {
            const details = [`${error.name}: ${error.message}`];
            if (error.code) details.push(`code=${error.code}`);
            if (typeof error.errno !== "undefined") details.push(`errno=${String(error.errno)}`);
            if (typeof error.cause !== "undefined") details.push(`cause=${formatErrorDetails(error.cause)}`);
            if (error.stack) details.push(`stack=${error.stack}`);
            return details.join("; ");
        }
        return String(error);
    }

    async function anthropicPostJson(url, body, signal) {
        const response = await fetch(url, {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify(body),
            signal: AbortSignal.any([signal, AbortSignal.timeout(30_000)]),
        });
        const responseBody = await response.text();
        if (!response.ok) {
            throw new Error(`HTTP request failed. status=${response.status}; url=${url}; body=${responseBody}`);
        }
        return responseBody;
    }

    async function anthropicExchangeAuthorizationCode(code, state, verifier, redirectUri, signal) {
        let responseBody;
        try {
            responseBody = await anthropicPostJson(ANTHROPIC_TOKEN_URL, {
                grant_type: "authorization_code",
                client_id: ANTHROPIC_CLIENT_ID,
                code,
                state,
                redirect_uri: redirectUri,
                code_verifier: verifier,
            }, signal);
        } catch (error) {
            throw new Error(
                `Token exchange request failed. url=${ANTHROPIC_TOKEN_URL}; redirect_uri=${redirectUri}; response_type=authorization_code; details=${formatErrorDetails(error)}`,
            );
        }
        let tokenData;
        try {
            tokenData = JSON.parse(responseBody);
        } catch (error) {
            throw new Error(
                `Token exchange returned invalid JSON. url=${ANTHROPIC_TOKEN_URL}; body=${responseBody}; details=${formatErrorDetails(error)}`,
            );
        }
        return {
            type: "oauth",
            refresh: tokenData.refresh_token,
            access: tokenData.access_token,
            expires: Date.now() + tokenData.expires_in * 1000 - 5 * 60 * 1000,
        };
    }

    async function anthropicLoginBrowser(interaction) {
        const { verifier, challenge } = await generatePKCE();
        const callback = await startOAuthCallbackServer({
            providerName: "Anthropic",
            host: ANTHROPIC_CALLBACK_HOST,
            port: ANTHROPIC_CALLBACK_PORT,
            path: ANTHROPIC_CALLBACK_PATH,
            state: verifier,
            complete: async code => code,
            signal: interaction.signal,
        }).catch(() => undefined);
        try {
            const authParams = new URLSearchParams({
                code: "true",
                client_id: ANTHROPIC_CLIENT_ID,
                response_type: "code",
                redirect_uri: ANTHROPIC_REDIRECT_URI,
                scope: ANTHROPIC_SCOPES,
                code_challenge: challenge,
                code_challenge_method: "S256",
                state: verifier,
            });
            interaction.notify({
                type: "auth_url",
                url: `${ANTHROPIC_AUTHORIZE_URL}?${authParams.toString()}`,
                instructions:
                    "Complete login in your browser. If the browser is on another machine, paste the final redirect URL here.",
            });
            const result = await waitForCallbackOrManualInput(interaction, callback, {
                message: "Complete login in your browser, or paste the authorization code / redirect URL here:",
                placeholder: ANTHROPIC_REDIRECT_URI,
            });
            let code;
            let state = verifier;
            if (result.type === "callback") {
                code = result.value;
            } else {
                const parsed = anthropicParseAuthorizationInput(result.input);
                if (parsed.state && parsed.state !== verifier) throw new Error("OAuth state mismatch");
                code = parsed.code;
                state = parsed.state ?? verifier;
            }
            if (!code) throw new Error("Missing authorization code");
            interaction.notify({ type: "progress", message: "Exchanging authorization code for tokens..." });
            return await anthropicExchangeAuthorizationCode(code, state, verifier, ANTHROPIC_REDIRECT_URI, interaction.signal);
        } finally {
            callback?.close();
        }
    }

    async function anthropicLoginCopyCode(interaction) {
        const { verifier, challenge } = await generatePKCE();
        const authParams = new URLSearchParams({
            code: "true",
            client_id: ANTHROPIC_CLIENT_ID,
            response_type: "code",
            redirect_uri: ANTHROPIC_COPY_CODE_REDIRECT_URI,
            scope: ANTHROPIC_SCOPES,
            code_challenge: challenge,
            code_challenge_method: "S256",
            state: verifier,
        });
        interaction.notify({
            type: "auth_url",
            url: `${ANTHROPIC_AUTHORIZE_URL}?${authParams.toString()}`,
            instructions: "Complete login in your browser, then copy the code Anthropic shows and paste it here.",
        });
        const input = await interaction.prompt({
            type: "manual_code",
            message: "Paste the code Anthropic shows after you sign in:",
            placeholder: "code#state",
            signal: interaction.signal,
        });
        const parsed = anthropicParseAuthorizationInput(input);
        if (parsed.state && parsed.state !== verifier) throw new Error("OAuth state mismatch");
        if (!parsed.code) throw new Error("Missing authorization code");
        interaction.notify({ type: "progress", message: "Exchanging authorization code for tokens..." });
        return await anthropicExchangeAuthorizationCode(
            parsed.code,
            parsed.state ?? verifier,
            verifier,
            ANTHROPIC_COPY_CODE_REDIRECT_URI,
            interaction.signal,
        );
    }

    const anthropicOAuth = {
        name: "Anthropic (Claude Pro/Max)",
        isSubscription: true,
        async login(interaction) {
            const method = await interaction.prompt({
                type: "select",
                message: "Select Anthropic login method:",
                options: [
                    { id: "browser", label: "Browser login (default)" },
                    { id: "copy_code", label: "Copy code login (headless)" },
                ],
            });
            if (method === "copy_code") return anthropicLoginCopyCode(interaction);
            if (method !== "browser") throw new Error(`Unknown Anthropic login method: ${method}`);
            return anthropicLoginBrowser(interaction);
        },
        async refresh(credential, signal) {
            let responseBody;
            try {
                responseBody = await anthropicPostJson(ANTHROPIC_TOKEN_URL, {
                    grant_type: "refresh_token",
                    client_id: ANTHROPIC_CLIENT_ID,
                    refresh_token: credential.refresh,
                }, signal);
            } catch (error) {
                throw new Error(
                    `Anthropic token refresh request failed. url=${ANTHROPIC_TOKEN_URL}; details=${formatErrorDetails(error)}`,
                );
            }
            let data;
            try {
                data = JSON.parse(responseBody);
            } catch (error) {
                throw new Error(
                    `Anthropic token refresh returned invalid JSON. url=${ANTHROPIC_TOKEN_URL}; body=${responseBody}; details=${formatErrorDetails(error)}`,
                );
            }
            return {
                type: "oauth",
                refresh: data.refresh_token,
                access: data.access_token,
                expires: Date.now() + data.expires_in * 1000 - 5 * 60 * 1000,
            };
        },
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // OpenRouter: code exchange returns a permanent API key.
    const OPENROUTER_AUTHORIZE_URL = "https://openrouter.ai/auth";
    const OPENROUTER_TOKEN_URL = "https://openrouter.ai/api/v1/auth/keys";
    const OPENROUTER_LOGIN_TIMEOUT_MS = 5 * 60 * 1000;
    const OPENROUTER_TOKEN_EXCHANGE_TIMEOUT_MS = 30_000;

    function openrouterCallbackHost() {
        return providerEnv("PI_OAUTH_CALLBACK_HOST") || "127.0.0.1";
    }

    function openrouterParseAuthorizationInput(input) {
        const value = input.trim();
        if (!value) return undefined;
        try {
            return new URL(value).searchParams.get("code") ?? undefined;
        } catch {}
        if (value.includes("code=")) return new URLSearchParams(value).get("code") ?? undefined;
        return value;
    }

    function openrouterErrorDetail(body) {
        if (typeof body.error_description === "string") return body.error_description;
        if (typeof body.message === "string") return body.message;
        if (typeof body.error === "string") return body.error;
        if (body.error && typeof body.error === "object" && !Array.isArray(body.error)) {
            const message = body.error.message;
            if (typeof message === "string") return message;
        }
        return undefined;
    }

    async function openrouterExchangeAuthorizationCode(code, verifier, signal) {
        if (signal.aborted) throw new Error("Login cancelled");
        const controller = new AbortController();
        const onAbort = () => controller.abort(signal.reason);
        signal.addEventListener("abort", onAbort, { once: true });
        const timeout = setTimeout(
            () => controller.abort(new Error("OpenRouter OAuth token exchange timed out")),
            OPENROUTER_TOKEN_EXCHANGE_TIMEOUT_MS,
        );
        let response;
        let body = {};
        try {
            response = await fetch(OPENROUTER_TOKEN_URL, {
                method: "POST",
                headers: { accept: "application/json", "content-type": "application/json" },
                body: JSON.stringify({ code, code_verifier: verifier, code_challenge_method: "S256" }),
                signal: controller.signal,
            });
            try {
                const parsed = await response.json();
                if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) body = parsed;
            } catch {
                if (response.ok) throw new Error("OpenRouter OAuth returned invalid JSON");
            }
        } catch (error) {
            if (signal.aborted) throw new Error("Login cancelled");
            if (controller.signal.aborted) throw new Error("OpenRouter OAuth token exchange timed out");
            throw error;
        } finally {
            clearTimeout(timeout);
            signal.removeEventListener("abort", onAbort);
        }
        if (!response.ok) {
            const detail = openrouterErrorDetail(body);
            throw new Error(`OpenRouter OAuth key exchange failed (HTTP ${response.status})${detail ? `: ${detail}` : ""}`);
        }
        if (typeof body.key !== "string" || body.key.length === 0) {
            throw new Error('OpenRouter OAuth response carries no "key"');
        }
        return { type: "oauth", access: body.key, refresh: "", expires: Number.MAX_SAFE_INTEGER };
    }

    async function openrouterLogin(interaction) {
        const { verifier, challenge } = await generatePKCE();
        const callback = await startOAuthCallbackServer({
            providerName: "OpenRouter",
            host: openrouterCallbackHost(),
            port: 0,
            path: `/oauth/callback/${crypto.randomUUID()}`,
            complete: code => openrouterExchangeAuthorizationCode(code, verifier, interaction.signal),
            signal: interaction.signal,
            timeoutMs: OPENROUTER_LOGIN_TIMEOUT_MS,
        });
        try {
            const authorizeUrl = new URL(OPENROUTER_AUTHORIZE_URL);
            authorizeUrl.search = new URLSearchParams({
                callback_url: callback.redirectUri,
                code_challenge: challenge,
                code_challenge_method: "S256",
            }).toString();
            interaction.notify({
                type: "progress",
                message: `Listening for OpenRouter OAuth callback on ${callback.redirectUri}`,
            });
            interaction.notify({
                type: "auth_url",
                url: authorizeUrl.toString(),
                instructions:
                    "Complete sign-in in your browser. If the browser is on another machine, paste the final redirect URL here.",
            });
            const result = await waitForCallbackOrManualInput(interaction, callback, {
                message: "Complete sign-in in your browser, or paste the authorization code / redirect URL here:",
                placeholder: callback.redirectUri,
            });
            if (result.type === "callback") return result.value;
            const code = openrouterParseAuthorizationInput(result.input);
            if (!code) throw new Error("Missing authorization code");
            interaction.notify({ type: "progress", message: "Exchanging authorization code for an API key..." });
            return await openrouterExchangeAuthorizationCode(code, verifier, interaction.signal);
        } finally {
            callback.close();
        }
    }

    const openrouterOAuth = {
        name: "OpenRouter OAuth",
        loginLabel: "Sign in with OpenRouter",
        login: openrouterLogin,
        async refresh(credential) {
            return credential;
        },
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // Kimi Code (RFC 8628 device authorization).
    const KIMI_CLIENT_ID = "17e5f671-d194-4dfb-9706-5516cb48c098";
    const KIMI_DEFAULT_OAUTH_HOST = "https://auth.kimi.com";
    const KIMI_DEVICE_CODE_TIMEOUT_SECONDS = 15 * 60;
    const KIMI_DEFAULT_POLL_INTERVAL_SECONDS = 5;
    const KIMI_REQUEST_TIMEOUT_MS = 30 * 1000;

    function kimiOauthHost() {
        const override = providerEnv("KIMI_CODE_OAUTH_HOST") || providerEnv("KIMI_OAUTH_HOST");
        return (override || KIMI_DEFAULT_OAUTH_HOST).replace(/\/+$/, "");
    }

    function kimiRequestSignal(signal) {
        return AbortSignal.any([AbortSignal.timeout(KIMI_REQUEST_TIMEOUT_MS), signal]);
    }

    function formUrlEncode(fields) {
        return new URLSearchParams(fields).toString();
    }

    async function readJsonObject(response) {
        try {
            const json = await response.json();
            return json && typeof json === "object" ? json : null;
        } catch {
            return null;
        }
    }

    function trustedHttpUrl(value) {
        if (typeof value !== "string" || !value) return null;
        try {
            const url = new URL(value);
            if (url.protocol !== "https:" && url.protocol !== "http:") return null;
            return url.href;
        } catch {
            return null;
        }
    }

    async function kimiStartDeviceAuthorization(oauthHost, signal) {
        const response = await fetch(`${oauthHost}/api/oauth/device_authorization`, {
            method: "POST",
            headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
            body: formUrlEncode({ client_id: KIMI_CLIENT_ID }),
            signal: kimiRequestSignal(signal),
        });
        if (!response.ok) {
            const text = await response.text().catch(() => "");
            throw new Error(`Kimi Code device authorization failed with status ${response.status}${text ? `: ${text}` : ""}`);
        }
        const json = await readJsonObject(response);
        const deviceCode = json?.device_code;
        const userCode = json?.user_code;
        const verificationUri = json?.verification_uri;
        const verificationUriComplete = json?.verification_uri_complete;
        if (
            typeof deviceCode !== "string" ||
            typeof userCode !== "string" ||
            typeof verificationUri !== "string" ||
            typeof verificationUriComplete !== "string" ||
            !trustedHttpUrl(verificationUriComplete) ||
            !trustedHttpUrl(verificationUri)
        ) {
            throw new Error(`Invalid Kimi Code device authorization response: ${JSON.stringify(json)}`);
        }
        const interval = json?.interval;
        const expiresIn = json?.expires_in;
        return {
            deviceCode,
            userCode,
            verificationUri,
            verificationUriComplete,
            intervalSeconds:
                typeof interval === "number" && Number.isFinite(interval) && interval > 0
                    ? interval
                    : KIMI_DEFAULT_POLL_INTERVAL_SECONDS,
            expiresInSeconds:
                typeof expiresIn === "number" && Number.isFinite(expiresIn) && expiresIn > 0
                    ? expiresIn
                    : KIMI_DEVICE_CODE_TIMEOUT_SECONDS,
        };
    }

    function kimiParseTokenResponse(json, operation) {
        const accessToken = json?.access_token;
        const refreshToken = json?.refresh_token;
        const expiresIn = json?.expires_in;
        if (
            typeof accessToken !== "string" ||
            !accessToken ||
            typeof refreshToken !== "string" ||
            !refreshToken ||
            typeof expiresIn !== "number" ||
            !Number.isFinite(expiresIn) ||
            expiresIn <= 0
        ) {
            throw new Error(`Kimi Code token ${operation} response missing fields: ${JSON.stringify(json)}`);
        }
        return { access: accessToken, refresh: refreshToken, expires: Date.now() + expiresIn * 1000 };
    }

    async function kimiPollForToken(oauthHost, device, signal) {
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: device.expiresInSeconds,
            waitBeforeFirstPoll: true,
            signal,
            poll: async () => {
                const response = await fetch(`${oauthHost}/api/oauth/token`, {
                    method: "POST",
                    headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
                    body: formUrlEncode({
                        client_id: KIMI_CLIENT_ID,
                        device_code: device.deviceCode,
                        grant_type: "urn:ietf:params:oauth:grant-type:device_code",
                    }),
                    signal: kimiRequestSignal(signal),
                });
                if (response.status >= 500) {
                    const text = await response.text().catch(() => "");
                    return {
                        status: "failed",
                        message: `Kimi Code device token request failed with status ${response.status}${text ? `: ${text}` : ""}`,
                    };
                }
                const json = await readJsonObject(response);
                if (response.ok && typeof json?.access_token === "string") {
                    try {
                        return { status: "complete", value: kimiParseTokenResponse(json, "poll") };
                    } catch (error) {
                        return { status: "failed", message: error instanceof Error ? error.message : String(error) };
                    }
                }
                const error = json?.error;
                const description = typeof json?.error_description === "string" ? `: ${json.error_description}` : "";
                if (error === "authorization_pending") return { status: "pending" };
                if (error === "slow_down") {
                    const interval = json?.interval;
                    return {
                        status: "slow_down",
                        intervalSeconds: typeof interval === "number" && interval > 0 ? interval : undefined,
                    };
                }
                if (error === "expired_token") {
                    return { status: "failed", message: "Kimi Code device authorization expired. Please restart login." };
                }
                if (error === "access_denied") return { status: "failed", message: "Kimi Code login was denied." };
                return {
                    status: "failed",
                    message: `Kimi Code device token request failed (status ${response.status})${typeof error === "string" ? `: ${error}${description}` : ""}`,
                };
            },
        });
    }

    async function kimiLogin(interaction) {
        const oauthHost = kimiOauthHost();
        const device = await kimiStartDeviceAuthorization(oauthHost, interaction.signal);
        interaction.notify({
            type: "device_code",
            userCode: device.userCode,
            verificationUri: device.verificationUriComplete,
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: device.expiresInSeconds,
        });
        const token = await kimiPollForToken(oauthHost, device, interaction.signal);
        return { type: "oauth", access: token.access, refresh: token.refresh, expires: token.expires };
    }

    const kimiCodingOAuth = {
        name: "Kimi Code (subscription)",
        isSubscription: true,
        loginLabel: "Sign in with Kimi Code",
        login: kimiLogin,
        async refresh(credential, signal) {
            const oauthHost = kimiOauthHost();
            let lastError;
            for (let attempt = 0; attempt <= 3; attempt++) {
                if (attempt > 0) await sleep(1000 * 2 ** (attempt - 1), signal);
                if (signal.aborted) throw new Error("Kimi Code token refresh aborted");
                let response;
                try {
                    response = await fetch(`${oauthHost}/api/oauth/token`, {
                        method: "POST",
                        headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
                        body: formUrlEncode({
                            client_id: KIMI_CLIENT_ID,
                            grant_type: "refresh_token",
                            refresh_token: credential.refresh,
                        }),
                        signal: kimiRequestSignal(signal),
                    });
                } catch (error) {
                    lastError = error instanceof Error ? error : new Error(String(error));
                    continue;
                }
                const json = await readJsonObject(response);
                if (response.ok) {
                    return { type: "oauth", ...kimiParseTokenResponse(json, "refresh") };
                }
                if (response.status === 401 || response.status === 403 || json?.error === "invalid_grant") {
                    const description = typeof json?.error_description === "string" ? `: ${json.error_description}` : "";
                    throw new Error(`Kimi Code token refresh unauthorized (status ${response.status})${description}`);
                }
                if ((response.status === 429 || response.status >= 500) && attempt < 3) {
                    lastError = new Error(`Kimi Code token refresh failed with status ${response.status}`);
                    continue;
                }
                const text = JSON.stringify(json);
                throw new Error(`Kimi Code token refresh failed with status ${response.status}${text ? `: ${text}` : ""}`);
            }
            throw lastError ?? new Error("Kimi Code token refresh failed");
        },
        async toAuth(credential) {
            return { headers: { Authorization: `Bearer ${credential.access}` } };
        },
    };

    // Meta: device authorization then a Model API key mint.
    const META_CLIENT_ID = "1031625952748946";
    const META_AUTH_HOST = "https://auth.meta.com";
    const META_DEVICE_AUTHORIZATION_URL = `${META_AUTH_HOST}/oidc/device/authorization/`;
    const META_DEVICE_TOKEN_URL = `${META_AUTH_HOST}/oidc/device/token/`;
    const META_API_KEY_MINT_URL = "https://api.meta.ai/muse-code/key";
    const META_API_KEY_LIFETIME_MS = 24 * 60 * 60 * 1000;
    const META_REQUEST_TIMEOUT_MS = 30 * 1000;

    function metaRequestSignal(signal) {
        return AbortSignal.any([AbortSignal.timeout(META_REQUEST_TIMEOUT_MS), signal]);
    }

    function metaErrorDetail(json) {
        for (const key of ["error_description", "detail", "message", "error"]) {
            const value = json?.[key];
            if (typeof value === "string" && value.trim()) return `: ${value.trim()}`;
        }
        return "";
    }

    function positiveNumber(value) {
        return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : undefined;
    }

    async function metaStartDeviceAuthorization(signal) {
        const response = await fetch(META_DEVICE_AUTHORIZATION_URL, {
            method: "POST",
            headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
            body: new URLSearchParams({ client_id: META_CLIENT_ID }).toString(),
            signal: metaRequestSignal(signal),
        });
        const json = await readJsonObject(response);
        if (!response.ok) {
            throw new Error(`Meta device authorization failed with status ${response.status}${metaErrorDetail(json)}`);
        }
        const deviceCode = json?.device_code;
        const userCode = json?.user_code;
        const verificationUri = trustedHttpUrl(json?.verification_uri_complete) ?? trustedHttpUrl(json?.verification_uri);
        if (typeof deviceCode !== "string" || !deviceCode || typeof userCode !== "string" || !userCode || !verificationUri) {
            throw new Error(`Invalid Meta device authorization response: ${JSON.stringify(json)}`);
        }
        return {
            deviceCode,
            userCode,
            verificationUri,
            intervalSeconds: positiveNumber(json?.interval),
            expiresInSeconds: positiveNumber(json?.expires_in),
        };
    }

    async function metaPollForIdentityToken(device, signal) {
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: device.expiresInSeconds,
            waitBeforeFirstPoll: true,
            signal,
            poll: async () => {
                const response = await fetch(META_DEVICE_TOKEN_URL, {
                    method: "POST",
                    headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
                    body: new URLSearchParams({
                        grant_type: "urn:ietf:params:oauth:grant-type:device_code",
                        device_code: device.deviceCode,
                        client_id: META_CLIENT_ID,
                    }).toString(),
                    signal: metaRequestSignal(signal),
                });
                const json = await readJsonObject(response);
                if (response.ok && typeof json?.access_token === "string" && json.access_token) {
                    return { status: "complete", value: json.access_token };
                }
                switch (json?.error) {
                    case "authorization_pending":
                        return { status: "pending" };
                    case "slow_down":
                        return { status: "slow_down", intervalSeconds: positiveNumber(json?.interval) };
                    case "access_denied":
                        return { status: "failed", message: "Meta login was denied." };
                    case "expired_token":
                        return { status: "failed", message: "Meta device authorization expired. Please restart login." };
                    default:
                        return {
                            status: "failed",
                            message: `Meta device token request failed with status ${response.status}${metaErrorDetail(json)}`,
                        };
                }
            },
        });
    }

    async function metaMintApiKey(identityToken, signal) {
        const response = await fetch(META_API_KEY_MINT_URL, {
            method: "POST",
            headers: {
                Accept: "application/json",
                Authorization: `Bearer ${identityToken}`,
                "Content-Type": "application/json",
                "x-api-version": "1.0.0",
            },
            body: "{}",
            signal: metaRequestSignal(signal),
        });
        const json = await readJsonObject(response);
        if (response.status === 401 || response.status === 403) {
            throw new Error(
                `Meta session expired (status ${response.status}). Run \`/login meta\` to sign in again.${metaErrorDetail(json)}`,
            );
        }
        if (!response.ok) {
            throw new Error(`Meta API key mint failed with status ${response.status}${metaErrorDetail(json)}`);
        }
        const apiKey = json?.api_key;
        if (typeof apiKey !== "string" || !apiKey) {
            const actionUrl = trustedHttpUrl(json?.action_url);
            throw new Error(`Meta did not issue an API key.${actionUrl ? ` Complete setup at ${actionUrl}` : ""}`);
        }
        return { type: "oauth", refresh: identityToken, access: apiKey, expires: Date.now() + META_API_KEY_LIFETIME_MS };
    }

    async function metaLogin(interaction) {
        try {
            const device = await metaStartDeviceAuthorization(interaction.signal);
            interaction.notify({
                type: "device_code",
                userCode: device.userCode,
                verificationUri: device.verificationUri,
                intervalSeconds: device.intervalSeconds,
                expiresInSeconds: device.expiresInSeconds,
            });
            const identityToken = await metaPollForIdentityToken(device, interaction.signal);
            interaction.notify({ type: "progress", message: "Enabling Meta Model API access..." });
            return await metaMintApiKey(identityToken, interaction.signal);
        } catch (error) {
            if (interaction.signal.aborted) throw new Error("Login cancelled");
            throw error;
        }
    }

    const metaOAuth = {
        name: "Meta (Muse subscription)",
        isSubscription: true,
        loginLabel: "Sign in with Meta",
        login: metaLogin,
        refresh: (credential, signal) => metaMintApiKey(credential.refresh, signal),
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // xAI device-code flow.
    const XAI_CLIENT_ID = "b1a00492-073a-47ea-816f-4c329264a828";
    const XAI_SCOPE = "openid profile email offline_access grok-cli:access api:access";
    const XAI_DEVICE_CODE_URL = "https://auth.x.ai/oauth2/device/code";
    const XAI_TOKEN_URL = "https://auth.x.ai/oauth2/token";
    const XAI_REFRESH_SKEW_MS = 5 * 60 * 1000;
    const XAI_DEFAULT_TOKEN_LIFETIME_SECONDS = 3600;

    function xaiRequiredString(body, field) {
        const value = body[field];
        if (typeof value !== "string" || value.length === 0) {
            throw new Error(`Invalid xAI OAuth response field: ${field}`);
        }
        return value;
    }

    function xaiPositiveNumber(body, field) {
        const value = body[field];
        if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
            throw new Error(`Invalid xAI OAuth response field: ${field}`);
        }
        return value;
    }

    function xaiValidateVerificationUri(raw) {
        let url;
        try {
            url = new URL(raw);
        } catch {
            throw new Error("Untrusted verification URI in xAI OAuth response");
        }
        if (url.protocol !== "https:") throw new Error("Untrusted verification URI in xAI OAuth response");
        return url.href;
    }

    async function xaiPostForm(url, fields, signal) {
        let response;
        try {
            response = await fetch(url, {
                method: "POST",
                headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded" },
                body: new URLSearchParams(fields),
                signal,
            });
        } catch (error) {
            if (signal.aborted) throw new Error("Login cancelled");
            throw error;
        }
        let body;
        try {
            const parsed = await response.json();
            body = parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : {};
        } catch {
            if (signal.aborted) throw new Error("Login cancelled");
            throw new Error(`xAI OAuth returned invalid JSON (HTTP ${response.status})`);
        }
        return { ok: response.ok, status: response.status, body };
    }

    function xaiRequestFailure(action, response) {
        const error = typeof response.body.error === "string" ? response.body.error : undefined;
        const description =
            typeof response.body.error_description === "string" ? response.body.error_description : undefined;
        const detail = [error, description].filter(Boolean).join(": ");
        return new Error(`xAI OAuth ${action} failed (HTTP ${response.status})${detail ? `: ${detail}` : ""}`);
    }

    function xaiParseDeviceCode(body) {
        const interval = body.interval;
        const intervalSeconds = typeof interval === "number" && Number.isFinite(interval) && interval > 0 ? interval : undefined;
        const verificationUriComplete =
            typeof body.verification_uri_complete === "string" && body.verification_uri_complete.length > 0
                ? xaiValidateVerificationUri(body.verification_uri_complete)
                : undefined;
        return {
            deviceCode: xaiRequiredString(body, "device_code"),
            userCode: xaiRequiredString(body, "user_code"),
            verificationUri: xaiValidateVerificationUri(xaiRequiredString(body, "verification_uri")),
            verificationUriComplete,
            intervalSeconds,
            expiresInSeconds: xaiPositiveNumber(body, "expires_in"),
        };
    }

    function xaiCredentialsFromTokenResponse(body, previousRefreshToken) {
        const access = xaiRequiredString(body, "access_token");
        const refresh = body.refresh_token === undefined && previousRefreshToken
            ? previousRefreshToken
            : xaiRequiredString(body, "refresh_token");
        const expiresInSeconds = body.expires_in === undefined
            ? XAI_DEFAULT_TOKEN_LIFETIME_SECONDS
            : xaiPositiveNumber(body, "expires_in");
        return {
            type: "oauth",
            access,
            refresh,
            expires: Date.now() + expiresInSeconds * 1000 - XAI_REFRESH_SKEW_MS,
        };
    }

    async function xaiRequestDeviceCode(signal) {
        const response = await xaiPostForm(XAI_DEVICE_CODE_URL, {
            client_id: XAI_CLIENT_ID,
            scope: XAI_SCOPE,
            referrer: "pi",
        }, signal);
        if (!response.ok) throw xaiRequestFailure("device authorization", response);
        return xaiParseDeviceCode(response.body);
    }

    async function xaiPollForTokens(device, signal) {
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: device.expiresInSeconds,
            waitBeforeFirstPoll: true,
            signal,
            poll: async () => {
                const response = await xaiPostForm(XAI_TOKEN_URL, {
                    grant_type: "urn:ietf:params:oauth:grant-type:device_code",
                    client_id: XAI_CLIENT_ID,
                    device_code: device.deviceCode,
                }, signal);
                if (response.ok) {
                    return { status: "complete", value: xaiCredentialsFromTokenResponse(response.body) };
                }
                const error = response.body.error;
                if (error === "authorization_pending") return { status: "pending" };
                if (error === "slow_down") {
                    const interval = response.body.interval;
                    return { status: "slow_down", intervalSeconds: typeof interval === "number" ? interval : undefined };
                }
                if (error === "access_denied" || error === "authorization_denied") {
                    return { status: "failed", message: "xAI device authorization was denied" };
                }
                if (error === "expired_token") return { status: "failed", message: "xAI device code expired" };
                return { status: "failed", message: xaiRequestFailure("device token polling", response).message };
            },
        });
    }

    async function xaiLogin(interaction) {
        const device = await xaiRequestDeviceCode(interaction.signal);
        interaction.notify({
            type: "device_code",
            userCode: device.userCode,
            verificationUri: device.verificationUriComplete ?? device.verificationUri,
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: device.expiresInSeconds,
        });
        return xaiPollForTokens(device, interaction.signal);
    }

    const xaiOAuth = {
        name: "xAI (Grok/X subscription)",
        isSubscription: true,
        loginLabel: "Sign in with SuperGrok or X Premium",
        login: xaiLogin,
        async refresh(credential, signal) {
            const response = await xaiPostForm(XAI_TOKEN_URL, {
                grant_type: "refresh_token",
                client_id: XAI_CLIENT_ID,
                refresh_token: credential.refresh,
            }, signal);
            if (!response.ok) throw xaiRequestFailure("token refresh", response);
            return xaiCredentialsFromTokenResponse(response.body, credential.refresh);
        },
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // OpenAI Codex legacy flow.
    const CODEX_CLIENT_ID = "app_EMoamEEZ73f0CkXaXp7hrann";
    const CODEX_AUTH_BASE_URL = "https://auth.openai.com";
    const CODEX_AUTHORIZE_URL = `${CODEX_AUTH_BASE_URL}/oauth/authorize`;
    const CODEX_TOKEN_URL = `${CODEX_AUTH_BASE_URL}/oauth/token`;
    const CODEX_REDIRECT_URI = "http://localhost:1455/auth/callback";
    const CODEX_DEVICE_USER_CODE_URL = `${CODEX_AUTH_BASE_URL}/api/accounts/deviceauth/usercode`;
    const CODEX_DEVICE_TOKEN_URL = `${CODEX_AUTH_BASE_URL}/api/accounts/deviceauth/token`;
    const CODEX_DEVICE_VERIFICATION_URI = `${CODEX_AUTH_BASE_URL}/codex/device`;
    const CODEX_DEVICE_REDIRECT_URI = `${CODEX_AUTH_BASE_URL}/deviceauth/callback`;
    const CODEX_DEVICE_CODE_TIMEOUT_SECONDS = 15 * 60;
    const CODEX_SCOPE = "openid profile email offline_access";
    const CODEX_JWT_CLAIM_PATH = "https://api.openai.com/auth";

    function codexCallbackHost() {
        return providerEnv("PI_OAUTH_CALLBACK_HOST") || "127.0.0.1";
    }

    function codexParseAuthorizationInput(input) {
        const value = input.trim();
        if (!value) return {};
        try {
            const url = new URL(value);
            return {
                code: url.searchParams.get("code") ?? undefined,
                state: url.searchParams.get("state") ?? undefined,
            };
        } catch {}
        if (value.includes("#")) {
            const [code, state] = value.split("#", 2);
            return { code, state };
        }
        if (value.includes("code=")) {
            const params = new URLSearchParams(value);
            return {
                code: params.get("code") ?? undefined,
                state: params.get("state") ?? undefined,
            };
        }
        return { code: value };
    }

    function codexDecodeJwt(token) {
        try {
            const parts = token.split(".");
            if (parts.length !== 3) return null;
            return JSON.parse(atob(parts[1] ?? ""));
        } catch {
            return null;
        }
    }

    async function codexFetch(input, init) {
        try {
            return await fetch(input, init);
        } catch (error) {
            if (init.signal?.aborted) throw new Error("Login cancelled");
            throw error;
        }
    }

    async function codexReadTokenResponse(response, operation) {
        if (!response.ok) {
            const text = await response.text().catch(() => "");
            throw new Error(`OpenAI Codex token ${operation} failed (${response.status}): ${text || response.statusText}`);
        }
        const json = await response.json();
        if (!json?.access_token || !json.refresh_token || typeof json.expires_in !== "number") {
            throw new Error(`OpenAI Codex token ${operation} response missing fields: ${JSON.stringify(json)}`);
        }
        return {
            access: json.access_token,
            refresh: json.refresh_token,
            expires: Date.now() + json.expires_in * 1000,
        };
    }

    async function codexExchangeAuthorizationCode(code, verifier, redirectUri, signal) {
        const response = await codexFetch(CODEX_TOKEN_URL, {
            method: "POST",
            headers: { "Content-Type": "application/x-www-form-urlencoded" },
            body: new URLSearchParams({
                grant_type: "authorization_code",
                client_id: CODEX_CLIENT_ID,
                code,
                code_verifier: verifier,
                redirect_uri: redirectUri,
            }),
            signal,
        });
        return codexReadTokenResponse(response, "exchange");
    }

    async function codexStartDeviceAuth(signal) {
        const response = await codexFetch(CODEX_DEVICE_USER_CODE_URL, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ client_id: CODEX_CLIENT_ID }),
            signal,
        });
        if (!response.ok) {
            if (response.status === 404) {
                throw new Error(
                    "OpenAI Codex device code login is not enabled for this server. Use browser login or verify the server URL.",
                );
            }
            const responseBody = await response.text().catch(() => "");
            throw new Error(
                `OpenAI Codex device code request failed with status ${response.status}${responseBody ? `: ${responseBody}` : ""}`,
            );
        }
        const json = await response.json();
        const intervalSeconds = typeof json?.interval === "string" ? Number(json.interval.trim()) : json?.interval;
        if (
            !json?.device_auth_id ||
            !json.user_code ||
            typeof intervalSeconds !== "number" ||
            !Number.isFinite(intervalSeconds) ||
            intervalSeconds < 0
        ) {
            throw new Error(`Invalid OpenAI Codex device code response: ${JSON.stringify(json)}`);
        }
        return { deviceAuthId: json.device_auth_id, userCode: json.user_code, intervalSeconds };
    }

    async function codexPollDeviceAuth(device, signal) {
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: CODEX_DEVICE_CODE_TIMEOUT_SECONDS,
            signal,
            poll: async () => {
                const response = await codexFetch(CODEX_DEVICE_TOKEN_URL, {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ device_auth_id: device.deviceAuthId, user_code: device.userCode }),
                    signal,
                });
                if (response.ok) {
                    const json = await response.json();
                    if (!json?.authorization_code || !json.code_verifier) {
                        return {
                            status: "failed",
                            message: `Invalid OpenAI Codex device auth token response: ${JSON.stringify(json)}`,
                        };
                    }
                    return {
                        status: "complete",
                        value: { authorizationCode: json.authorization_code, codeVerifier: json.code_verifier },
                    };
                }
                if (response.status === 403 || response.status === 404) return { status: "pending" };
                const responseBody = await response.text().catch(() => "");
                let errorCode;
                try {
                    const json = JSON.parse(responseBody);
                    const error = json?.error;
                    errorCode = typeof error === "object" ? error?.code : error;
                } catch {}
                if (errorCode === "deviceauth_authorization_pending") return { status: "pending" };
                if (errorCode === "slow_down") return { status: "slow_down" };
                return {
                    status: "failed",
                    message: `OpenAI Codex device auth failed with status ${response.status}${responseBody ? `: ${responseBody}` : ""}`,
                };
            },
        });
    }

    function codexGetAccountId(accessToken) {
        const payload = codexDecodeJwt(accessToken);
        const auth = payload?.[CODEX_JWT_CLAIM_PATH];
        const accountId = auth?.chatgpt_account_id;
        return typeof accountId === "string" && accountId.length > 0 ? accountId : null;
    }

    function codexCredentialsFromToken(token) {
        const accountId = codexGetAccountId(token.access);
        if (!accountId) throw new Error("Failed to extract accountId from token");
        return {
            type: "oauth",
            access: token.access,
            refresh: token.refresh,
            expires: token.expires,
            accountId,
        };
    }

    async function codexExchangeForCredentials(code, verifier, redirectUri, signal) {
        return codexCredentialsFromToken(await codexExchangeAuthorizationCode(code, verifier, redirectUri, signal));
    }

    async function codexLoginDeviceCode(interaction) {
        const device = await codexStartDeviceAuth(interaction.signal);
        interaction.notify({
            type: "device_code",
            userCode: device.userCode,
            verificationUri: CODEX_DEVICE_VERIFICATION_URI,
            intervalSeconds: device.intervalSeconds,
            expiresInSeconds: CODEX_DEVICE_CODE_TIMEOUT_SECONDS,
        });
        const code = await codexPollDeviceAuth(device, interaction.signal);
        return codexExchangeForCredentials(
            code.authorizationCode,
            code.codeVerifier,
            CODEX_DEVICE_REDIRECT_URI,
            interaction.signal,
        );
    }

    async function codexLoginBrowser(interaction) {
        const { verifier, challenge } = await generatePKCE();
        const state = randomHex(16);
        const url = new URL(CODEX_AUTHORIZE_URL);
        url.searchParams.set("response_type", "code");
        url.searchParams.set("client_id", CODEX_CLIENT_ID);
        url.searchParams.set("redirect_uri", CODEX_REDIRECT_URI);
        url.searchParams.set("scope", CODEX_SCOPE);
        url.searchParams.set("code_challenge", challenge);
        url.searchParams.set("code_challenge_method", "S256");
        url.searchParams.set("state", state);
        url.searchParams.set("id_token_add_organizations", "true");
        url.searchParams.set("codex_cli_simplified_flow", "true");
        url.searchParams.set("originator", "pi");
        const callback = await startOAuthCallbackServer({
            providerName: "OpenAI",
            host: codexCallbackHost(),
            port: 1455,
            path: "/auth/callback",
            state,
            complete: async code => code,
            signal: interaction.signal,
        }).catch(() => undefined);
        interaction.notify({
            type: "auth_url",
            url: url.toString(),
            instructions: "A browser window should open. Complete login to finish.",
        });
        try {
            const result = await waitForCallbackOrManualInput(interaction, callback, {
                message: "Complete login in your browser, or paste the authorization code / redirect URL here:",
                placeholder: CODEX_REDIRECT_URI,
            });
            let code;
            if (result.type === "callback") {
                code = result.value;
            } else {
                const parsed = codexParseAuthorizationInput(result.input);
                if (parsed.state && parsed.state !== state) throw new Error("State mismatch");
                code = parsed.code;
            }
            if (!code) throw new Error("Missing authorization code");
            return await codexExchangeForCredentials(code, verifier, CODEX_REDIRECT_URI, interaction.signal);
        } finally {
            callback?.close();
        }
    }

    const openaiCodexOAuth = {
        name: "OpenAI (ChatGPT Plus/Pro)",
        isSubscription: true,
        async login(interaction) {
            const method = await interaction.prompt({
                type: "select",
                message: "Select OpenAI Codex login method:",
                options: [
                    { id: "browser", label: "Browser login (default)" },
                    { id: "device_code", label: "Device code login (headless)" },
                ],
            });
            if (method === "device_code") return codexLoginDeviceCode(interaction);
            if (method !== "browser") throw new Error(`Unknown OpenAI Codex login method: ${method}`);
            return codexLoginBrowser(interaction);
        },
        async refresh(credential, signal) {
            let response;
            try {
                response = await fetch(CODEX_TOKEN_URL, {
                    method: "POST",
                    headers: { "Content-Type": "application/x-www-form-urlencoded" },
                    body: new URLSearchParams({
                        grant_type: "refresh_token",
                        refresh_token: credential.refresh,
                        client_id: CODEX_CLIENT_ID,
                    }),
                    signal,
                });
            } catch (error) {
                throw new Error(`OpenAI Codex token refresh error: ${error instanceof Error ? error.message : String(error)}`);
            }
            return codexCredentialsFromToken(await codexReadTokenResponse(response, "refresh"));
        },
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // OpenAI Responses API token sharing through Sign in with ChatGPT.
    const CHATGPT_DYNAMIC_CLIENT_ID = "dynamic_agent_client";
    const CHATGPT_AGENT_NAME_HINT = "Pi";
    const CHATGPT_UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    const CHATGPT_AUTHORIZE_URL = "https://auth.openai.com/api/accounts/authorize";
    const CHATGPT_TOKEN_URL = "https://auth.openai.com/api/accounts/oauth/token";
    const CHATGPT_RESOURCE = "https://api.openai.com/v1";
    const CHATGPT_CALLBACK_HOST = providerEnv("PI_OAUTH_CALLBACK_HOST") || "127.0.0.1";
    const CHATGPT_CALLBACK_PORT = 1455;
    const CHATGPT_CALLBACK_PATH = "/auth/callback";
    const CHATGPT_REDIRECT_URI = `http://127.0.0.1:${CHATGPT_CALLBACK_PORT}${CHATGPT_CALLBACK_PATH}`;
    const CHATGPT_DIRECT_TOKEN_SCOPE = "chatgpt.tokens.use.direct";
    const CHATGPT_SCOPE = `openid profile email offline_access resource.invoke ${CHATGPT_DIRECT_TOKEN_SCOPE}`;
    const CHATGPT_EXPIRY_MARGIN_MS = 3 * 60 * 1000;

    function chatgptAuthorizationResultFromCallback(url, expectedState) {
        const code = url.searchParams.get("code");
        if (!code) throw new Error("Missing authorization code");
        const state = url.searchParams.get("state");
        if (!state) throw new Error("Missing OAuth state");
        if (state !== expectedState) throw new Error("OAuth state mismatch");
        const clientId = url.searchParams.get("client_id")?.trim();
        if (!clientId) throw new Error("OpenAI OAuth registration callback did not contain an issued client ID");
        return { code, clientId };
    }

    function chatgptAuthorizationResultFromManualInput(input, expectedState) {
        let url;
        try {
            url = new URL(input.trim());
        } catch {
            throw new Error("Paste the full callback URL from the browser");
        }
        const expected = new URL(CHATGPT_REDIRECT_URI);
        if (url.origin !== expected.origin || url.pathname !== expected.pathname) {
            throw new Error(`The pasted callback URL must start with ${CHATGPT_REDIRECT_URI}`);
        }
        const error = url.searchParams.get("error");
        if (error) throw new Error(`ChatGPT authorization failed: ${error}`);
        return chatgptAuthorizationResultFromCallback(url, expectedState);
    }

    function chatgptSendHtml(response, status, body) {
        response.writeHead(status, { "Content-Type": "text/html; charset=utf-8" });
        response.end(body);
    }

    async function chatgptStartCallbackServer(expectedState) {
        const { createServer } = await import("node:http");
        return new Promise((resolve, reject) => {
            let resolveResult;
            let rejectResult;
            const result = new Promise((resolveAuthorization, rejectAuthorization) => {
                resolveResult = resolveAuthorization;
                rejectResult = rejectAuthorization;
            });
            const server = createServer((request, response) => {
                try {
                    const url = new URL(request.url || "", CHATGPT_REDIRECT_URI);
                    if (url.pathname !== CHATGPT_CALLBACK_PATH) {
                        chatgptSendHtml(response, 404, oauthErrorHtml("Callback route not found."));
                        return;
                    }
                    const error = url.searchParams.get("error");
                    if (error) {
                        chatgptSendHtml(response, 400, oauthErrorHtml("ChatGPT was not connected.", `Error: ${error}`));
                        rejectResult(new Error(`ChatGPT authorization failed: ${error}`));
                        return;
                    }
                    let authorizationResult;
                    try {
                        authorizationResult = chatgptAuthorizationResultFromCallback(url, expectedState);
                    } catch (error) {
                        const message = error instanceof Error ? error.message : "Invalid callback";
                        chatgptSendHtml(response, 400, oauthErrorHtml(message));
                        return;
                    }
                    chatgptSendHtml(
                        response,
                        200,
                        oauthSuccessHtml("ChatGPT authentication completed. You can close this window."),
                    );
                    resolveResult(authorizationResult);
                } catch {
                    chatgptSendHtml(response, 500, oauthErrorHtml("Internal error while processing the callback."));
                }
            });
            server.once("error", reject);
            server.listen(CHATGPT_CALLBACK_PORT, CHATGPT_CALLBACK_HOST, () => {
                server.removeListener("error", reject);
                server.on("error", rejectResult);
                resolve({ server, result });
            });
        });
    }

    async function chatgptRequestToken(body, signal) {
        const response = await fetch(CHATGPT_TOKEN_URL, {
            method: "POST",
            headers: { accept: "application/json", "content-type": "application/x-www-form-urlencoded" },
            body,
            signal,
        });
        if (!response.ok) {
            const responseBody = await response.text().catch(() => "");
            throw new Error(`OpenAI OAuth token request failed (${response.status}): ${responseBody || response.statusText}`);
        }
        const data = await response.json();
        if (typeof data !== "object" || data === null || Array.isArray(data)) {
            throw new Error("OpenAI OAuth token response must be an object");
        }
        return data;
    }

    function chatgptRequireTokenString(value, field) {
        if (typeof value !== "string" || value.trim().length === 0) {
            throw new Error(`OpenAI OAuth token response has invalid ${field}`);
        }
        return value;
    }

    function chatgptCredentialFromTokenResponse(token, clientId) {
        const access = chatgptRequireTokenString(token.access_token, "access_token");
        const refresh = chatgptRequireTokenString(token.refresh_token, "refresh_token");
        const scope = chatgptRequireTokenString(token.scope, "scope");
        if (typeof token.expires_in !== "number" || !Number.isFinite(token.expires_in) || token.expires_in <= 0) {
            throw new Error("OpenAI OAuth token response has invalid expires_in");
        }
        const scopes = scope.trim().split(/\s+/).filter(Boolean);
        if (!scopes.includes(CHATGPT_DIRECT_TOKEN_SCOPE)) {
            throw new Error(`OpenAI OAuth grant did not include ${CHATGPT_DIRECT_TOKEN_SCOPE}`);
        }
        return {
            type: "oauth",
            access,
            refresh,
            expires: Date.now() + token.expires_in * 1000 - CHATGPT_EXPIRY_MARGIN_MS,
            clientId,
            scopes,
        };
    }

    async function chatgptExchangeAuthorizationCode(code, verifier, clientId, signal) {
        const token = await chatgptRequestToken(
            new URLSearchParams({
                grant_type: "authorization_code",
                client_id: clientId,
                code,
                code_verifier: verifier,
                redirect_uri: CHATGPT_REDIRECT_URI,
                resource: CHATGPT_RESOURCE,
            }),
            signal,
        );
        if (typeof token.id_token !== "string" || token.id_token.trim().length === 0) {
            throw new Error("OpenAI OAuth token response did not contain an ID token");
        }
        return chatgptCredentialFromTokenResponse(token, clientId);
    }

    async function chatgptRefreshAccessToken(credential, signal) {
        const clientId = credential.clientId;
        if (typeof clientId !== "string" || clientId.trim().length === 0) {
            throw new Error("Stored OpenAI OAuth credential does not contain an issued client ID; reconnect ChatGPT");
        }
        const token = await chatgptRequestToken(
            new URLSearchParams({
                grant_type: "refresh_token",
                client_id: clientId,
                refresh_token: credential.refresh,
                resource: CHATGPT_RESOURCE,
            }),
            signal,
        );
        return chatgptCredentialFromTokenResponse(token, clientId);
    }

    function chatgptAgentHostId(deviceId) {
        if (!deviceId || !CHATGPT_UUID_PATTERN.test(deviceId)) {
            throw new Error("Sign in with ChatGPT requires a device ID (UUID) for this installation");
        }
        return `urn:uuid:${deviceId.toLowerCase()}`;
    }

    async function chatgptLogin(interaction, options) {
        const hostId = chatgptAgentHostId(options?.getDeviceId?.());
        const { verifier, challenge } = await generatePKCE();
        const state = randomBase64Url(32);
        const nonce = randomBase64Url(32);
        let callback;
        try {
            callback = await chatgptStartCallbackServer(state);
        } catch (error) {
            interaction.notify({
                type: "info",
                message: `Could not listen on ${CHATGPT_REDIRECT_URI}; paste the final redirect URL to continue. ${error instanceof Error ? error.message : String(error)}`,
            });
        }
        const authorizationUrl = new URL(CHATGPT_AUTHORIZE_URL);
        authorizationUrl.search = new URLSearchParams({
            client_id: CHATGPT_DYNAMIC_CLIENT_ID,
            agent_name_hint: CHATGPT_AGENT_NAME_HINT,
            ext_agent_host_id: hostId,
            response_type: "code",
            redirect_uri: CHATGPT_REDIRECT_URI,
            resource: CHATGPT_RESOURCE,
            scope: CHATGPT_SCOPE,
            state,
            code_challenge: challenge,
            code_challenge_method: "S256",
            nonce,
        }).toString();
        interaction.notify({
            type: "auth_url",
            url: authorizationUrl.toString(),
            instructions:
                "Complete sign-in in your browser. If the callback does not complete, paste the final redirect URL here.",
        });
        const manualAbort = new AbortController();
        const manualCode = interaction
            .prompt({
                type: "manual_code",
                message: "Complete login in your browser, or paste the final redirect URL here:",
                placeholder: CHATGPT_REDIRECT_URI,
                signal: AbortSignal.any([manualAbort.signal, interaction.signal]),
            })
            .then(input => chatgptAuthorizationResultFromManualInput(input, state));
        try {
            const result = await (callback ? Promise.race([callback.result, manualCode]) : manualCode);
            interaction.notify({ type: "progress", message: "Exchanging authorization code for tokens..." });
            return await chatgptExchangeAuthorizationCode(result.code, verifier, result.clientId, interaction.signal);
        } catch (error) {
            if (interaction.signal.aborted) throw new Error("Login cancelled");
            throw error;
        } finally {
            manualAbort.abort();
            callback?.server.close();
            callback?.server.closeAllConnections();
        }
    }

    const openaiChatGPTOAuth = {
        name: "OpenAI (ChatGPT subscription)",
        isSubscription: true,
        loginLabel: "Sign in with ChatGPT",
        login: chatgptLogin,
        refresh: chatgptRefreshAccessToken,
        async toAuth(credential) {
            return { apiKey: credential.access };
        },
    };

    // GitHub Copilot (GitHub device flow plus Copilot token and model policy).
    const COPILOT_CLIENT_ID = atob("SXYxLmI1MDdhMDhjODdlY2ZlOTg=");
    const COPILOT_HEADERS = {
        "User-Agent": "GitHubCopilotChat/0.35.0",
        "Editor-Version": "vscode/1.107.0",
        "Editor-Plugin-Version": "copilot-chat/0.35.0",
        "Copilot-Integration-Id": "vscode-chat",
    };
    const COPILOT_API_VERSION = "2026-06-01";

    function copilotNormalizeDomain(input) {
        const trimmed = input.trim();
        if (!trimmed) return null;
        try {
            const url = trimmed.includes("://") ? new URL(trimmed) : new URL(`https://${trimmed}`);
            return url.hostname;
        } catch {
            return null;
        }
    }

    function copilotUrls(domain) {
        return {
            deviceCodeUrl: `https://${domain}/login/device/code`,
            accessTokenUrl: `https://${domain}/login/oauth/access_token`,
            copilotTokenUrl: `https://api.${domain}/copilot_internal/v2/token`,
        };
    }

    function copilotBaseUrlFromToken(token) {
        const match = token.match(/proxy-ep=([^;]+)/);
        if (!match) return null;
        return `https://${match[1].replace(/^proxy\./, "api.")}`;
    }

    function copilotBaseUrl(token, enterpriseDomain) {
        if (token) {
            const fromToken = copilotBaseUrlFromToken(token);
            if (fromToken) return fromToken;
        }
        if (enterpriseDomain) return `https://copilot-api.${enterpriseDomain}`;
        return "https://api.individual.githubcopilot.com";
    }

    function copilotAsRecord(value) {
        return value && typeof value === "object" ? value : undefined;
    }

    function copilotParseModelCatalog(raw, allowPolicyFallback, knownModelIds) {
        const data = copilotAsRecord(raw)?.data;
        if (!Array.isArray(data)) throw new Error("Invalid Copilot models response");
        const accountModels = data.flatMap(rawItem => {
            const item = copilotAsRecord(rawItem);
            const id = item?.id;
            if (!item || typeof id !== "string") return [];
            const capabilities = copilotAsRecord(item.capabilities);
            const supports = copilotAsRecord(capabilities?.supports);
            if (supports?.tool_calls === false) return [];
            return [
                {
                    id,
                    pickerEnabled: item.model_picker_enabled === true,
                    policyState: copilotAsRecord(item.policy)?.state,
                },
            ];
        });
        const pickerModelIds = accountModels
            .filter(model => model.pickerEnabled && model.policyState !== "disabled")
            .map(model => model.id);
        const usePolicyFallback = allowPolicyFallback && pickerModelIds.length === 0;
        const availableModelIds =
            pickerModelIds.length > 0 || !allowPolicyFallback
                ? pickerModelIds
                : accountModels.filter(model => model.policyState === "enabled").map(model => model.id);
        const known = knownModelIds();
        const policyModelIds = accountModels
            .filter(
                model =>
                    model.policyState === "unconfigured" &&
                    known.has(model.id) &&
                    (model.pickerEnabled || usePolicyFallback),
            )
            .map(model => model.id);
        return { availableModelIds, policyModelIds };
    }

    async function copilotFetchWithRateLimitRetry(url, init, signal, retryPolicy) {
        const retryBudgetSignal =
            retryPolicy.maxRetries > 0 && retryPolicy.maxElapsedMs > 0
                ? AbortSignal.timeout(retryPolicy.maxElapsedMs)
                : undefined;
        const requestSignal = retryBudgetSignal ? AbortSignal.any([signal, retryBudgetSignal]) : signal;
        const retryDeadline = retryBudgetSignal ? Date.now() + retryPolicy.maxElapsedMs : undefined;
        for (let retry = 0; ; retry++) {
            const response = await fetch(url, {
                ...init,
                signal: AbortSignal.any([requestSignal, AbortSignal.timeout(5000)]),
            });
            if (response.status !== 429 || retry === retryPolicy.maxRetries) return response;
            const retryAfter = response.headers.get("retry-after");
            let delayMs = 500 * 2 ** retry;
            if (retryAfter) {
                const seconds = Number.parseFloat(retryAfter);
                delayMs = Number.isNaN(seconds) ? Date.parse(retryAfter) - Date.now() : seconds * 1000;
                if (!Number.isFinite(delayMs)) return response;
            }
            delayMs = Math.max(0, delayMs);
            if (retryDeadline !== undefined && delayMs >= retryDeadline - Date.now()) return response;
            await response.body?.cancel();
            await sleep(delayMs, requestSignal);
        }
    }

    async function copilotFetchModels(copilotToken, enterpriseDomain, signal, retryPolicy, knownModelIds) {
        const baseUrl = copilotBaseUrl(copilotToken, enterpriseDomain);
        const allowPolicyFallback = baseUrl === "https://api.individual.githubcopilot.com";
        const response = await copilotFetchWithRateLimitRetry(
            `${baseUrl}/models`,
            {
                headers: {
                    Accept: "application/json",
                    Authorization: `Bearer ${copilotToken}`,
                    ...COPILOT_HEADERS,
                    "X-GitHub-Api-Version": COPILOT_API_VERSION,
                },
            },
            signal,
            retryPolicy,
        );
        if (!response.ok) {
            throw new Error(`${response.status} ${response.statusText}: ${await response.text()}`);
        }
        return copilotParseModelCatalog(await response.json(), allowPolicyFallback, knownModelIds);
    }

    async function copilotFetchJson(url, init) {
        const response = await fetch(url, init);
        if (!response.ok) {
            const text = await response.text();
            throw new Error(`${response.status} ${response.statusText}: ${text}`);
        }
        return response.json();
    }

    async function copilotStartDeviceFlow(domain, signal) {
        const urls = copilotUrls(domain);
        const data = await copilotFetchJson(urls.deviceCodeUrl, {
            method: "POST",
            headers: {
                Accept: "application/json",
                "Content-Type": "application/x-www-form-urlencoded",
                "User-Agent": "GitHubCopilotChat/0.35.0",
            },
            body: new URLSearchParams({ client_id: COPILOT_CLIENT_ID, scope: "read:user" }),
            signal,
        });
        if (!data || typeof data !== "object") throw new Error("Invalid device code response");
        const deviceCode = data.device_code;
        const userCode = data.user_code;
        const verificationUri = data.verification_uri;
        const interval = data.interval;
        const expiresIn = data.expires_in;
        if (
            typeof deviceCode !== "string" ||
            typeof userCode !== "string" ||
            typeof verificationUri !== "string" ||
            (interval !== undefined && typeof interval !== "number") ||
            typeof expiresIn !== "number"
        ) {
            throw new Error("Invalid device code response fields");
        }
        let parsedUri;
        try {
            parsedUri = new URL(verificationUri);
        } catch {
            throw new Error("Untrusted verification_uri in device code response");
        }
        if (parsedUri.protocol !== "https:" && parsedUri.protocol !== "http:") {
            throw new Error("Untrusted verification_uri in device code response");
        }
        return {
            device_code: deviceCode,
            user_code: userCode,
            verification_uri: parsedUri.href,
            interval,
            expires_in: expiresIn,
        };
    }

    async function copilotPollForGitHubAccessToken(domain, device, signal) {
        const urls = copilotUrls(domain);
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.interval,
            expiresInSeconds: device.expires_in,
            waitBeforeFirstPoll: true,
            signal,
            poll: async () => {
                const raw = await copilotFetchJson(urls.accessTokenUrl, {
                    method: "POST",
                    headers: {
                        Accept: "application/json",
                        "Content-Type": "application/x-www-form-urlencoded",
                        "User-Agent": "GitHubCopilotChat/0.35.0",
                    },
                    body: new URLSearchParams({
                        client_id: COPILOT_CLIENT_ID,
                        device_code: device.device_code,
                        grant_type: "urn:ietf:params:oauth:grant-type:device_code",
                    }),
                    signal,
                });
                if (raw && typeof raw === "object" && typeof raw.access_token === "string") {
                    return { status: "complete", value: raw.access_token };
                }
                if (raw && typeof raw === "object" && typeof raw.error === "string") {
                    const { error, error_description: description, interval } = raw;
                    if (error === "authorization_pending") return { status: "pending" };
                    if (error === "slow_down") {
                        return { status: "slow_down", intervalSeconds: typeof interval === "number" ? interval : undefined };
                    }
                    const descriptionSuffix = description ? `: ${description}` : "";
                    return { status: "failed", message: `Device flow failed: ${error}${descriptionSuffix}` };
                }
                return { status: "failed", message: "Invalid device token response" };
            },
        });
    }

    async function copilotRefreshAccessToken(refreshToken, enterpriseDomain, signal) {
        const domain = enterpriseDomain || "github.com";
        const urls = copilotUrls(domain);
        const raw = await copilotFetchJson(urls.copilotTokenUrl, {
            headers: {
                Accept: "application/json",
                Authorization: `Bearer ${refreshToken}`,
                ...COPILOT_HEADERS,
            },
            signal,
        });
        if (!raw || typeof raw !== "object") throw new Error("Invalid Copilot token response");
        const token = raw.token;
        const expiresAt = raw.expires_at;
        if (typeof token !== "string" || typeof expiresAt !== "number") {
            throw new Error("Invalid Copilot token response fields");
        }
        return {
            type: "oauth",
            refresh: refreshToken,
            access: token,
            expires: expiresAt * 1000 - 5 * 60 * 1000,
            enterpriseUrl: enterpriseDomain,
        };
    }

    async function copilotRefreshToken(refreshToken, enterpriseDomain, signal, knownModelIds) {
        const credentials = await copilotRefreshAccessToken(refreshToken, enterpriseDomain, signal);
        const { availableModelIds } = await copilotFetchModels(
            credentials.access,
            enterpriseDomain,
            signal,
            { maxRetries: 0, maxElapsedMs: 0 },
            knownModelIds,
        );
        return { ...credentials, availableModelIds };
    }

    async function copilotEnableModel(token, modelId, enterpriseDomain, signal) {
        const baseUrl = copilotBaseUrl(token, enterpriseDomain);
        const url = `${baseUrl}/models/${modelId}/policy`;
        let response;
        try {
            response = await copilotFetchWithRateLimitRetry(
                url,
                {
                    method: "POST",
                    headers: {
                        "Content-Type": "application/json",
                        Authorization: `Bearer ${token}`,
                        ...COPILOT_HEADERS,
                        "openai-intent": "chat-policy",
                        "x-interaction-type": "chat-policy",
                    },
                    body: JSON.stringify({ state: "enabled" }),
                },
                signal,
                { maxRetries: 2, maxElapsedMs: 5000 },
            );
        } catch (error) {
            if (signal.aborted) throw error;
            return false;
        }
        if (response.status === 429) {
            throw new Error(`${response.status} ${response.statusText}: ${await response.text()}`);
        }
        return response.ok;
    }

    async function copilotEnableModels(token, modelIds, enterpriseDomain, signal) {
        const enabledModelIds = [];
        for (const modelId of modelIds) {
            try {
                if (await copilotEnableModel(token, modelId, enterpriseDomain, signal)) {
                    enabledModelIds.push(modelId);
                }
            } catch (error) {
                if (signal.aborted) throw error;
                break;
            }
        }
        return enabledModelIds;
    }

    async function copilotLogin(interaction, options, knownModelIds) {
        const input = await interaction.prompt({
            type: "text",
            message: "GitHub Enterprise URL/domain (blank for github.com)",
            placeholder: "company.ghe.com",
        });
        if (interaction.signal.aborted) throw new Error("Login cancelled");
        const trimmed = input.trim();
        const enterpriseDomain = copilotNormalizeDomain(input);
        if (trimmed && !enterpriseDomain) throw new Error("Invalid GitHub Enterprise URL/domain");
        const domain = enterpriseDomain || "github.com";
        const device = await copilotStartDeviceFlow(domain, interaction.signal);
        interaction.notify({
            type: "device_code",
            userCode: device.user_code,
            verificationUri: device.verification_uri,
            intervalSeconds: device.interval,
            expiresInSeconds: device.expires_in,
        });
        const githubAccessToken = await copilotPollForGitHubAccessToken(domain, device, interaction.signal);
        const credentials = await copilotRefreshAccessToken(
            githubAccessToken,
            enterpriseDomain ?? undefined,
            interaction.signal,
        );
        const models = await copilotFetchModels(
            credentials.access,
            enterpriseDomain ?? undefined,
            interaction.signal,
            { maxRetries: 2, maxElapsedMs: 5000 },
            knownModelIds,
        );
        let enabledModelIds = [];
        if (models.policyModelIds.length > 0) {
            interaction.notify({ type: "progress", message: "Enabling models..." });
            enabledModelIds = await copilotEnableModels(
                credentials.access,
                models.policyModelIds,
                enterpriseDomain ?? undefined,
                interaction.signal,
            );
        }
        return {
            ...credentials,
            availableModelIds: [...new Set([...models.availableModelIds, ...enabledModelIds])],
        };
    }

    function copilotEnterpriseDomain(credential) {
        const enterpriseUrl = credential.enterpriseUrl;
        if (typeof enterpriseUrl !== "string" || !enterpriseUrl) return undefined;
        return copilotNormalizeDomain(enterpriseUrl) ?? undefined;
    }

    function createGithubCopilotOAuth(options) {
        const knownModelIds = () => (options.knownModelIds ? new Set(options.knownModelIds()) : new Set());
        return {
            name: "GitHub Copilot",
            isSubscription: true,
            login: (interaction, loginOptions) => copilotLogin(interaction, loginOptions, knownModelIds),
            refresh: (credential, signal) =>
                copilotRefreshToken(credential.refresh, copilotEnterpriseDomain(credential), signal, knownModelIds),
            async toAuth(credential) {
                return {
                    apiKey: credential.access,
                    baseUrl: copilotBaseUrl(credential.access, copilotEnterpriseDomain(credential)),
                };
            },
        };
    }

    // Radius gateway OAuth flow.
    const RADIUS_CALLBACK_HOST = "127.0.0.1";
    const RADIUS_CALLBACK_PORT = 1456;
    const RADIUS_CALLBACK_PATH = "/oauth/callback";
    const RADIUS_REDIRECT_URI = `http://${RADIUS_CALLBACK_HOST}:${RADIUS_CALLBACK_PORT}${RADIUS_CALLBACK_PATH}`;
    const RADIUS_TOKEN_EXPIRY_SKEW_MS = 60_000;
    const RADIUS_LOGIN_METHOD_BROWSER = "browser";
    const RADIUS_LOGIN_METHOD_DEVICE_CODE = "device-code";
    const RADIUS_OAUTH_CLIENT_ID = "pi-gateway";
    const RADIUS_OAUTH_SCOPE = "gateway offline_access";
    const RADIUS_OAUTH_DEVICE_CODE_GRANT_TYPE = "urn:ietf:params:oauth:grant-type:device_code";

    function normalizeRadiusGateway(value) {
        const withScheme = /^https?:\/\//iu.test(value) ? value : `https://${value}`;
        return withScheme.replace(/\/+$/u, "");
    }

    async function loadRadiusOAuthDiscovery(gateway, signal) {
        const response = await fetch(new URL("/v1/oauth", gateway), {
            headers: { accept: "application/json" },
            signal,
        });
        if (!response.ok) {
            throw new Error(
                `Could not load Radius OAuth config from ${gateway}: ${response.status} ${await response.text()}`,
            );
        }
        const discovery = await response.json();
        if (typeof discovery.authorizationEndpoint !== "string") {
            throw new Error(`Invalid Radius OAuth config from ${gateway}`);
        }
        return { authorizationEndpoint: discovery.authorizationEndpoint };
    }

    class OAuthResponseError extends Error {
        constructor(status, oauthError, description, message) {
            const detail = oauthError
                ? description
                    ? `${oauthError}: ${description}`
                    : oauthError
                : description || String(status);
            super(`${message}: ${detail}`);
            this.status = status;
            this.oauthError = oauthError;
        }
    }

    async function readOAuthResponseError(response, message) {
        const text = await response.text().catch(() => "");
        let oauthError;
        let description;
        if (text) {
            try {
                const data = JSON.parse(text);
                oauthError = typeof data.error === "string" ? data.error : undefined;
                description = typeof data.error_description === "string" ? data.error_description : undefined;
            } catch {
                description = text;
            }
        }
        return new OAuthResponseError(response.status, oauthError, description, message);
    }

    async function radiusRequestOAuthToken(gateway, body, signal) {
        let response;
        try {
            response = await fetch(new URL("/v1/oauth/token", gateway), {
                method: "POST",
                headers: { accept: "application/json", "content-type": "application/x-www-form-urlencoded" },
                body,
                signal,
            });
        } catch (error) {
            if (signal.aborted) throw new Error("Login cancelled");
            throw error;
        }
        if (!response.ok) {
            throw await readOAuthResponseError(response, "Radius OAuth token request failed");
        }
        const data = await response.json();
        return {
            type: "oauth",
            access: data.access_token,
            refresh: data.refresh_token,
            expires: Date.now() + data.expires_in * 1000 - RADIUS_TOKEN_EXPIRY_SKEW_MS,
            scope: data.scope,
        };
    }

    async function radiusLoginWithBrowser(gateway, authorizationEndpoint, interaction) {
        const { verifier, challenge } = await generatePKCE();
        const state = crypto.randomUUID();
        const authorizeUrl = new URL(authorizationEndpoint);
        authorizeUrl.search = new URLSearchParams({
            response_type: "code",
            client_id: RADIUS_OAUTH_CLIENT_ID,
            redirect_uri: RADIUS_REDIRECT_URI,
            scope: RADIUS_OAUTH_SCOPE,
            code_challenge: challenge,
            code_challenge_method: "S256",
            handoff: "url",
            state,
        }).toString();
        const callback = await startOAuthCallbackServer({
            providerName: "Radius",
            host: RADIUS_CALLBACK_HOST,
            port: RADIUS_CALLBACK_PORT,
            path: RADIUS_CALLBACK_PATH,
            state,
            complete: code =>
                radiusRequestOAuthToken(
                    gateway,
                    new URLSearchParams({
                        grant_type: "authorization_code",
                        client_id: RADIUS_OAUTH_CLIENT_ID,
                        redirect_uri: RADIUS_REDIRECT_URI,
                        code,
                        code_verifier: verifier,
                    }),
                    interaction.signal,
                ),
            signal: interaction.signal,
        });
        interaction.notify({ type: "progress", message: `Listening for OAuth callback on ${RADIUS_REDIRECT_URI}` });
        interaction.notify({
            type: "auth_url",
            url: authorizeUrl.toString(),
            instructions: "Continue in your browser.",
        });
        try {
            const credential = await callback.wait();
            if (!credential) throw new Error("OAuth callback did not complete.");
            return credential;
        } finally {
            callback.close();
        }
    }

    async function radiusRequestDeviceAuthorization(gateway, signal) {
        let response;
        try {
            response = await fetch(new URL("/v1/oauth/device", gateway), {
                method: "POST",
                headers: { accept: "application/json", "content-type": "application/x-www-form-urlencoded" },
                body: new URLSearchParams({ client_id: RADIUS_OAUTH_CLIENT_ID, scope: RADIUS_OAUTH_SCOPE }),
                signal,
            });
        } catch (error) {
            if (signal.aborted) throw new Error("Login cancelled");
            throw error;
        }
        if (!response.ok) {
            throw await readOAuthResponseError(response, "Radius OAuth device authorization failed");
        }
        const data = await response.json();
        if (!data.device_code || !data.user_code || !data.verification_uri || !data.expires_in) {
            throw new Error("Radius OAuth device authorization response is missing required fields");
        }
        return {
            device_code: data.device_code,
            user_code: data.user_code,
            verification_uri: data.verification_uri,
            expires_in: data.expires_in,
            interval: data.interval,
        };
    }

    async function radiusLoginWithDeviceCode(gateway, interaction) {
        const device = await radiusRequestDeviceAuthorization(gateway, interaction.signal);
        interaction.notify({
            type: "device_code",
            userCode: device.user_code,
            verificationUri: device.verification_uri,
            intervalSeconds: device.interval,
            expiresInSeconds: device.expires_in,
        });
        return pollOAuthDeviceCodeFlow({
            intervalSeconds: device.interval,
            expiresInSeconds: device.expires_in,
            signal: interaction.signal,
            poll: async () => {
                try {
                    const credentials = await radiusRequestOAuthToken(
                        gateway,
                        new URLSearchParams({
                            grant_type: RADIUS_OAUTH_DEVICE_CODE_GRANT_TYPE,
                            client_id: RADIUS_OAUTH_CLIENT_ID,
                            device_code: device.device_code,
                        }),
                        interaction.signal,
                    );
                    return { status: "complete", value: credentials };
                } catch (error) {
                    if (!(error instanceof OAuthResponseError)) throw error;
                    switch (error.oauthError) {
                        case "authorization_pending":
                            return { status: "pending" };
                        case "slow_down":
                            return { status: "slow_down" };
                        case "expired_token":
                            return { status: "failed", message: "Device authorization expired." };
                        case "access_denied":
                            return { status: "failed", message: "Device authorization was denied." };
                        default:
                            throw error;
                    }
                }
            },
        });
    }

    function createRadiusOAuth(options) {
        const gateway = normalizeRadiusGateway(options.gateway);
        return {
            name: options.name,
            async login(interaction) {
                const loginMethod = await interaction.prompt({
                    type: "select",
                    message: `Sign in to ${options.name}:`,
                    options: [
                        { id: RADIUS_LOGIN_METHOD_BROWSER, label: "Sign in with browser (recommended)" },
                        {
                            id: RADIUS_LOGIN_METHOD_DEVICE_CODE,
                            label: "Sign in with device code (when signing in from another device)",
                        },
                    ],
                });
                if (loginMethod === RADIUS_LOGIN_METHOD_DEVICE_CODE) {
                    return radiusLoginWithDeviceCode(gateway, interaction);
                }
                if (loginMethod === RADIUS_LOGIN_METHOD_BROWSER) {
                    const discovery = await loadRadiusOAuthDiscovery(gateway, interaction.signal);
                    return radiusLoginWithBrowser(gateway, discovery.authorizationEndpoint, interaction);
                }
                throw new Error(`Unknown ${options.name} sign-in method: ${loginMethod}`);
            },
            async refresh(credential, signal) {
                return radiusRequestOAuthToken(
                    gateway,
                    new URLSearchParams({
                        grant_type: "refresh_token",
                        client_id: RADIUS_OAUTH_CLIENT_ID,
                        refresh_token: credential.refresh,
                    }),
                    signal,
                );
            },
            async toAuth(credential) {
                return { apiKey: credential.access };
            },
        };
    }

    function create(kind, options = {}) {
        switch (kind) {
            case "anthropic":
                return anthropicOAuth;
            case "openrouter":
                return openrouterOAuth;
            case "kimi-coding":
                return kimiCodingOAuth;
            case "meta":
                return metaOAuth;
            case "xai":
                return xaiOAuth;
            case "openai-codex":
                return openaiCodexOAuth;
            case "openai":
                return openaiChatGPTOAuth;
            case "github-copilot":
                return createGithubCopilotOAuth(options);
            case "radius":
                return createRadiusOAuth({ name: options.name ?? "Radius", gateway: options.gateway ?? "https://radius.pi.dev" });
            default:
                throw new Error(`No built-in OAuth flow for ${kind}`);
        }
    }

    return { create };
})();
