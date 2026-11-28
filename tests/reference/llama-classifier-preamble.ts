import http from "node:http";
import { writeFileSync } from "node:fs";
import { expect } from "__PI_LLAMA_EXPECT_MODULE__";
import {
	answerFromProbabilities,
	classify as rawClassify,
	labelProbabilities,
	llamaServerRoot,
	peakConfidence,
	renderQuestion,
} from "@earendil-works/pi-ai/api/llama-cpp-classify";
const ports = process.env.PI_LLAMA_PORTS!.split(",").map(Number);
const upstreamCases: Array<{ name: string; fullName: string; body: () => unknown }> = [];
const supplementalCases: Array<{ name: string; fullName: string; body: () => unknown }> = [];
let group = "";
let activeServer: LoopbackServer | undefined;
const loopbackServers: LoopbackServer[] = [];
function describe(name: string, body: () => void) {
	group = name;
	body();
}
function it(name: string, body: () => unknown) {
	upstreamCases.push({ name, fullName: `${group} > ${name}`, body });
}
function extra(name: string, body: () => unknown) {
	supplementalCases.push({ name, fullName: `differential supplement > ${name}`, body });
}
// Only this adapter call waits for the server; all original bodies remain verbatim.
async function classify(model: ClassifierModel<"llama-cpp-classify">, context: ClassifierContext, options?: ClassifierOptions) {
	if (activeServer) await activeServer.ready;
	return rawClassify(model, context, options);
}

type ClassifierModel<T> = any;
type ClassifierContext = any;
type ClassifierOptions = any;
interface LoopbackServer {
	origin: string;
	ready: Promise<void>;
	close: () => Promise<void>;
	requests: RecordedRequest[];
}
