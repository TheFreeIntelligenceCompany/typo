function fakeServer(options: FakeServerOptions = {}) {
	const requests: RecordedRequest[] = [];
	const port = ports[serverCount];
	if (!Number.isInteger(port)) throw new Error("The loopback port pool is exhausted");
	const origin = `http://127.0.0.1:${port}`;
	const listener = http.createServer((request, response) => {
		void (async () => {
			const chunks: Buffer[] = [];
			for await (const chunk of request) chunks.push(chunk as Buffer);
			const body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
			const url = `${origin}${request.url}`;
			requests.push({ url, body, headers: new Headers(request.headers as never) });
			const path = new URL(url).pathname;
			let payload: unknown;
			if (path === "/tokenize") {
				const content = String(body.content);
				payload = { tokens: (options.tokenize ?? charTokens)(content) };
			} else if (path === "/apply-template") {
				const messages = body.messages as Array<{ role: string; content: string }>;
				if (options.template) {
					payload = { prompt: options.template(messages) };
				} else {
					let prompt = "";
					for (const message of messages) {
						prompt += "<|" + message.role + "|>\n" + message.content + "\n";
					}
					prompt += "<|assistant|>\n";
					payload = { prompt };
				}
			} else if (path === "/completion") {
				const next = options.next?.(String(body.prompt), Number(body.n_probs)) ?? { A: -0.1, B: -2.5 };
				const top_logprobs = Object.entries(next).map(([token, logprob]) => ({
					id: token.codePointAt(0),
					token,
					bytes: [],
					logprob,
				}));
				payload = { content: "A", completion_probabilities: [{ id: 65, token: "A", top_logprobs }] };
			} else {
				response.writeHead(404, { "content-type": "text/plain" });
				response.end("not found");
				return;
			}
			response.writeHead(200, { "content-type": "application/json" });
			response.end(JSON.stringify(payload));
		})().catch((error) => {
			response.writeHead(500, { "content-type": "text/plain" });
			response.end(String(error));
		});
	});
	let listening!: () => void;
	const ready = new Promise<void>((resolve, reject) => {
		listening = resolve;
		listener.once("error", reject);
	});
	listener.listen(port, "127.0.0.1", listening);
	const server = {
		origin,
		ready,
		requests,
		// An absent fetch selects the host's ordinary transport. Keeping this
		// property means the unchanged upstream option objects stay intact.
		fetch: undefined,
		close: async () => {
			await ready;
			await new Promise<void>((resolve) => listener.close(() => resolve()));
		},
	};
	activeServer = server;
	loopbackServers.push(server);
	return server;
}
