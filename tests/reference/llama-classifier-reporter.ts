
extra("separates cached label IDs by server root and model ID", async () => {
	const questions: ClassifierContext["questions"] = {
		pick: { type: "choice", instructions: "Pick", criteria: { a: "", b: "" } },
	};
	const first = fakeServer();
	const classifierModel = model();
	await classify(classifierModel, { state: {}, questions }, { apiKey: "loopback" });
	const initial = first.requests.filter((request) => request.url.endsWith("/tokenize")).length;
	expect(initial).toBeGreaterThan(0);

	const second = fakeServer();
	classifierModel.baseUrl = `${second.origin}/v1`;
	await classify(classifierModel, { state: {}, questions }, { apiKey: "loopback" });
	const otherRoot = second.requests.filter((request) => request.url.endsWith("/tokenize")).length;
	expect(otherRoot).toBe(initial);

	classifierModel.id = "other-model";
	await classify(classifierModel, { state: {}, questions }, { apiKey: "loopback" });
	expect(second.requests.filter((request) => request.url.endsWith("/tokenize")).length).toBe(otherRoot + initial);
});

function operationEvidence(servers: any[]) {
	const paths = servers.flatMap((server) => server.requests.map((request: RecordedRequest) => new URL(request.url).pathname));
	const counts = Object.fromEntries([...new Set(paths)].sort().map((path) => [path, paths.filter((candidate) => candidate === path).length]));
	return { servers: servers.length, requests: paths.length, paths: counts };
}

async function execute(entry: { name: string; fullName: string; body: () => unknown }) {
	const started = performance.now();
	const before = new Set(loopbackServers);
	try {
		await entry.body();
		const servers = loopbackServers.filter((server) => !before.has(server));
		return { name: entry.name, fullName: entry.fullName, status: "pass", ms: Math.round(performance.now() - started), ...operationEvidence(servers) };
	} catch (error) {
		return {
			name: entry.name,
			fullName: entry.fullName,
			status: "fail",
			error: error instanceof Error ? error.message : String(error),
			stack: error instanceof Error ? error.stack : undefined,
		};
	} finally {
		for (const server of loopbackServers) {
			try { await server.close(); } catch { /* best-effort fixture cleanup */ }
		}
		loopbackServers.length = 0;
		activeServer = undefined;
	}
}

export async function run() {
	const cases = [];
	for (const entry of upstreamCases) cases.push(await execute(entry));
	const supplemental = [];
	for (const entry of supplementalCases) supplemental.push(await execute(entry));
	const report = { cases, supplemental };
	writeFileSync(process.env.PI_LLAMA_REPORT!, JSON.stringify(report, null, 2));
	return report;
}
